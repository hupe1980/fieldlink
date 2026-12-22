import type { ReactNode } from "react";
import { Icon } from "../ui/Icon";
import { Button } from "./Button";

type Props = { title: string; text: string; retry?: string | undefined; onRetry?: (() => void) | undefined; children?: ReactNode };

/** A failure with its reason and a way forward. */
export function Failure({ title, text, retry, onRetry, children }: Props) {
  return (
    <div className="state card error" role="alert">
      <Icon name="warn" className="icon" />
      <h2>{title}</h2>
      <p>{text}</p>
      {retry && onRetry ? <Button onClick={onRetry}>{retry}</Button> : null}
      {children}
    </div>
  );
}
