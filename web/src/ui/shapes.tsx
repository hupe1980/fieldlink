// The status shapes and the mark: inline SVG, so the screens load no image and no icon font.
import type { ReactNode } from "react";

const svg = (children: ReactNode, className = "icon") => (
  <svg className={className} viewBox="0 0 24 24" aria-hidden="true" focusable="false">
    {children}
  </svg>
);

/** The five status shapes. Each has its own outline, so none depends on colour. */
export const shapes = {
  yes: () =>
    svg(
      <>
        <circle className="i-fill" cx="12" cy="12" r="10" />
        <path className="i-cut" d="M7.5 12.5l3 3 6-6.5" />
      </>,
    ),
  no: () =>
    svg(
      <>
        <path className="i-fill" d="M8 2h8l6 6v8l-6 6H8l-6-6V8z" />
        <path className="i-cut" d="M8.5 8.5l7 7m0-7l-7 7" />
      </>,
    ),
  mark: () =>
    svg(
      <>
        <path className="i-fill" d="M12 2.5l10.5 18.5h-21z" />
        <path className="i-cut" d="M12 9.5v5m0 3v.01" />
      </>,
    ),
  wait: () =>
    svg(
      <>
        <path className="i-fill" d="M12 1.5L22.5 12 12 22.5 1.5 12z" />
        <path className="i-cut" d="M8 12h.01M12 12h.01M16 12h.01" />
      </>,
    ),
  open: () =>
    svg(
      <>
        <circle className="i-ring" cx="12" cy="12" r="9" />
        <circle className="i-fill" cx="12" cy="12" r="2.5" />
      </>,
    ),
} as const;
export type Shape = keyof typeof shapes;

export const Brand = () => (
  <svg className="brand-mark" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
    <rect className="brand-a" x="3" y="3" width="11" height="11" rx="3.5" />
    <rect className="brand-b" x="10" y="10" width="11" height="11" rx="3.5" />
  </svg>
);
