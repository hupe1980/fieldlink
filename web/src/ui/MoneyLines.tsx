import type { ReactNode } from "react";
import type { LineState, MoneyLine } from "../api/contract";
import type { StatusKind } from "./Status";
import { Status } from "./Status";

/** What a line's state looks like: nothing yet, waiting, settled, or not paid. */
export const LINE_KIND: Record<LineState, StatusKind> = { expected: "neutral", owed: "info", sealed: "done", paid: "done", "not-paid": "critical", refused: "critical" };

type Props = { lines: readonly MoneyLine[]; empty: string; statementLink: (id: string) => ReactNode };

/** A job's money, one line each: the service's sentence, its state as a status, and the way to its statement. */
export function MoneyLines({ lines, empty, statementLink }: Props) {
  if (lines.length === 0) return <p className="soft m-0">{empty}</p>;
  return (
    <ul className="money-lines">
      {lines.map((line) => (
        <li key={line.key}>
          <p className="m-0">{line.sentence}</p>
          <p className="row gap-2 m-0">
            <Status kind={LINE_KIND[line.state]}>{line.state_label}</Status>
            {line.statement_id ? statementLink(line.statement_id) : null}
          </p>
        </li>
      ))}
    </ul>
  );
}
