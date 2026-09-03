import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import { QuickConsolePage } from "./features/quick-console/QuickConsolePage";
import "./styles/tokens.css";
import "./styles/global.css";
import "./styles/quick-console.css";

const isQuickConsole = new URLSearchParams(window.location.search).get("view") === "quick";

document.documentElement.dataset.appView = isQuickConsole ? "quick" : "main";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {isQuickConsole ? <QuickConsolePage /> : <App />}
  </StrictMode>,
);
