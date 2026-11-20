import type { ReactNode } from "react";
import { Button as AriaButton, type ButtonProps as AriaButtonProps } from "react-aria-components";

export const cls = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(" ");

type Props = Omit<AriaButtonProps, "children" | "className" | "isPending"> & {
  /** `primary` once per screen or row; `quiet` for what may be ignored. */
  variant?: "default" | "primary" | "quiet";
  /** The phone's one primary action: 56 px high, full width. */
  large?: boolean;
  /** The action is under way: the button keeps its focus and place, shows a spinner and takes no second press. */
  isPending?: boolean;
  className?: string;
  children: ReactNode;
};

/** A button. The result of its action is announced by the screen, not by the button. */
export function Button({ variant = "default", large = false, isPending = false, className, children, onPress, type, ...props }: Props) {
  return (
    <AriaButton
      {...props}
      type={isPending ? "button" : (type ?? "button")}
      {...(onPress && !isPending ? { onPress } : {})}
      {...(isPending ? { "aria-disabled": true, "data-pending": true } : {})}
      className={cls("btn", variant !== "default" && variant, large && "large", className)}
    >
      {isPending ? <span className="spinner" aria-hidden="true" /> : null}
      {children}
    </AriaButton>
  );
}
