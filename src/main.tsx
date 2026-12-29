import { StrictMode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Tooltip } from "./lib/Tooltip";
import { PreferencesWindow } from "./Preferences";
import "./styles.css";

// `npm run dev` in a plain browser has no Windows behind it, so use sample data.
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  const { installMocks } = await import("./lib/mocks");
  installMocks();
}

// Both windows load this page. Their labels are set in src-tauri/src.
const settings = getCurrentWindow().label === "settings";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {settings ? <PreferencesWindow /> : <App />}
    <Tooltip />
  </StrictMode>,
);
