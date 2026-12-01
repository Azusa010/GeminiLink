/* @refresh reload */
import { render } from "@solidjs/web";
import "@fontsource-variable/space-grotesk";
import App from "./App";

const systemTheme = window.matchMedia("(prefers-color-scheme: dark)");
function syncThemeClass() {
  document.documentElement.classList.toggle("dark", systemTheme.matches);
}
syncThemeClass();
systemTheme.addEventListener("change", syncThemeClass);

render(() => <App />, document.getElementById("root") as HTMLElement);
