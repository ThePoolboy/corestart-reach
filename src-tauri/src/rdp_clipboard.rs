//! Copy and paste text between this computer and an RDP tab, through the tab's
//! webview. Used on Linux: in the Flatpak on Wayland, nothing but the webview can
//! reach the clipboard (see src/lib/clipboard.ts). Windows uses IronRDP's own
//! clipboard, which also copies files.
//!
//! - This computer to the remote: the tab reads the clipboard when it gets focus
//!   and passes the text to [`WebClipboard::set_local`], which offers it to the
//!   remote. The remote asks for it when you paste there.
//! - The remote to this computer: when something is copied there, the text is
//!   fetched at once and handed to the tab, which puts it on the clipboard.

use std::sync::{Arc, Mutex, MutexGuard};

use ironrdp_client::rdp::RdpInputSender;
use ironrdp_cliprdr::backend::{ClipboardMessage, CliprdrBackend, CliprdrBackendFactory};
use ironrdp_cliprdr::pdu::{
    ClipboardFormat, ClipboardFormatId, ClipboardGeneralCapabilityFlags, FileContentsRequest, FileContentsResponse,
    FormatDataRequest, FormatDataResponse, LockDataId, OwnedFormatDataResponse,
};

type OnRemote = Box<dyn Fn(String) + Send>;

#[derive(Default)]
struct Shared {
    /// Where clipboard messages go: the running connection.
    sender: Option<RdpInputSender>,
    /// Text on this computer's clipboard, offered to the remote.
    local: Option<String>,
    /// Passes text copied on the remote to the tab.
    on_remote: Option<OnRemote>,
    /// The remote's clipboard channel is open.
    ready: bool,
}

#[derive(Clone, Default)]
pub struct WebClipboard(Arc<Mutex<Shared>>);

impl std::fmt::Debug for WebClipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WebClipboard")
    }
}

impl WebClipboard {
    pub fn new(on_remote: impl Fn(String) + Send + 'static) -> Self {
        let clipboard = Self::default();
        clipboard.lock().on_remote = Some(Box::new(on_remote));
        clipboard
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Send clipboard messages to this connection.
    pub fn connect(&self, sender: RdpInputSender) {
        let mut shared = self.lock();
        shared.sender = Some(sender);
        shared.ready = false;
    }

    /// This computer's clipboard holds `text`: offer it to the remote.
    pub fn set_local(&self, text: String) {
        let mut shared = self.lock();
        if shared.local.as_ref() == Some(&text) {
            return;
        }
        shared.local = Some(text);
        if shared.ready {
            send(&shared, ClipboardMessage::SendInitiateCopy(formats(&shared)));
        }
    }
}

fn formats(shared: &Shared) -> Vec<ClipboardFormat> {
    match shared.local {
        Some(_) => vec![ClipboardFormat::new(ClipboardFormatId::CF_UNICODETEXT)],
        None => Vec::new(),
    }
}

fn send(shared: &Shared, message: ClipboardMessage) {
    if let Some(sender) = &shared.sender {
        let _ = sender.send_clipboard(message);
    }
}

impl CliprdrBackendFactory for WebClipboard {
    fn build_cliprdr_backend(&self) -> Box<dyn CliprdrBackend> {
        Box::new(Backend(self.clone()))
    }
}

#[derive(Debug)]
struct Backend(WebClipboard);

ironrdp_core::impl_as_any!(Backend);

impl CliprdrBackend for Backend {
    fn temporary_directory(&self) -> &str {
        ".cliprdr"
    }

    fn client_capabilities(&self) -> ClipboardGeneralCapabilityFlags {
        ClipboardGeneralCapabilityFlags::USE_LONG_FORMAT_NAMES
    }

    fn on_ready(&mut self) {
        self.0.lock().ready = true;
    }

    fn on_request_format_list(&mut self) {
        let shared = self.0.lock();
        send(&shared, ClipboardMessage::SendInitiateCopy(formats(&shared)));
    }

    fn on_process_negotiated_capabilities(&mut self, _capabilities: ClipboardGeneralCapabilityFlags) {}

    fn on_remote_copy(&mut self, available_formats: &[ClipboardFormat]) {
        if available_formats.iter().any(|f| f.id() == ClipboardFormatId::CF_UNICODETEXT) {
            let shared = self.0.lock();
            send(&shared, ClipboardMessage::SendInitiatePaste(ClipboardFormatId::CF_UNICODETEXT));
        }
    }

    fn on_format_data_request(&mut self, request: FormatDataRequest) {
        let shared = self.0.lock();
        let response = match &shared.local {
            Some(text) if request.format == ClipboardFormatId::CF_UNICODETEXT => {
                OwnedFormatDataResponse::new_unicode_string(text)
            }
            _ => OwnedFormatDataResponse::new_error(),
        };
        send(&shared, ClipboardMessage::SendFormatData(response));
    }

    fn on_format_data_response(&mut self, response: FormatDataResponse<'_>) {
        if response.is_error() {
            return;
        }
        let Ok(text) = response.to_unicode_string() else { return };
        let mut shared = self.0.lock();
        // Now on this computer's clipboard too: no need to offer it back.
        shared.local = Some(text.clone());
        if let Some(on_remote) = &shared.on_remote {
            on_remote(text);
        }
    }

    fn on_file_contents_request(&mut self, request: FileContentsRequest) {
        let shared = self.0.lock();
        send(
            &shared,
            ClipboardMessage::SendFileContentsResponse(FileContentsResponse::new_error(request.stream_id)),
        );
    }

    fn on_file_contents_response(&mut self, _response: FileContentsResponse<'_>) {}

    fn on_lock(&mut self, _data_id: LockDataId) {}

    fn on_unlock(&mut self, _data_id: LockDataId) {}
}
