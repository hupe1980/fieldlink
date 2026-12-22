// The colour scheme: the system's, or light or dark as a person chose on this device.
import { useSyncExternalStore } from "react";

export type Scheme = "system" | "light" | "dark";

const KEY = "fieldlink.scheme";
const listeners = new Set<() => void>();
let scheme: Scheme = "system";

/** Read a scheme from untrusted text: only `light` and `dark` choose one. */
export const parseScheme = (value: unknown): Scheme => (value === "light" || value === "dark" ? value : "system");

/** Show the page in `next` without keeping the choice: the gallery's `?theme`. */
export function showScheme(next: Scheme) {
  scheme = next;
  // stack.css reads data-theme; without it the page follows the system.
  if (next === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = next;
  for (const listener of listeners) listener();
}

/** Choose a scheme and keep it on this device. */
export function setScheme(next: Scheme) {
  try {
    if (next === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, next);
  } catch {
    /* the choice lives as long as the page */
  }
  showScheme(next);
}

/** Restore the chosen scheme before the first paint. */
export function restoreScheme() {
  try {
    showScheme(parseScheme(localStorage.getItem(KEY)));
  } catch {
    /* the system's */
  }
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export const useScheme = (): Scheme => useSyncExternalStore(subscribe, () => scheme, () => scheme);
