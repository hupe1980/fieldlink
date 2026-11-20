import type { UseQueryResult } from "@tanstack/react-query";
import type { ReactNode } from "react";
import type { Akte, AkteNachweis } from "../../api/contract";
import { ApiProblem } from "../../api/problem";
import { Answer } from "../../desk/Answer";
import { useT } from "../../i18n";
import { formatDate, formatDateTime } from "../../i18n/format";
import { Copy } from "../Copy";
import { LINE_SHAPE } from "../MoneyLines";
import { Page } from "../Page";
import { EmptyState, ErrorState, problemText, Skeleton } from "../states";
import { grouped } from "../statement/parts";
import { Status } from "../Status";
import { Answers } from "./Answers";

/** The docs site's verifier: a link a person follows, never fetched. */
export const DOCS_SITE = "https://hupe1980.github.io/fieldlink";

const labels = (defects: readonly { label: string }[]) => defects.map((defect) => defect.label).join(", ");

function Nachweise({ list }: { list: readonly AkteNachweis[] }) {
  const t = useT();
  if (list.length === 0) return null;
  return (
    <div>
      <h4>{t("akte.nachweise")}</h4>
      <ul className="plain akte-nachweise">
        {list.map((nachweis) => (
          <li key={`${nachweis.subject}-${nachweis.kind}`}>
            <span className="faint">{t(nachweis.subject === "firm" ? "akte.nachweisFirm" : "akte.nachweisPerson")}</span>{" "}
            <strong>{nachweis.label}</strong>
            {` · ${nachweis.holder}`}
            {nachweis.scope ? ` · ${t("akte.scope", { scope: nachweis.scope })}` : null}
            {nachweis.valid_from && nachweis.valid_until
              ? ` · ${t("akte.validity", { from: formatDate(nachweis.valid_from), until: formatDate(nachweis.valid_until) })}`
              : nachweis.valid_from
                ? ` · ${t("akte.validFrom", { from: formatDate(nachweis.valid_from) })}`
                : nachweis.valid_until
                  ? ` · ${t("akte.validUntil", { until: formatDate(nachweis.valid_until) })}`
                  : null}
            {nachweis.rule ? <code className="digest">{` ${nachweis.rule}`}</code> : null}
          </li>
        ))}
      </ul>
    </div>
  );
}

type Props = {
  akte: Akte;
  /** The Desk's page: marks shown, the bundle offered. The firm's has neither. */
  isDesk: boolean;
  /** The visits as the reader's workspace shows them. */
  visits: ReactNode;
  /** „Akte herunterladen", where the reader may. */
  download: ReactNode;
  statementLink: (id: string, text: string) => ReactNode;
};

