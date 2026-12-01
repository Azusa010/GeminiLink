/* @refresh reload */
import { render } from "@solidjs/web";
import "@fontsource-variable/space-grotesk";
import { watchDocumentTheme } from "@ui/lib/theme";
import App from "./App";

watchDocumentTheme();

render(() => <App />, document.getElementById("root") as HTMLElement);
