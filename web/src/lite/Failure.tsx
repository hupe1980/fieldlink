import type { ReactNode } from "react";
import { shapes } from "../ui/shapes";
import { Button } from "./Button";

type Props = { title: string; text: string; retry?: string | undefined; onRetry?: (() => void) | undefined; children?: ReactNode };

/** A failure with its reason and a way forward. */
export function Failure({ title, text, retry, onRetry, children }: Props) {
  const Icon = shapes.no;
  return (
    <div className="state card error" role="alert">
      <Icon />
      <h2>{title}</h2>
      <p>{text}</p>
      {retry && onRetry ? <Button onClick={onRetry}>{retry}</Button> : null}
      {children}
    </div>
  );
}