/** One page per job: the three answers, then the evidence for each. Every value is text. */
export function AkteView({ akte, isDesk, visits, download, statementLink }: Props) {
  const t = useT();
  const { job, done, owed } = akte;
  return (
    <Page title={t("akte.title", { reference: job.reference })} lead={t("akte.line", { type: job.job_type_label, firm: job.firm_name, asOf: formatDateTime(akte.as_of) })}>
      <Answers answers={akte.answers} />

      <section className="akte-file" aria-label={t("akte.download")}>
        {download}
        <p className="m-0">
          {`${t("akte.verify")} `}
          <a href={`${DOCS_SITE}/pruefen/`}>{t("akte.verifyLink")}</a>
          {` · ${t("akte.noCustomer")}`}
        </p>
        <p className="m-0 soft">
          {`${t("akte.signed")} `}
          <code className="digest">{grouped(akte.key.fingerprint)}</code>
          {akte.key.development ? (
            <>
              {" "}
              <Status kind="mark">{t("akte.developmentKey")}</Status>
            </>
          ) : null}
        </p>
      </section>

      <section className="card pad akte-section" aria-labelledby="akte-allowed">
        <h2 id="akte-allowed">{t("akte.allowed")}</h2>
        {akte.allowed.visits.length === 0 ? <p className="soft">{t("akte.nothing")}</p> : null}
        {akte.allowed.visits.map((entry) => (
          <div key={entry.visit_id} className="akte-visit">
            <h3>{t("akte.visit", { n: entry.attempt, day: formatDate(entry.day), person: entry.person_name })}</h3>
            <div className="visit-allowed">
              <Answer title={t("eligibility.firm")} eligibility={entry.eligibility.firm} />
              <Answer title={t("eligibility.job")} eligibility={entry.eligibility.person} />
            </div>
            <Nachweise list={entry.nachweise} />
          </div>
        ))}
      </section>

      <section className="card pad akte-section" aria-labelledby="akte-done">
        <h2 id="akte-done">{t("akte.done")}</h2>
        {done.visits.length > 0 ? (
          <>
            <h3>{t("akte.visits")}</h3>
            {visits}
          </>
        ) : null}
        {done.notices.length > 0 ? (
          <>
            <h3>{t("akte.notices")}</h3>
            <ul className="plain akte-list">
              {done.notices.map((notice) => (
                <li key={notice.id}>
                  <time dateTime={notice.submitted_at} className="faint">
                    {formatDateTime(notice.submitted_at)}
                  </time>
                  <p className="m-0">{notice.sentence}</p>
                </li>
              ))}
            </ul>
          </>
        ) : null}
        {done.acceptance ? (
          <>
            <h3>{t("akte.acceptance")}</h3>
            <p className="m-0">
              <Status kind="yes">{t("acceptance.accepted", { date: formatDate(done.acceptance.accepted_on), how: done.acceptance.how.label })}</Status>
            </p>
            {done.acceptance.reserved.length > 0 ? <p className="mt-1 mb-0">{t("acceptance.reserved", { labels: labels(done.acceptance.reserved) })}</p> : null}
          </>
        ) : null}
        {done.objections.length > 0 ? (
          <>
            <h3>{t("akte.objections")}</h3>
            <ul className="returns">
              {done.objections.map((objection) => (
                <li key={objection.id}>
                  <Status kind="no">
                    <span className="wrap">{t("acceptance.returned", { date: formatDate(objection.created_at), labels: labels(objection.defects) })}</span>
                  </Status>
                  {objection.note ? <blockquote className="quote">{objection.note}</blockquote> : null}
                </li>
              ))}
            </ul>
          </>
        ) : null}
        {done.results.length > 0 ? (
          <>
            <h3>{t("akte.results")}</h3>
            <ul className="plain akte-list">
              {done.results.map((result) => (
                <li key={result.visit_id}>
                  <p className="m-0">
                    <Status kind="yes">{t("akte.resultLine", { shape: result.shape, date: formatDate(result.created_at) })}</Status>
                  </p>
                  <p className="row gap-2 m-0">
                    <code className="digest">{result.digest}</code>
                    <Copy text={result.digest} label={`${t("akte.copy")}: ${t("akte.digest")}`} firm={!isDesk} />
                  </p>
                </li>
              ))}
            </ul>
          </>
        ) : null}
        {isDesk ? (
          <>
            <h3>{t("akte.marks")}</h3>
            {done.marks.length === 0 ? (
              <p className="soft m-0">{t("akte.noMarks")}</p>
            ) : (
              <ul className="plain akte-list">
                {done.marks.map((mark) => (
                  <li key={mark.kind}>
                    <Status kind="mark">{mark.detail ? `${mark.label}: ${mark.detail}` : mark.label}</Status>
                  </li>
                ))}
              </ul>
            )}
          </>
        ) : null}
      </section>

      <section className="card pad akte-section" aria-labelledby="akte-owed">
        <h2 id="akte-owed">{t("akte.owed")}</h2>
        {owed.lines.length === 0 ? (
          <p className="soft m-0">{t("akte.nothing")}</p>
        ) : (
          <table className="table stack akte-lines" aria-label={t("akte.lines")}>
            <thead>
              <tr>
                <th scope="col">{t("akte.columns.item")}</th>
                <th scope="col">{t("akte.columns.reason")}</th>
                <th scope="col" className="c-money">
                  {t("akte.columns.amount")}
                </th>
                <th scope="col">{t("akte.columns.state")}</th>
              </tr>
            </thead>
            <tbody>
              {owed.lines.map((line) => (
                <tr key={line.key}>
                  <th scope="row">{line.item_label}</th>
                  <td data-label={t("akte.columns.reason")}>{line.sentence}</td>
                  <td className="c-money num" data-label={t("akte.columns.amount")}>
                    {line.amount.text}
                  </td>
                  <td data-label={t("akte.columns.state")}>
                    <Status kind={LINE_SHAPE[line.state]}>{line.state_label}</Status>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {owed.statement ? (
          <div className="akte-statement">
            <h3>{t("akte.statement", { week: owed.statement.week.label })}</h3>
            <dl className="facts">
              <div>
                <dt>{t("akte.statementState")}</dt>
                <dd>{owed.statement.state.label}</dd>
              </div>
              {owed.statement.sealed_at ? (
                <div>
                  <dt>{t("akte.sealedAt")}</dt>
                  <dd>{formatDate(owed.statement.sealed_at)}</dd>
                </div>
              ) : null}
              <div>
                <dt>{t("akte.due")}</dt>
                <dd>{formatDate(owed.statement.due_on)}</dd>
              </div>
              <div>
                <dt>{t("akte.paid")}</dt>
                <dd>{owed.statement.paid_on ? formatDate(owed.statement.paid_on) : "—"}</dd>
              </div>
              {owed.statement.digest ? (
                <div className="wide">
                  <dt>{t("akte.digest")}</dt>
                  <dd className="row gap-2">
                    <code className="digest">{owed.statement.digest}</code>
                    <Copy text={owed.statement.digest} label={`${t("akte.copy")}: ${t("akte.digest")} ${owed.statement.week.label}`} firm={!isDesk} />
                  </dd>
                </div>
              ) : null}
            </dl>
            <p className="m-0">{statementLink(owed.statement.id, t("akte.toStatement"))}</p>
          </div>
        ) : (
          <p className="soft mb-0">{t("akte.noStatement")}</p>
        )}
      </section>
    </Page>
  );
}

/** A page whose Akte is not there yet: the service's sentence for a job never submitted, or a failure. */
export function AktePending({ query, title }: { query: UseQueryResult<Akte>; title: string }) {
  const t = useT();
  if (query.error instanceof ApiProblem && query.error.status === 404) {
    return (
      <Page title={title}>
        <EmptyState title={problemText(t, query.error)} />
      </Page>
    );
  }
  return (
    <Page title={title}>{query.error ? <ErrorState error={query.error} onRetry={() => void query.refetch()} /> : <Skeleton rows={6} />}</Page>
  );
}
