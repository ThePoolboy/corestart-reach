import { mount } from 'svelte';
import './app.css';
import { blockBrowserMenu, blockBrowserShortcuts } from './lib/desktop';
import { initTheme } from './lib/theme.svelte';
import App from './views/App.svelte';
import SessionWindow from './views/SessionWindow.svelte';

// One bundle, two kinds of window: the main manager and session windows, whose
// tabs hold SSH sessions (opened by Rust as index.html?view=tabs).
const params = new URLSearchParams(location.search);
const target = document.getElementById('app')!;

blockBrowserMenu();
if (params.get('view') === 'tabs') {
  mount(SessionWindow, { target });
} else {
  blockBrowserShortcuts();
  initTheme();
  mount(App, { target });
}
