// Undo, not "are you sure?": a reversible action happens at once and offers
// „Rückgängig" for ten seconds. An action with no inverse route holds its request
// back until the window closes, so nothing has left the screen when undo is taken.
import { useEffect, useSyncExternalStore } from "react";
import { Button, Text, UNSTABLE_Toast as Toast, UNSTABLE_ToastContent as ToastContent, UNSTABLE_ToastQueue as ToastQueue, UNSTABLE_ToastRegion as ToastRegion } from "react-aria-components";
import { useT } from "../i18n";
import { Icon } from "./Icon";

/** How long „Rückgängig" is offered, in milliseconds. */
export const UNDO_WINDOW = 10_000;

type Content = { text: string; undo?: () => void };

/** The one queue of the main entry's notifications. */
export const toasts = new ToastQueue<Content>({ maxVisibleToasts: 3 });

type Pending = { settle: (keepalive: boolean) => void; hides: string | undefined };
const pending = new Set<Pending>();

// A reload can overtake the keepalive request: the next page keeps what was held back hidden.
const HELD = "fieldlink.held";
const restored = (): ReadonlySet<string> => {
  try {
    const held = JSON.parse(sessionStorage.getItem(HELD) ?? "null") as { ids: string[]; until: number } | null;
    sessionStorage.removeItem(HELD);
    return new Set(held && held.until > Date.now() ? held.ids : []);
  } catch {
    return new Set();
  }
};

// What a held-back action took off the screen, by id, until the service has it or undo brings it back.
let hidden: ReadonlySet<string> = restored();
const listeners = new Set<() => void>();
const hide = (id: string | undefined, on: boolean) => {
  if (!id) return;
  const next = new Set(hidden);
  if (on) next.add(id);
  else next.delete(id);
  hidden = next;
  for (const listener of listeners) listener();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The ids a pending action took off the screen: a list leaves them out, whatever the service still returns. */
export const useHidden = (): ReadonlySet<string> => useSyncExternalStore(subscribe, () => hidden, () => hidden);

type Offer = {
  /** What happened, as a sentence: „Abo „Zählerstände" entfernt." */
  text: string;
  /** Restore what the screen showed before, or call the inverse route. */
  undo: () => void;
  /** The request held back until the window closes; `keepalive` when the page is going away. */
  commit?: (keepalive: boolean) => Promise<unknown>;
  /** The sentence to show when the held-back request is refused; the item is restored first. */
  failed?: (error: unknown) => string;
  /** The id of what the action takes off the screen until the request is through. */
  hides?: string;
};

/** Offer „Rückgängig" for an action that already shows as done. */
export function offerUndo({ text, undo, commit, failed, hides }: Offer) {
  let done = false;
  hide(hides, true);
  const entry: Pending = {
    hides,
    settle: (keepalive) => {
      if (done) return;
      done = true;
      pending.delete(entry);
      commit?.(keepalive).then(
        () => hide(hides, false),
        (error: unknown) => {
          hide(hides, false);
          undo();
          if (failed) toasts.add({ text: failed(error) }, { timeout: UNDO_WINDOW });
        },
      );
    },
  };
  if (commit) pending.add(entry);
  const key = toasts.add(
    {
      text,
      undo: () => {
        if (done) return;
        done = true;
        pending.delete(entry);
        hide(hides, false);
        undo();
        toasts.close(key);
      },
    },
    { timeout: UNDO_WINDOW, onClose: () => entry.settle(false) },
  );
  return key;
}

/** Send every held-back request now: the page is going away. */
export function flushUndo() {
  const ids = [...pending].flatMap((entry) => (entry.hides ? [entry.hides] : []));
  if (ids.length > 0) {
    try {
      sessionStorage.setItem(HELD, JSON.stringify({ ids, until: Date.now() + UNDO_WINDOW }));
    } catch {
      // Storage refused: the reload may show the item until the request is through.
    }
  }
  for (const entry of [...pending]) entry.settle(true);
}

/** The region where notifications and „Rückgängig" appear; sends what is held back when the page hides. */
export function UndoRegion() {
  const t = useT();
  useEffect(() => {
    window.addEventListener("pagehide", flushUndo);
    return () => window.removeEventListener("pagehide", flushUndo);
  }, []);
  return (
    <ToastRegion queue={toasts} className="toasts" aria-label={t("undo.region")}>
      {({ toast }) => (
        <Toast toast={toast} className="toast">
          <ToastContent className="toast-text">
            <Text slot="title">{toast.content.text}</Text>
          </ToastContent>
          {toast.content.undo ? (
            <Button className="btn quiet" onPress={toast.content.undo}>
              <Icon name="undo" className="icon" />
              {t("undo.action")}
            </Button>
          ) : null}
          <Button slot="close" className="btn quiet toast-close" aria-label={t("app.close")}>
            <Icon name="close" className="icon" />
          </Button>
        </Toast>
      )}
    </ToastRegion>
  );
}
