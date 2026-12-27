//! Session windows and the tabs in them.
//!
//! Sessions open as tabs. With tabs on (Settings), a new session joins the
//! session window you used last; otherwise, or when you ask for one, it gets a
//! window of its own. Tabs can move between windows. A full-screen RDP session
//! always has a window to itself, which takes no other tabs. A window's label is
//! `tabs-<id>`; its interface asks for its tabs with `tabs_list` and hears about
//! new ones through the `tab-added` event.
//!
//! SSH sessions (`ssh.rs`) and RDP sessions (`rdp_tab.rs`) both open in tabs.

use std::sync::{Mutex, MutexGuard};

use serde::Serialize;

/// Start of every session window's label.
pub const PREFIX: &str = "tabs-";

/// Event a session window gets when a tab is added to it.
pub const TAB_ADDED: &str = "tab-added";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub session: String,
    pub title: String,
    pub kind: Kind,
}

/// What a tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Ssh,
    Rdp,
}

/// An open session window, for "Open in" and "Move to" menus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub label: String,
    /// Its tabs' titles, in order.
    pub titles: Vec<String>,
}

#[derive(Default)]
struct Inner {
    /// Open session windows and their tabs, oldest window first.
    windows: Vec<(String, Vec<Tab>)>,
    /// The session window used last, where new tabs go.
    last: Option<String>,
    /// Windows that keep their one session to themselves (full-screen RDP):
    /// no tab joins them and none moves in.
    own: Vec<String>,
}

#[derive(Default)]
pub struct Registry(Mutex<Inner>);

impl Registry {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A window is about to open with these tabs. It becomes the one used last,
    /// unless it keeps its session to itself (`own`).
    pub fn open_window(&self, label: &str, tabs: Vec<Tab>, own: bool) {
        let mut inner = self.lock();
        inner.windows.push((label.to_string(), tabs));
        if own {
            inner.own.push(label.to_string());
        } else {
            inner.last = Some(label.to_string());
        }
    }

    /// Whether a tab can be added to this window.
    pub fn takes_tabs(&self, label: &str) -> bool {
        let inner = self.lock();
        inner.windows.iter().any(|(l, _)| l == label) && !inner.own.iter().any(|l| l == label)
    }

    /// The window is gone. Returns the tabs it had, whose sessions should end.
    pub fn close_window(&self, label: &str) -> Vec<Tab> {
        let mut inner = self.lock();
        let Some(i) = inner.windows.iter().position(|(l, _)| l == label) else { return Vec::new() };
        let (_, tabs) = inner.windows.remove(i);
        inner.own.retain(|l| l != label);
        if inner.last.as_deref() == Some(label) {
            let next = inner.windows.iter().rev().find(|(l, _)| !inner.own.contains(l)).map(|(l, _)| l.clone());
            inner.last = next;
        }
        tabs
    }

    /// Add a tab at the end of a window. False if there's no such window, or
    /// it keeps its session to itself.
    pub fn add(&self, label: &str, tab: Tab) -> bool {
        let mut inner = self.lock();
        if inner.own.iter().any(|l| l == label) {
            return false;
        }
        match inner.windows.iter_mut().find(|(l, _)| l == label) {
            Some((_, tabs)) => {
                tabs.push(tab);
                true
            }
            None => false,
        }
    }

    /// Take a tab out of a window. Returns it, or `None` if it isn't in that window.
    pub fn remove(&self, label: &str, session: &str) -> Option<Tab> {
        let mut inner = self.lock();
        let (_, tabs) = inner.windows.iter_mut().find(|(l, _)| l == label)?;
        let i = tabs.iter().position(|t| t.session == session)?;
        Some(tabs.remove(i))
    }

    /// Put a window's tabs in the order the user dragged them into. Sessions not
    /// in `order` keep their place at the end.
    pub fn reorder(&self, label: &str, order: &[String]) {
        let mut inner = self.lock();
        let Some((_, tabs)) = inner.windows.iter_mut().find(|(l, _)| l == label) else { return };
        tabs.sort_by_key(|t| order.iter().position(|s| *s == t.session).unwrap_or(usize::MAX));
    }

    pub fn tabs(&self, label: &str) -> Vec<Tab> {
        let inner = self.lock();
        inner.windows.iter().find(|(l, _)| l == label).map(|(_, t)| t.clone()).unwrap_or_default()
    }

