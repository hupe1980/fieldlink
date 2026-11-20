import { memo, type ReactNode } from "react";
import { Cell, Column, Row, Table as AriaTable, TableBody, TableHeader } from "react-aria-components";

export type TableColumn<R> = {
  id: string;
  header: string;
  cell: (row: R) => ReactNode;
  /** Written before the value where a narrow screen stacks the cells. */
  prefix?: string;
};

type Props<R> = {
  label: string;
  columns: readonly TableColumn<R>[];
  rows: readonly R[];
  rowId: (row: R) => string;
  /** Rows are links: arrow keys move between them, Enter opens one. */
  href: (row: R) => string;
  /** `stack` lays each row out as labelled values on a narrow screen, for tables of another shape than the job list. */
  layout?: "rows" | "stack";
};

/** A table whose rows are links. On a narrow screen each row becomes a compact block. */
function TableOf<R extends object>({ label, columns, rows, rowId, href, layout = "rows" }: Props<R>) {
  return (
    <AriaTable aria-label={label} className={`table ${layout}`} selectionMode="none">
      <TableHeader>
        {columns.map((column, index) => (
          <Column key={column.id} id={column.id} isRowHeader={index === 0}>
            {column.header}
          </Column>
        ))}
      </TableHeader>
      <TableBody>
        {rows.map((row) => (
          <Row key={rowId(row)} id={rowId(row)} href={href(row)}>
            {columns.map((column) => (
              <Cell key={column.id} {...(column.prefix ? { "data-label": column.prefix } : {})}>
                {column.cell(row)}
              </Cell>
            ))}
          </Row>
        ))}
      </TableBody>
    </AriaTable>
  );
}

/** Rebuilds its rows only when its props change: a keystroke elsewhere on the page leaves a long table alone. */
export const Table = memo(TableOf) as typeof TableOf;
