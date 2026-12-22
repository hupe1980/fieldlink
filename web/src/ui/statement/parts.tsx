// What the Desk's and the firm's statement pages share: the facts, the lines, „Warum?" and the objections.
import type { ReactNode } from "react";
import type { LineObjection, Statement, StatementLine, StatementState } from "../../api/contract";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { Button } from "../Button";
import { Sheet } from "../Sheet";
import { Copy } from "../Copy";
import { Icon } from "../Icon";
import type { StatusKind } from "../Status";
import { Status } from "../Status";

/** `3f2a 9c11 b7e0 …`: a fingerprint in groups a person can compare. */
export const grouped = (fingerprint: string) => fingerprint.replace(/\s+/g, "").replace(/(.{4})(?=.)/g, "$1 ");

export const STATEMENT_KIND: Record<StatementState, StatusKind> = { open: "neutral", review: "info", sealed: "done", paid: "done" };

/** „am 18.12.2026" before sealing, the day it was sealed after. */
export const sealText = (t: ReturnType<typeof useT>, statement: Pick<Statement, "seal_on" | "sealed_at">) =>
  statement.sealed_at ? formatDate(statement.sealed_at) : t("statement.sealOn", { date: formatDate(statement.seal_on) });

/** The statement's sentence, its notice, and its facts; the digest and key once sealed. */
export function StatementFacts({ statement, firm = false }: { statement: Statement; firm?: boolean }) {
  const t = useT();
  return (
    <>
      <div className="notice statement-notice mb-4">
        <Icon name="info" className="icon" />
        <p className="m-0">{statement.notice}</p>
      </div>
      <dl className="statement-facts">
        <div>
          <dt>{t("statement.state")}</dt>
          <dd>
            <Status kind={STATEMENT_KIND[statement.state]}>{statement.state_label}</Status>
          </dd>
        </div>
        <div>
          <dt>{t("statement.count")}</dt>
          <dd className="num">{statement.line_count}</dd>
        </div>
        <div>
          <dt>{t("statement.total")}</dt>
          <dd className="num strong">{statement.total.text}</dd>
        </div>
        <div>
          <dt>{statement.sealed_at ? t("statement.sealedAt") : t("statement.sealOnLabel")}</dt>
          <dd className="num">{formatDate(statement.sealed_at ?? statement.seal_on)}</dd>
        </div>
        <div>
          <dt>{t("statement.due")}</dt>
          <dd className="num">{formatDate(statement.due_on)}</dd>
        </div>
        <div>
          <dt>{t("statement.paid")}</dt>
          <dd className="num">{statement.paid_on ? formatDate(statement.paid_on) : "—"}</dd>
        </div>
        {statement.digest ? (
          <div className="wide">
            <dt>{t("statement.digest")}</dt>
            <dd className="row gap-2">
              <code className="digest">{statement.digest}</code>
              <Copy text={statement.digest} label={`${t("statement.copy")}: ${t("statement.digest")}`} firm={firm} />
            </dd>
          </div>
        ) : null}
        {statement.key_fingerprint ?? statement.kid ? (
          <div className="wide">
            <dt>{t("statement.key")}</dt>
            <dd className="row gap-2">
              <code className="digest">{statement.key_fingerprint ? grouped(statement.key_fingerprint) : statement.kid}</code>
              {statement.development ? <Status kind="info">{t("statement.developmentKey")}</Status> : null}
            </dd>
          </div>
        ) : null}
      </dl>
    </>
  );
}

type LinesProps = {
  lines: readonly StatementLine[];
  /** The link to a line's job, where the reader may follow it. */
  jobLink: (line: StatementLine) => ReactNode;
  /** The row's actions: „Warum?" and, for the firm, „Widersprechen". */
  actions: (line: StatementLine) => ReactNode;
};

