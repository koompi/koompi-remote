import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import { App } from "./app/App";
import { isTauri } from "./lib/bridge";
import { applyPlatform, applyShell } from "./lib/platform";

applyPlatform(navigator.platform, navigator.userAgent);
applyShell(isTauri());

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
