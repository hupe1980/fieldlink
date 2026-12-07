import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { restoreLanguage } from "../i18n/core";
import "../ui/base.css";
import "./termin.css";
import { TerminPage } from "./TerminPage";

async function start() {
  // The mock mode answers the documented interface from a service worker;
  // the production build never contains it (the branch is dropped at build).
  if (import.meta.env.MODE === "mock") {
    const { worker } = await import("../mocks/browser");
    await worker.start({ onUnhandledFrame: "bypass", quiet: true, serviceWorker: { url: "/mockServiceWorker.js" } });
  }
  await restoreLanguage();
  const root = document.getElementById("root");
  if (!root) throw new Error("no #root");
  createRoot(root).render(
    <StrictMode>
      <TerminPage />
    </StrictMode>,
  );
}

void start();
