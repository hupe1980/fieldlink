import type { UseQueryResult } from "@tanstack/react-query";
import type { ReactNode } from "react";
import type { JobRecord, RecordNachweis } from "../../api/contract";
import { ApiProblem } from "../../api/problem";
import { Answer } from "../../desk/Answer";
import { useT } from "../../i18n";
import { formatDate, formatDateTime } from "../../i18n/format";
import { Copy } from "../Copy";
import { LINE_KIND } from "../MoneyLines";
import { Page } from "../Page";
import { EmptyState, ErrorState, problemText, Skeleton } from "../states";
import { grouped } from "../statement/parts";
import { Status } from "../Status";
import { Answers } from "./Answers";

/** The docs site's verifier: a link a person follows, never fetched. */
export const DOCS_SITE = "https://hupe1980.github.io/fieldlink";

const labels = (defects: readonly { label: string }[]) => defects.map((defect) => defect.label).join(", ");

function Nachweise({ list }: { list: readonly RecordNachweis[] }) {
  const t = useT();
  if (list.length === 0) return null;
  return (
    <div>
      <h4>{t("record.nachweise")}</h4>
      <ul className="plain record-nachweise">
        {list.map((nachweis) => (
          <li key={`${nachweis.subject}-${nachweis.kind}`}>
            <span className="faint">{t(nachweis.subject === "firm" ? "record.nachweisFirm" : "record.nachweisPerson")}</span>{" "}
            <strong>{nachweis.label}</strong>
            {` · ${nachweis.holder}`}
            {nachweis.scope ? ` · ${t("record.scope", { scope: nachweis.scope })}` : null}
            {nachweis.valid_from && nachweis.valid_until
              ? ` · ${t("record.validity", { from: formatDate(nachweis.valid_from), until: formatDate(nachweis.valid_until) })}`
              : nachweis.valid_from
                ? ` · ${t("record.validFrom", { from: formatDate(nachweis.valid_from) })}`
                : nachweis.valid_until
                  ? ` · ${t("record.validUntil", { until: formatDate(nachweis.valid_until) })}`
                  : null}
            {nachweis.rule ? <code className="digest">{` ${nachweis.rule}`}</code> : null}
          </li>
        ))}
      </ul>
    </div>
  );
}

type Props = {
  record: JobRecord;
  /** The Desk's page: marks shown, the bundle offered. The firm's has neither. */
  isDesk: boolean;
  /** The visits as the reader's workspace shows them. */
  visits: ReactNode;
  /** „Akte herunterladen", where the reader may. */
  download: ReactNode;
  statementLink: (id: string, text: string) => ReactNode;
};

