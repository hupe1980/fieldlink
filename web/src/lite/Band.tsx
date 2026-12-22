import type { ReactNode } from "react";
import { Icon, STATUS_ICON } from "../ui/Icon";

type Props = {
  /** A stack status: `critical` for a refusal or a failure, `info` for a wait, `done` for a result. */
  kind?: "critical" | "info" | "done" | "plain";
  /** Read out at once (`alert`) or when the reader pauses (`status`). */
  urgent?: boolean;
  id?: string;
  action?: ReactNode;
  children: ReactNode;
};

/** A sentence across the screen that says what is the matter, with at most one thing to do about it. */
export function Band({ kind = "info", urgent = false, id, action, children }: Props) {
  return (
    <div className={`band band-${kind}`} role={urgent ? "alert" : "status"} {...(id ? { id, tabIndex: -1 } : {})}>
      {kind === "plain" ? null : <Icon name={STATUS_ICON[kind]} className="icon" />}
      <div className="band-text">{children}</div>
      {action}
    </div>
  );
}
