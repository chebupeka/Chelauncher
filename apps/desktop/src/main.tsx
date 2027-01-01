import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { ContextMenuProvider } from "./ContextMenu";
import { StartupSplash } from "./StartupSplash";
import { applyTheme, savedTheme } from "./Personalize";
import { AppearanceProvider } from "./prism/appearance";
import "./styles.css";
import "./prism/prism.css";

applyTheme(savedTheme());

const startup = new URLSearchParams(window.location.search).has("splash");
document.documentElement.dataset.surface = startup ? "startup" : "launcher";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <AppearanceProvider>
      <ContextMenuProvider>{startup ? <StartupSplash /> : <App />}</ContextMenuProvider>
    </AppearanceProvider>
  </StrictMode>,
);
