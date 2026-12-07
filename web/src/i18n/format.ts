// German numbers, dates and money. The locale and the time zone are fixed:
// a business date is a Europe/Berlin calendar date wherever the screen is read.
const LOCALE = "de-DE";
const ZONE = "Europe/Berlin";

const integer = new Intl.NumberFormat(LOCALE);
const euro = new Intl.NumberFormat(LOCALE, { style: "currency", currency: "EUR" });
const parts = (zone: string, withTime: boolean) =>
  new Intl.DateTimeFormat(LOCALE, {
    timeZone: zone,
    weekday: "short",
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    ...(withTime ? { hour: "2-digit", minute: "2-digit", hourCycle: "h23" as const } : {}),
  });
const berlin = parts(ZONE, true);
const utc = parts("UTC", false);

type Parts = { weekday: string; day: string; month: string; year: string; hour: string; minute: string };

/** A calendar day (`2027-01-31`) or an RFC 3339 instant, split into German parts. */
function read(moment: string): Parts | null {
  const day = /^(\d{4})-(\d{2})-(\d{2})$/.exec(moment);
  // A calendar day belongs to no zone: it is formatted where it was written.
  const date = day ? new Date(Date.UTC(Number(day[1]), Number(day[2]) - 1, Number(day[3]))) : new Date(moment);
  if (Number.isNaN(date.getTime())) return null;
  const found: Record<string, string> = {};
  for (const part of (day ? utc : berlin).formatToParts(date)) found[part.type] = part.value;
  return {
    weekday: (found.weekday ?? "").replace(".", ""),
    day: found.day ?? "",
    month: found.month ?? "",
    year: found.year ?? "",
    hour: found.hour ?? "",
    minute: found.minute ?? "",
  };
}

/** `5.400` */
export const formatNumber = (value: number): string => integer.format(value);

/** `38,50 €` from the exact decimal `38.50`; the digits never pass through a float. */
export const formatMoney = (amount: string): string =>
  /^-?\d+(\.\d+)?$/.test(amount) ? euro.format(amount as `${number}`) : amount;

/** `1.234,56 €` from integer cents: euros and cents are split as integers, so no digit is ever rounded. */
export function formatCents(cents: number): string {
  if (!Number.isSafeInteger(cents)) return "";
  const sign = cents < 0 ? "-" : "";
  const whole = Math.abs(cents);
  const euros = String(Math.trunc(whole / 100)).replace(/\B(?=(\d{3})+$)/g, ".");
  return `${sign}${euros},${String(whole % 100).padStart(2, "0")} €`;
}

/** `31.01.2027` */
export function formatDate(moment: string): string {
  const p = read(moment);
  return p ? `${p.day}.${p.month}.${p.year}` : moment;
}

/**
 * The moment just before a deadline ends. The interface states a deadline as the
 * instant it is over, the start of the next day; the day to show is the one before.
 * A calendar day is itself.
 */
export function lastDay(end: string): string {
  if (/^\d{4}-\d{2}-\d{2}$/.test(end)) return end;
  const at = Date.parse(end);
  return Number.isNaN(at) ? end : new Date(at - 1).toISOString();
}

/** `Do, 26.11.2026` */
export function formatWeekday(moment: string): string {
  const p = read(moment);
  return p ? `${p.weekday}, ${p.day}.${p.month}.${p.year}` : moment;
}

const HALF_DAY = { morning: "vormittags", afternoon: "nachmittags" } as const;

/** `Di, 01.12.2026, 08:00–10:00`, `Di, 01.12.2026, vormittags`, or the day alone: the precision that was agreed. */
export function formatAgreed(agreed: { on: string; from: string | null; until: string | null; half_day?: keyof typeof HALF_DAY | null }): string {
  const day = formatWeekday(agreed.on);
  if (agreed.from && agreed.until) return `${day}, ${agreed.from}–${agreed.until}`;
  return agreed.half_day ? `${day}, ${HALF_DAY[agreed.half_day]}` : day;
}

/** `Di, 15.12.2026 oder Mi, 16.12.2026, nachmittags`: a household's wish, each day as named. */
export function formatWish(request: { days: readonly string[]; half_day?: keyof typeof HALF_DAY | null }): string {
  const days = request.days.map(formatWeekday).join(" oder ");
  return request.half_day ? `${days}, ${HALF_DAY[request.half_day]}` : days;
}

/** `Do, 19.11.2026 08:00` */
export function formatDateTime(instant: string): string {
  const p = read(instant);
  return p ? `${p.weekday}, ${p.day}.${p.month}.${p.year} ${p.hour}:${p.minute}` : instant;
}

/** Whether two instants read the same to the minute: a phone's finish time and the service's receipt are told apart only when they differ. */
export const sameMinute = (a: string, b: string): boolean => formatDateTime(a) === formatDateTime(b);

/** `07:42` in Berlin. */
export function formatTime(instant: string): string {
  const p = read(instant);
  return p ? `${p.hour}:${p.minute}` : instant;
}

/** `48143–48149`, or the one postcode. */
export function formatPostcodes(postcodes: readonly string[]): string {
  const sorted = [...postcodes].sort();
  const first = sorted[0];
  const last = sorted[sorted.length - 1];
  if (!first || !last) return "";
  return first === last ? first : `${first}–${last}`;
}

/** `48231, 48233 und 48301` */
export const formatList = (items: readonly string[]): string => new Intl.ListFormat(LOCALE, { type: "conjunction" }).format(items);
