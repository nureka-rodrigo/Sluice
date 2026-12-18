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
