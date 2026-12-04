import { formatDateTime } from "../i18n/format";

export type TimelineEntry = { id: string; at: string; label: string; note?: string | undefined; by?: string | undefined };

/** What happened, oldest first; the last entry is where things stand. */
export function Timeline({ entries }: { entries: readonly TimelineEntry[] }) {
  return (
    <ol className="timeline">
      {entries.map((entry) => (
        <li key={entry.id}>
          {entry.label}
          {entry.note ? <span className="note">{entry.note}</span> : null}
          <span className="when">
            <time dateTime={entry.at}>{formatDateTime(entry.at)}</time>
            {entry.by ? ` · ${entry.by}` : null}
          </span>
        </li>
      ))}
    </ol>
  );
}
