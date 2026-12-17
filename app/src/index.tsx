import { render } from "solid-js/web";
import App from "./App";
import "./theme.css";
import "./styles.css";
import { initTheme } from "./themeStore";

// The CSP blocks inline scripts, so the theme is applied here, before the first paint of the app.
initTheme();
render(() => <App />, document.getElementById("root")!);
