import type { ReactNode } from "react";
import { Cell, Column, Row, Table, TableBody, TableHeader } from "react-aria-components";

export type RowColumn<R> = {
  id: string;
  header: string;
  cell: (row: R) => ReactNode;
  /** Part of what names the row to a screen reader; the first column always is. */
  names?: boolean;
};

type Props<R> = { label: string; columns: readonly RowColumn<R>[]; rows: readonly R[]; rowId: (row: R) => string; href: (row: R) => string };

/** A table whose rows are links; on a narrow screen each row is a block of labelled values. */
export function Rows<R extends object>({ label, columns, rows, rowId, href }: Props<R>) {
  return (
    <Table aria-label={label} className="table stack" selectionMode="none">
      <TableHeader>
        {columns.map((column, index) => (
          <Column key={column.id} id={column.id} isRowHeader={index === 0 || column.names === true}>
            {column.header}
          </Column>
        ))}
      </TableHeader>
      <TableBody>
        {rows.map((row) => (
          <Row key={rowId(row)} id={rowId(row)} href={href(row)}>
            {columns.map((column, index) => (
              <Cell key={column.id} {...(index > 0 ? { "data-label": column.header } : {})}>
                {column.cell(row)}
              </Cell>
            ))}
          </Row>
        ))}
      </TableBody>
    </Table>
  );
}