    /// The window got the focus.
    pub fn used(&self, label: &str) {
        let mut inner = self.lock();
        if inner.windows.iter().any(|(l, _)| l == label) && !inner.own.iter().any(|l| l == label) {
            inner.last = Some(label.to_string());
        }
    }

    /// Where a new tab goes: the session window used last, if one is open.
    pub fn last(&self) -> Option<String> {
        self.lock().last.clone()
    }

    /// Windows a tab can open in or move to.
    pub fn list(&self) -> Vec<WindowInfo> {
        let inner = self.lock();
        inner
            .windows
            .iter()
            .filter(|(l, _)| !inner.own.contains(l))
            .map(|(label, tabs)| WindowInfo {
                label: label.clone(),
                titles: tabs.iter().map(|t| t.title.clone()).collect(),
            })
            .collect()
    }

    /// Open sessions, in every window.
    pub fn count(&self) -> usize {
        self.lock().windows.iter().map(|(_, tabs)| tabs.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(session: &str) -> Tab {
        Tab { session: session.into(), title: session.to_uppercase(), kind: Kind::Ssh }
    }

    #[test]
    fn new_tabs_go_to_the_window_used_last() {
        let r = Registry::default();
        assert_eq!(r.last(), None);
        r.open_window("tabs-a", vec![tab("one")], false);
        r.open_window("tabs-b", vec![tab("two")], false);
        assert_eq!(r.last().as_deref(), Some("tabs-b"), "the newest window");
        r.used("tabs-a");
        assert_eq!(r.last().as_deref(), Some("tabs-a"));
        r.used("main");
        assert_eq!(r.last().as_deref(), Some("tabs-a"), "only session windows count");

        assert_eq!(r.close_window("tabs-a"), vec![tab("one")]);
        assert_eq!(r.last().as_deref(), Some("tabs-b"), "falls back to one still open");
        r.close_window("tabs-b");
        assert_eq!(r.last(), None);
        assert!(r.close_window("tabs-b").is_empty(), "closing twice is harmless");
    }

    #[test]
    fn tabs_move_between_windows() {
        let r = Registry::default();
        r.open_window("tabs-a", vec![tab("one"), tab("two"), tab("three")], false);
        r.open_window("tabs-b", vec![], false);
        assert_eq!(r.remove("tabs-b", "one"), None, "not in that window");
        let moved = r.remove("tabs-a", "two").unwrap();
        assert!(r.add("tabs-b", moved));
        assert!(!r.add("tabs-gone", tab("x")));
        assert_eq!(
            r.list(),
            vec![
                WindowInfo { label: "tabs-a".into(), titles: vec!["ONE".into(), "THREE".into()] },
                WindowInfo { label: "tabs-b".into(), titles: vec!["TWO".into()] },
            ]
        );
        assert_eq!(r.count(), 3);

        r.add("tabs-a", tab("four"));
        r.reorder("tabs-a", &["four".into(), "one".into()]);
        let order: Vec<_> = r.tabs("tabs-a").into_iter().map(|t| t.session).collect();
        assert_eq!(order, ["four", "one", "three"]);
    }

    #[test]
    fn full_screen_windows_keep_to_themselves() {
        let r = Registry::default();
        r.open_window("tabs-a", vec![tab("one")], false);
        r.open_window("tabs-full", vec![tab("desk")], true);
        assert_eq!(r.last().as_deref(), Some("tabs-a"), "new tabs don't go there");
        r.used("tabs-full");
        assert_eq!(r.last().as_deref(), Some("tabs-a"), "not even after it had the focus");
        assert!(r.takes_tabs("tabs-a"));
        assert!(!r.takes_tabs("tabs-full"));
        assert!(!r.add("tabs-full", tab("two")), "nothing moves in");
        assert_eq!(r.list().len(), 1, "not offered in Open in / Move to");
        assert_eq!(r.count(), 2, "its session still counts");

        r.used("tabs-a");
        r.close_window("tabs-a");
        assert_eq!(r.last(), None, "the full-screen window isn't a fallback");
        assert_eq!(r.close_window("tabs-full"), vec![tab("desk")]);
        assert!(!r.takes_tabs("tabs-full"));
    }
}
