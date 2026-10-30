import { createRoot } from "react-dom/client";
import "flexlayout-react/style/light.css";
import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import { App } from "./App";

async function start() {
  const [root, saved] = await Promise.all([window.scryne.fs.root(), window.scryne.layout.load()]);
  createRoot(document.getElementById("root")!).render(<App root={root} initialJson={saved} />);
}
void start();