/** The lines of a statement, in its order, the amounts right-aligned in tabular figures. */
export function LinesTable({ lines, jobLink, actions }: LinesProps) {
  const t = useT();
  return (
    <table className="table stack statement-lines" aria-label={t("statement.linesTable")}>
      <thead>
        <tr>
          <th scope="col">{t("statement.lineColumns.reference")}</th>
          <th scope="col">{t("statement.lineColumns.item")}</th>
          <th scope="col">{t("statement.lineColumns.cause")}</th>
          <th scope="col">{t("statement.lineColumns.date")}</th>
          <th scope="col" className="c-money">
            {t("statement.lineColumns.amount")}
          </th>
          <th scope="col">{t("statement.lineColumns.hint")}</th>
          <th scope="col">
            <span className="sr-only">{t("abnahme.columns.actions")}</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {lines.map((line) => (
          <tr key={line.key}>
            <th scope="row">{jobLink(line)}</th>
            <td data-label={t("statement.lineColumns.item")}>{line.item_label}</td>
            <td data-label={t("statement.lineColumns.cause")}>{line.cause.sentence}</td>
            <td className="num" data-label={t("statement.lineColumns.date")}>
              {formatDate(line.cause.on)}
            </td>
            <td className="c-money num" data-label={t("statement.lineColumns.amount")}>
              {line.amount.text}
            </td>
            <td>
              {line.objected_on ? <Status kind="info">{t("statement.objectedOn", { date: formatDate(line.objected_on) })}</Status> : null}
              {line.carried_from ? <span className="cell-note">{t("statement.carried", { week: line.carried_from.label })}</span> : null}
            </td>
            <td className="c-actions">{actions(line)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** „Warum?": the line's sentence, then every number and version it was computed from. */
export function WhyPanel({ line, onClose }: { line: StatementLine | undefined; onClose: () => void }) {
  const t = useT();
  const rows: [string, ReactNode][] = line
    ? [
        [t("statement.whyColumns.jobType"), line.job_type_label],
        [t("statement.whyColumns.item"), line.item_label],
        [t("statement.whyColumns.unit"), line.unit.text],
        [t("statement.whyColumns.quantity"), String(line.quantity)],
        [t("statement.whyColumns.amount"), line.amount.text],
        [t("statement.whyColumns.framework"), <code key="framework" className="digest">{line.framework_version}</code>],
        [t("statement.whyColumns.catalog"), <code key="catalog" className="digest">{line.catalog_version}</code>],
        [t("statement.whyColumns.cause"), line.cause.sentence],
      ]
    : [];
  return (
    <Sheet title={line ? t("statement.whyTitle", { amount: line.amount.text }) : t("statement.why")} isOpen={Boolean(line)} onOpenChange={(open) => !open && onClose()}>
      {line ? (
        <>
          <p>{line.why}</p>
          <table className="table why">
            <tbody>
              {rows.map(([label, value]) => (
                <tr key={label}>
                  <th scope="row">{label}</th>
                  <td className="num">{value}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      ) : null}
      <div className="sheet-actions">
        <Button large onPress={onClose}>
          {t("app.close")}
        </Button>
      </div>
    </Sheet>
  );
}

type ObjectionProps = {
  objections: readonly LineObjection[];
  /** How an answer reads: „Deine Antwort vom …" at the Desk, „Antwort vom …" for the firm. */
  answerHead: (date: string) => string;
  /** The action beside an unanswered objection, where there is one. */
  action?: (objection: LineObjection) => ReactNode;
};

/** Each objection to a statement: reason, target and day, the note quoted, then the answer. Every value is text. */
export function ObjectionList({ objections, answerHead, action }: ObjectionProps) {
  const t = useT();
  return (
    <ul className="plain objections">
      {objections.map((objection) => (
        <li key={objection.id} className="objection">
          <p className="m-0 strong">{t("statement.objectionHead", { reason: objection.reason.label, target: objection.reference ?? t("statement.whole"), date: formatDate(objection.created_at) })}</p>
          {objection.note ? <blockquote className="quote">{objection.note}</blockquote> : null}
          {objection.answer ? (
            <div className="answer-text">
              <p className="m-0 faint">{answerHead(formatDate(objection.answer.created_at))}</p>
              <p className="m-0">{objection.answer.text}</p>
            </div>
          ) : action ? (
            action(objection)
          ) : null}
        </li>
      ))}
    </ul>
  );
}
