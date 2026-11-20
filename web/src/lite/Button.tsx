import type { ButtonHTMLAttributes, ReactNode } from "react";

export const cls = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(" ");

type Props = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "className" | "children"> & {
  /** `primary` once per screen; `quiet` for what may be ignored. */
  variant?: "default" | "primary" | "quiet";
  /** The phone's one primary action: 56 px high, full width. */
  large?: boolean;
  /** The action is under way: the button keeps its focus and place, shows a spinner and takes no second tap. */
  pending?: boolean;
  className?: string;
  children: ReactNode;
};

/** A plain button in the look of the Desk's, for the entries that load no component library. */
export function Button({ variant = "default", large = false, pending = false, className, children, onClick, type = "button", ...props }: Props) {
  return (
    <button
      {...props}
      type={pending ? "button" : type}
      onClick={pending ? undefined : onClick}
      {...(pending ? { "aria-disabled": true, "data-pending": true } : {})}
      className={cls("btn", variant !== "default" && variant, large && "large", className)}
    >
      {pending ? <span className="spinner" aria-hidden="true" /> : null}
      {children}
    </button>
  );
}
