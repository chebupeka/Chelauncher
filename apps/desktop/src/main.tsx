import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { ContextMenuProvider } from "./ContextMenu";
import { StartupSplash } from "./StartupSplash";
import "./styles.css";

const startup = new URLSearchParams(window.location.search).has("splash");
document.documentElement.dataset.surface = startup ? "startup" : "launcher";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ContextMenuProvider>{startup ? <StartupSplash /> : <App />}</ContextMenuProvider>
  </StrictMode>,
);

