import type { ReactNode } from "react";
import { Icon, STATUS_ICON } from "./Icon";

/** The stack's four statuses, and `neutral` for a state that is none of them. */
export type StatusKind = keyof typeof STATUS_ICON | "neutral";

/** A state as its word, its icon and its tint, always together; `neutral` is grey text in an outline. */
export function Status({ kind, children }: { kind: StatusKind; children: ReactNode }) {
  return (
    <span className={`status status-${kind}`}>
      {kind === "neutral" ? null : <Icon name={STATUS_ICON[kind]} className="icon" />}
      {children}
    </span>
  );
}
