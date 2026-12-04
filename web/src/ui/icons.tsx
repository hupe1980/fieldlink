// The line icons of the main entry. Inline SVG only.
import type { ReactNode } from "react";

export { Brand, shapes, type Shape } from "./shapes";

const svg = (children: ReactNode, className = "icon") => (
  <svg className={className} viewBox="0 0 24 24" aria-hidden="true" focusable="false">
    {children}
  </svg>
);

const line = (d: string) => () => svg(<path className="i-line" d={d} />);

export const InboxIcon = line("M3.5 13.5l2.6-7.6A2 2 0 0 1 8 4.5h8a2 2 0 0 1 1.9 1.4l2.6 7.6v4a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2zm0 0H8l1.2 2.5h5.6L16 13.5h4.5");
export const ImportIcon = line("M12 3.5v11m0 0l-4-4m4 4l4-4M4 15.5v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3");
export const JobsIcon = line("M8.5 6.5h11m-11 5.5h11m-11 5.5h11M4.5 6.5h.01M4.5 12h.01M4.5 17.5h.01");
export const PackageIcon = line("M12 3.5l8 4.2v8.6l-8 4.2-8-4.2V7.7zm0 8.4l8-4.2m-8 4.2v8.6m0-8.6L4 7.7m4-2.1l8 4.2");
export const SearchIcon = line("M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zm9.5 3l-4.8-4.8");
export const ChevronIcon = line("M7 10l5 5 5-5");
export const SheetIcon = line("M7 3.5h7l4.5 4.5v10.5a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2zm6.5 0V8.5h5M8.5 12.5h7m-7 4h7");
export const InfoIcon = line("M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zm0-10v5.5m0-8.5v.01");
export const CheckIcon = line("M5 12.5l4.5 4.5L19 7.5");
export const ArrowIcon = line("M5 12h14m0 0l-5-5m5 5l-5 5");
export const KeyIcon = line("M5 6.5h14a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 16V8A1.5 1.5 0 0 1 5 6.5zm2.5 4h.01m3 0h.01m3 0h.01m3 0h.01M8 14h8");
export const AcceptIcon = line("M9 4.5h6M9.5 3.5h5a1 1 0 0 1 1 1v1a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-1a1 1 0 0 1 1-1zM15.5 5H17a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h1.5M8.5 13.5l2.5 2.5 4.5-5");
export const StatementIcon = line("M6 3.5h12v17l-2-1.5-2 1.5-2-1.5-2 1.5-2-1.5-2 1.5zM9 8h6m-6 4h6m-6 4h3");
export const DownloadIcon = line("M12 3.5v11m0 0l-4-4m4 4l4-4M4 15.5v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3");
export const AboIcon = line("M13 4.5h6.5V11m0-6.5L11 13M9.5 6.5h-3a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-3");
