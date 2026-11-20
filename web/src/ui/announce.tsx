// One polite live region for the whole application: a result is said, not only shown.
import { useSyncExternalStore } from "react";

let message = "";
const listeners = new Set<() => void>();

/** Say a sentence to a screen reader. The same sentence twice is said twice. */
export function announce(text: string) {
  message = message === text ? `${text}\u00a0` : text;
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export function Announcer() {
  const text = useSyncExternalStore(subscribe, () => message, () => message);
  return (
    <div className="sr-only" role="status" aria-live="polite">
      {text}
    </div>
  );
}

/** Move focus to a result, so the next key press starts from what just happened. */
export function focusOn(id: string) {
  requestAnimationFrame(() => document.getElementById(id)?.focus());
}
