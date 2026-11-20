import type { AnchorHTMLAttributes, MouseEvent } from "react";
import { navigate } from "./location";

type Props = Omit<AnchorHTMLAttributes<HTMLAnchorElement>, "href"> & { to: string; replace?: boolean };

/** A link within the entry: a real address, followed without loading the document again. */
export function Link({ to, replace = false, onClick, ...props }: Props) {
  const follow = (event: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(event);
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    navigate(to, { replace });
  };
  return <a {...props} href={to} onClick={follow} />;
}
