// An iCalendar entry (RFC 5545) for an agreed appointment that keeps its precision:
// a day or a half day is an all-day entry, a window a timed one in Europe/Berlin.
// A half day never becomes a clock window: nobody agreed one.

export type Agreed = { on: string; from: string | null; until: string | null; half_day: "morning" | "afternoon" | null };
export type Entry = { uid: string; stamp: Date; agreed: Agreed; summary: string; description: string };

// The zone's rules since 1996, which every calendar program applies to the entry's local times.
const BERLIN = [
  "BEGIN:VTIMEZONE",
  "TZID:Europe/Berlin",
  "BEGIN:DAYLIGHT",
  "TZOFFSETFROM:+0100",
  "TZOFFSETTO:+0200",
  "TZNAME:CEST",
  "DTSTART:19700329T020000",
  "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU",
  "END:DAYLIGHT",
  "BEGIN:STANDARD",
  "TZOFFSETFROM:+0200",
  "TZOFFSETTO:+0100",
  "TZNAME:CET",
  "DTSTART:19701025T030000",
  "RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU",
  "END:STANDARD",
  "END:VTIMEZONE",
];

/** A TEXT value: backslash, semicolon, comma and line breaks escaped. */
export const text = (value: string): string =>
  value.replace(/\\/g, "\\\\").replace(/;/g, "\\;").replace(/,/g, "\\,").replace(/\r?\n/g, "\\n");

const encoder = new TextEncoder();

/** A content line folded at 75 octets, never inside a character; a continuation starts with a space. */
export function fold(line: string): string {
  const parts: string[] = [];
  let current = "";
  let octets = 0;
  for (const char of line) {
    const size = encoder.encode(char).length;
    const limit = parts.length === 0 ? 75 : 74;
    if (octets + size > limit) {
      parts.push(current);
      current = "";
      octets = 0;
    }
    current += char;
    octets += size;
  }
  parts.push(current);
  return parts.join("\r\n ");
}

const day = (iso: string) => iso.replaceAll("-", "");
const clock = (hhmm: string) => `${hhmm.replace(":", "")}00`;
const utcStamp = (at: Date) => at.toISOString().replace(/[-:]/g, "").replace(/\.\d{3}/, "");
const nextDay = (iso: string) => new Date(Date.parse(`${iso}T00:00:00Z`) + 86_400_000).toISOString().slice(0, 10);

/** The whole calendar file, CRLF line ends. */
export function calendar({ uid, stamp, agreed, summary, description }: Entry): string {
  const timed = agreed.from !== null && agreed.until !== null;
  const when = timed
    ? [`DTSTART;TZID=Europe/Berlin:${day(agreed.on)}T${clock(agreed.from ?? "")}`, `DTEND;TZID=Europe/Berlin:${day(agreed.on)}T${clock(agreed.until ?? "")}`]
    : [`DTSTART;VALUE=DATE:${day(agreed.on)}`, `DTEND;VALUE=DATE:${day(nextDay(agreed.on))}`];
  const lines = [
    "BEGIN:VCALENDAR",
    "VERSION:2.0",
    "PRODID:-//fieldlink//Termin//DE",
    "CALSCALE:GREGORIAN",
    ...(timed ? BERLIN : []),
    "BEGIN:VEVENT",
    `UID:${uid}`,
    `DTSTAMP:${utcStamp(stamp)}`,
    ...when,
    `SUMMARY:${text(summary)}`,
    `DESCRIPTION:${text(description)}`,
    // An all-day entry does not block the day; a window does.
    `TRANSP:${timed ? "OPAQUE" : "TRANSPARENT"}`,
    "END:VEVENT",
    "END:VCALENDAR",
  ];
  return `${lines.map(fold).join("\r\n")}\r\n`;
}

/** A stable id for the link's entry that does not reveal the key: a new download updates the same entry. */
export async function uidOf(key: string): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(`termin:${key}`)));
  const hex = Array.from(digest.slice(0, 16), (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex}@fieldlink`;
}
