// The firm's reads of its money, statements and Akte, with the firm's link.
import { queryOptions } from "@tanstack/react-query";
import type { FirmJobDetail, Page, StatementLine } from "../api/contract";
import { call } from "../api/lite";
import { firmApi } from "./queries";


export const firmStatementsQuery = queryOptions({
  queryKey: ["firm", "statements"],
  queryFn: () => call(firmApi.GET("/api/v1/firm/statements")),
});

export const firmStatementQuery = (id: string) =>
  queryOptions({ queryKey: ["firm", "statements", id], queryFn: () => call(firmApi.GET("/api/v1/firm/statements/{id}", { params: { path: { id } } })) });

/** A statement's lines, all of them: the walk follows the cursor, 500 at a time, and stops after ten pages. */
export const firmStatementLinesQuery = (id: string) =>
  queryOptions({
    queryKey: ["firm", "statements", id, "lines"],
    queryFn: async () => {
      const found: StatementLine[] = [];
      let cursor: string | null = null;
      for (let page = 0; page < 10; page += 1) {
        const batch: Page<StatementLine> = await call(firmApi.GET("/api/v1/firm/statements/{id}/lines", { params: { path: { id }, query: { limit: 500, ...(cursor ? { cursor } : {}) } } }));
        found.push(...batch.items);
        cursor = batch.next_cursor;
        if (!cursor) break;
      }
      return found;
    },
  });

export const firmRecordQuery = (id: string) => queryOptions({ queryKey: ["firm", "record", id], queryFn: () => call(firmApi.GET("/api/v1/firm/jobs/{id}/record", { params: { path: { id } } })) });

export type { FirmJobDetail };
