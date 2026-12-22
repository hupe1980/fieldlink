// What a screen shows when there is nothing, and when something failed.
import { useEffect, useState, type ReactNode } from "react";
import { ApiProblem, problemSentence } from "../api/problem";
import { useT, type T } from "../i18n";
import { Button } from "./Button";
import { Icon } from "./Icon";

/** The sentence for a failure: the service's own when it gave one. */
export const problemText = (t: T, error: unknown): string => problemSentence(error, { offline: t("error.offline"), unknown: t("error.unknown") });

/** The sentence for a failure and each fault's own sentence, as one line. */
export const problemLine = (t: T, error: unknown): string =>
  [problemText(t, error), ...(error instanceof ApiProblem ? error.faults.map((fault) => fault.sentence) : [])].join(" ");

/** Nothing here, said as a fact, with the next step when there is one. */
export function EmptyState({ title, children, calm = false }: { title: string; children?: ReactNode; calm?: boolean }) {
  return (
    <div className={`state center card${calm ? " calm" : ""}`}>
      <Icon name={calm ? "check" : "tray"} className="icon" />
      <h2>{title}</h2>
      {children}
    </div>
  );
}

/** A failure with its reason and a way forward. */
export function ErrorState({ error, onRetry, children }: { error: unknown; onRetry?: (() => void) | undefined; children?: ReactNode }) {
  const t = useT();
  return (
    <div className="state card error" role="alert">
      <Icon name="warn" className="icon" />
      <h2>{t("error.title")}</h2>
      <p>{problemText(t, error)}</p>
      {error instanceof ApiProblem && error.faults.length > 0 ? (
        <ul>
          {error.faults.map((fault) => (
            <li key={`${fault.field}-${fault.code}`}>{fault.sentence}</li>
          ))}
        </ul>
      ) : null}
      <div className="row">
        {onRetry ? <Button onPress={onRetry}>{t("error.retry")}</Button> : null}
        {children}
      </div>
    </div>
  );
}

/** How long a view loads before its skeleton shows: a fast answer never flickers. */
export const SKELETON_DELAY = 300;

/** Lines that hold the place of content that takes long; nothing for the first 300 ms. */
export function Skeleton({ rows = 3 }: { rows?: number }) {
  const t = useT();
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setShown(true), SKELETON_DELAY);
    return () => clearTimeout(timer);
  }, []);
  // A plain div may not carry a name: the word is there for a screen reader, hidden from sight.
  const word = <span className="sr-only">{t("app.loading")}</span>;
  if (!shown) return <div aria-busy="true">{word}</div>;
  return (
    <div className="card pad stack gap-4" aria-busy="true">
      {word}
      {Array.from({ length: rows }, (_, index) => (
        <span key={index} className="skeleton" />
      ))}
    </div>
  );
}
