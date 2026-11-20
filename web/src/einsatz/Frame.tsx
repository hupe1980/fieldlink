import { useEffect, useRef, type ReactNode } from "react";
import { Band } from "../lite/Band";
import { Button } from "../lite/Button";
import { Link } from "../lite/Link";
import { hasMoved } from "../lite/location";
import { useT } from "./i18n";
import { retryAll, useConnectionLost } from "./net";

type Props = {
  /** Where „‹" leads; the day has none. */
  back?: string | undefined;
  /** The top line: where in the job this screen is. */
  where: ReactNode;
  /** The screen's one heading. */
  heading: string;
  children: ReactNode;
  /** The actions at the thumb: text buttons first, the one primary action last. */
  actions?: ReactNode;
};

/**
 * Every screen of Einsatz: a top line with the way back, the content, which
 * scrolls, and below it the actions where a thumb reaches them. A screen that follows
 * a tap gives the focus to its heading.
 */
export function Frame({ back, where, heading, children, actions }: Props) {
  const t = useT();
  const lost = useConnectionLost();
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    document.title = `${heading} · ${t("einsatz.name")}`;
  }, [heading, t]);
  useEffect(() => {
    if (hasMoved()) title.current?.focus();
  }, []);
  return (
    <div className="einsatz">
      <header className="e-top">
        {back ? (
          <Link to={back} className="e-back" aria-label={t("einsatz.back")}>
            <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
              <path d="M15 5l-7 7 7 7" />
            </svg>
          </Link>
        ) : null}
        <p className="e-where">{where}</p>
      </header>
      {lost ? (
        <Band kind="warn" urgent action={<Button onClick={retryAll}>{t("einsatz.connection.retry")}</Button>}>
          {t("einsatz.connection.lost")}
        </Band>
      ) : null}
      <main id="content" className="e-main" tabIndex={-1}>
        <h1 ref={title} tabIndex={-1}>
          {heading}
        </h1>
        {children}
      </main>
      {actions ? <footer className="e-actions">{actions}</footer> : null}
    </div>
  );
}

/** While a screen's data is on its way. */
export function Waiting({ back }: { back?: string | undefined }) {
  const t = useT();
  const lost = useConnectionLost();
  return (
    <div className="einsatz">
      <header className="e-top">
        {back ? (
          <Link to={back} className="e-back" aria-label={t("einsatz.back")}>
            <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
              <path d="M15 5l-7 7 7 7" />
            </svg>
          </Link>
        ) : null}
      </header>
      {lost ? (
        <Band kind="warn" urgent action={<Button onClick={retryAll}>{t("einsatz.connection.retry")}</Button>}>
          {t("einsatz.connection.lost")}
        </Band>
      ) : null}
      <main id="content" className="e-main" tabIndex={-1} aria-busy={lost ? undefined : "true"} aria-label={t("app.loading")}>
        {lost ? null : (
          <div className="stack gap-4 mt-4">
            <span className="skeleton" />
            <span className="skeleton" />
            <span className="skeleton" />
          </div>
        )}
      </main>
    </div>
  );
}
