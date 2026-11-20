import { useQuery, useSuspenseQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import type { ReactElement } from "react";
import { mailListQuery, mailQuery } from "../api/queries";
import { useT } from "../i18n";
import { formatDateTime } from "../i18n/format";
import { Page } from "../ui/Page";
import { EmptyState, ErrorState } from "../ui/states";

const route = getRouteApi("/dev/mail");

/** Plain text with its links made clickable; nothing else in it is interpreted. */
function linked(text: string, links: readonly string[]): (string | ReactElement)[] {
  let parts: (string | ReactElement)[] = [text];
  for (const link of links) {
    parts = parts.flatMap((part, at) => {
      if (typeof part !== "string") return [part];
      const pieces = part.split(link);
      return pieces.flatMap((piece, index) =>
        index === 0
          ? [piece]
          : [
              <a key={`${link}-${at}-${index}`} href={link}>
                {link}
              </a>,
              piece,
            ],
      );
    });
  }
  return parts;
}

/** The outbox: every message as the firm reads it, plain text beside HTML. */
export function Outbox() {
  const t = useT();
  const { id } = route.useSearch();
  const { data: list } = useSuspenseQuery(mailListQuery);
  const open = id ?? list.items[0]?.id;
  const mail = useQuery({ ...mailQuery(open ?? ""), enabled: Boolean(open) });

  return (
    <Page title={t("dev.mailTitle")} lead={t("dev.mailLead")}>
      {list.items.length === 0 ? (
        <EmptyState title={t("dev.mailEmpty")}>
          <Link to="/dev" className="btn">
            {t("dev.toRoad")}
          </Link>
        </EmptyState>
      ) : (
        <>
          <nav aria-label={t("dev.mailList")}>
            <ul className="list card mb-5">
              {list.items.map((item) => (
                <li key={item.id}>
                  <Link to="/dev/mail" search={{ id: item.id }} className="item-link" {...(item.id === open ? { "aria-current": "true" as const } : {})}>
                    <strong>{item.subject}</strong>
                    <span className="faint block">{`${item.to} · ${formatDateTime(item.created_at)}`}</span>
                  </Link>
                </li>
              ))}
            </ul>
          </nav>
          {mail.error ? <ErrorState error={mail.error} onRetry={() => void mail.refetch()} /> : null}
          {mail.data ? (
            <article aria-label={mail.data.subject}>
              <dl className="mail-head">
                <dt>{t("dev.mailTo")}</dt>
                <dd>{mail.data.to}</dd>
                <dt>{t("dev.mailSubject")}</dt>
                <dd>{mail.data.subject}</dd>
                <dt>{t("dev.mailSent")}</dt>
                <dd>{formatDateTime(mail.data.created_at)}</dd>
              </dl>
              <div className="mail-grid">
                <section aria-labelledby="mail-text">
                  <h2 id="mail-text" className="label mt-0 mb-2">
                    {t("dev.mailText")}
                  </h2>
                  <pre className="mail-text" tabIndex={0}>
                    {linked(mail.data.text, mail.data.links)}
                  </pre>
                </section>
                <section aria-labelledby="mail-html">
                  <h2 id="mail-html" className="label mt-0 mb-2">
                    {t("dev.mailHtml")}
                  </h2>
                  {/* The message is a document of its own: no script runs in it, and its link opens in this window. */}
                  <iframe
                    className="mail-frame"
                    title={t("dev.mailHtml")}
                    sandbox="allow-top-navigation-by-user-activation"
                    srcDoc={`<base target="_top">${mail.data.html}`}
                  />
                </section>
              </div>
            </article>
          ) : null}
        </>
      )}
    </Page>
  );
}
