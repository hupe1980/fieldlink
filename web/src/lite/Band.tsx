import type { ReactNode } from "react";
import { shapes } from "../ui/shapes";

type Props = {
  /** `no` for a refusal, `warn` for something to act on, `yes` for a result. */
  kind?: "warn" | "no" | "yes" | "plain";
  /** Read out at once (`alert`) or when the reader pauses (`status`). */
  urgent?: boolean;
  id?: string;
  action?: ReactNode;
  children: ReactNode;
};

const ICON = { warn: shapes.mark, no: shapes.no, yes: shapes.yes, plain: null } as const;

/** A sentence across the screen that says what is the matter, with at most one thing to do about it. */
export function Band({ kind = "warn", urgent = false, id, action, children }: Props) {
  const Icon = ICON[kind];
  return (
    <div className={`band band-${kind}`} role={urgent ? "alert" : "status"} {...(id ? { id, tabIndex: -1 } : {})}>
      {Icon ? <Icon /> : null}
      <div className="band-text">{children}</div>
      {action}
    </div>
  );
}
