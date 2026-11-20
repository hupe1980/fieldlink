// German forms the Desk's visit and delivery screens need beyond dates and money.
const time = new Intl.DateTimeFormat("de-DE", { timeZone: "Europe/Berlin", hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

/** `09:31`, the time of day in Europe/Berlin. */
export function formatTime(instant: string): string {
  const at = new Date(instant);
  return Number.isNaN(at.getTime()) ? instant : time.format(at);
}

/** `45.210,5` from the exact decimal `45210.5`; the digits never pass through a float. Anything else is shown as it is. */
export function formatDecimal(value: string): string {
  const match = /^(\d+)(?:\.(\d+))?$/.exec(value);
  if (!match) return value;
  const whole = (match[1] ?? "").replace(/\B(?=(\d{3})+$)/g, ".");
  return match[2] ? `${whole},${match[2]}` : whole;
}

/** The host of an address, or the address itself when it is none. */
export function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** Put text on the clipboard; `false` where the browser will not. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}