/** One page per job: the three answers, then the evidence for each. Every value is text. */
export function RecordView({ record, isDesk, visits, download, statementLink }: Props) {
  const t = useT();
  const { job, done, owed } = record;
  return (
    <Page title={t("record.title", { reference: job.reference })} lead={t("record.line", { type: job.job_type_label, firm: job.firm_name, asOf: formatDateTime(record.as_of) })}>
      <Answers answers={record.answers} />

      <section className="record-file" aria-label={t("record.download")}>
        {download}
        <p className="m-0">
          {`${t("record.verify")} `}
          <a href={`${DOCS_SITE}/pruefen/`}>{t("record.verifyLink")}</a>
          {` · ${t("record.noCustomer")}`}
        </p>
        <p className="m-0 soft">
          {`${t("record.signed")} `}
          <code className="digest">{grouped(record.key.fingerprint)}</code>
          {record.key.development ? (
            <>
              {" "}
              <Status kind="info">{t("record.developmentKey")}</Status>
            </>
          ) : null}
        </p>
      </section>

      <section className="card pad record-section" aria-labelledby="record-allowed">
        <h2 id="record-allowed">{t("record.allowed")}</h2>
        {record.allowed.visits.length === 0 ? <p className="soft">{t("record.nothing")}</p> : null}
        {record.allowed.visits.map((entry) => (
          <div key={entry.visit_id} className="record-visit">
            <h3>{t("record.visit", { n: entry.attempt, day: formatDate(entry.day), person: entry.person_name })}</h3>
            <div className="visit-allowed">
              <Answer title={t("eligibility.firm")} eligibility={entry.eligibility.firm} />
              <Answer title={t("eligibility.job")} eligibility={entry.eligibility.person} />
            </div>
            <Nachweise list={entry.nachweise} />
          </div>
        ))}
      </section>

      <section className="card pad record-section" aria-labelledby="record-done">
        <h2 id="record-done">{t("record.done")}</h2>
        {done.visits.length > 0 ? (
          <>
            <h3>{t("record.visits")}</h3>
            {visits}
          </>
        ) : null}
        {done.notices.length > 0 ? (
          <>
            <h3>{t("record.notices")}</h3>
            <ul className="plain record-list">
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
            <h3>{t("record.acceptance")}</h3>
            <p className="m-0">
              <Status kind="done">{t("acceptance.accepted", { date: formatDate(done.acceptance.accepted_on), how: done.acceptance.how.label })}</Status>
            </p>
            {done.acceptance.reserved.length > 0 ? <p className="mt-1 mb-0">{t("acceptance.reserved", { labels: labels(done.acceptance.reserved) })}</p> : null}
          </>
        ) : null}
        {done.objections.length > 0 ? (
          <>
            <h3>{t("record.objections")}</h3>
            <ul className="returns">
              {done.objections.map((objection) => (
                <li key={objection.id}>
                  <Status kind="critical">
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
            <h3>{t("record.results")}</h3>
            <ul className="plain record-list">
              {done.results.map((result) => (
                <li key={result.visit_id}>
                  <p className="m-0">
                    <Status kind="done">{t("record.resultLine", { shape: result.shape, date: formatDate(result.created_at) })}</Status>
                  </p>
                  <p className="row gap-2 m-0">
                    <code className="digest">{result.digest}</code>
                    <Copy text={result.digest} label={`${t("record.copy")}: ${t("record.digest")}`} firm={!isDesk} />
                  </p>
                </li>
              ))}
            </ul>
          </>
        ) : null}
        {isDesk ? (
          <>
            <h3>{t("record.marks")}</h3>
            {done.marks.length === 0 ? (
              <p className="soft m-0">{t("record.noMarks")}</p>
            ) : (
              <ul className="plain record-list">
                {done.marks.map((mark) => (
                  <li key={mark.kind}>
                    <Status kind="info">{mark.detail ? `${mark.label}: ${mark.detail}` : mark.label}</Status>
                  </li>
                ))}
              </ul>
            )}
          </>
        ) : null}
      </section>

      <section className="card pad record-section" aria-labelledby="record-owed">
        <h2 id="record-owed">{t("record.owed")}</h2>
        {owed.lines.length === 0 ? (
          <p className="soft m-0">{t("record.nothing")}</p>
        ) : (
          <table className="table stack record-lines" aria-label={t("record.lines")}>
            <thead>
              <tr>
                <th scope="col">{t("record.columns.item")}</th>
                <th scope="col">{t("record.columns.reason")}</th>
                <th scope="col" className="c-money">
                  {t("record.columns.amount")}
                </th>
                <th scope="col">{t("record.columns.state")}</th>
              </tr>
            </thead>
            <tbody>
              {owed.lines.map((line) => (
                <tr key={line.key}>
                  <th scope="row">{line.item_label}</th>
                  <td data-label={t("record.columns.reason")}>{line.sentence}</td>
                  <td className="c-money num" data-label={t("record.columns.amount")}>
                    {line.amount.text}
                  </td>
                  <td data-label={t("record.columns.state")}>
                    <Status kind={LINE_KIND[line.state]}>{line.state_label}</Status>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {owed.statement ? (
          <div className="record-statement">
            <h3>{t("record.statement", { week: owed.statement.week.label })}</h3>
            <dl className="facts">
              <div>
                <dt>{t("record.statementState")}</dt>
                <dd>{owed.statement.state.label}</dd>
              </div>
              {owed.statement.sealed_at ? (
                <div>
                  <dt>{t("record.sealedAt")}</dt>
                  <dd>{formatDate(owed.statement.sealed_at)}</dd>
                </div>
              ) : null}
              <div>
                <dt>{t("record.due")}</dt>
                <dd>{formatDate(owed.statement.due_on)}</dd>
              </div>
              <div>
                <dt>{t("record.paid")}</dt>
                <dd>{owed.statement.paid_on ? formatDate(owed.statement.paid_on) : "—"}</dd>
              </div>
              {owed.statement.digest ? (
                <div className="wide">
                  <dt>{t("record.digest")}</dt>
                  <dd className="row gap-2">
                    <code className="digest">{owed.statement.digest}</code>
                    <Copy text={owed.statement.digest} label={`${t("record.copy")}: ${t("record.digest")} ${owed.statement.week.label}`} firm={!isDesk} />
                  </dd>
                </div>
              ) : null}
            </dl>
            <p className="m-0">{statementLink(owed.statement.id, t("record.toStatement"))}</p>
          </div>
        ) : (
          <p className="soft mb-0">{t("record.noStatement")}</p>
        )}
      </section>
    </Page>
  );
}

/** A page whose Akte is not there yet: the service's sentence for a job never submitted, or a failure. */
export function RecordPending({ query, title }: { query: UseQueryResult<JobRecord>; title: string }) {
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
