import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { restoreLanguage } from "../i18n/core";
import "../ui/base.css";
import { trackVisibleHeight } from "../lite/viewport";
import { App } from "./App";
import "./field.css";
import { enter } from "./session";
import { forgetNamespace, openStore } from "./store";

async function start() {
  // The key leaves the address before anything else runs or is read.
  const another = enter();
  // A link opened in a tab that already shows Einsatz changes only the fragment: a fresh start takes its key.
  window.addEventListener("hashchange", () => {
    if (location.hash.startsWith("#flm_")) location.reload();
  });
  // What waits on the phone is read before the first screen; a new link sees none of it until the service says whose it is.
  await openStore();
  if (another) await forgetNamespace();
  // The mock mode answers the documented interface from a service worker;
  // the production build never contains it (the branch is dropped at build).
  if (import.meta.env.MODE === "mock") {
    const { worker } = await import("../mocks/browser");
    await worker.start({ onUnhandledFrame: "bypass", quiet: true, serviceWorker: { url: "/mockServiceWorker.js" } });
  }
  await restoreLanguage();
  trackVisibleHeight();
  const root = document.getElementById("root");
  if (!root) throw new Error("no #root");
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
  // The installed Einsatz opens without a signal; the mock and the development server have their own worker or none.
  if (import.meta.env.PROD && import.meta.env.MODE !== "mock" && "serviceWorker" in navigator) {
    void navigator.serviceWorker.register("/einsatz-sw.js", { scope: "/einsatz" }).catch(() => undefined);
  }
}

void start();
