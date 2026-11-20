import type { ReactNode } from "react";
import { shapes, type Shape } from "./shapes";

/** A status: a shape, a word and a colour. There are five kinds and no sixth. */
export function Status({ kind, children }: { kind: Shape; children: ReactNode }) {
  const Icon = shapes[kind];
  return (
    <span className={`status status-${kind}`}>
      <Icon />
      {children}
    </span>
  );
}
