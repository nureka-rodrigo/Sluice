import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { render } from "solid-js/web";
import App from "./App";
import Popup from "./views/Popup";
import "./look/fonts.css";
import "./style/base.css";
import "./style/shell.css";
import "./style/view.css";
import "./style/stage.css";
import "./style/now.css";
import "./style/history.css";
import "./style/split.css";
import "./style/connections.css";
import "./style/limits.css";
import "./style/log.css";
import "./style/settings.css";
import "./style/about.css";
import "./style/look.css";
import "./style/popup.css";
import { keepsNativeMenu } from "./contextMenu";
import { watchFocus } from "./focus";
import { initLook } from "./look/lookStore";

// The popup next to the clock is this same page in a window of its own.
const isPopup = "__TAURI_INTERNALS__" in window && getCurrentWindow().label === "popup";
// The CSP blocks inline scripts, so the look is applied here, before the first paint of the app.
initLook(isPopup);

// Hide the webview's right-click menu (Refresh, Save as, Print, Inspect) outside text fields.
document.addEventListener("contextmenu", (e) => {
  if (!keepsNativeMenu(e.target as HTMLElement | null)) e.preventDefault();
});
watchFocus();
render(() => (isPopup ? <Popup /> : <App />), document.getElementById("root")!);

// The window starts hidden so there is no blank frame while the page loads. Show it once the
// first frame with content has been painted (two animation frames) and the fonts are in.
if ("__TAURI_INTERNALS__" in window) {
  const frames = new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));
  void Promise.all([frames, document.fonts.ready])
    .catch(() => {})
    .then(() => invoke("show_main_window"));
}
