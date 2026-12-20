import { invoke } from "@tauri-apps/api/core";
import { render } from "solid-js/web";
import App from "./App";
import "./theme.css";
import "./styles.css";
import { initTheme } from "./themeStore";
import { keepsNativeMenu } from "./contextMenu";

// The CSP blocks inline scripts, so the theme is applied here, before the first paint of the app.
initTheme();

// Hide the webview's right-click menu (Refresh, Save as, Print, Inspect) outside text fields.
document.addEventListener("contextmenu", (e) => {
  if (!keepsNativeMenu(e.target as HTMLElement | null)) e.preventDefault();
});
render(() => <App />, document.getElementById("root")!);

// The window starts hidden so there is no blank frame while the page loads. Show it once the
// first frame with content has been painted (two animation frames) and the fonts are in.
if ("__TAURI_INTERNALS__" in window) {
  const frames = new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));
  void Promise.all([frames, document.fonts.ready])
    .catch(() => {})
    .then(() => invoke("show_main_window"));
}
