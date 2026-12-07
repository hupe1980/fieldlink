// The service's clock as the phone knows it. A visit's finish time is stamped on it:
// the phone's own clock may be wrong, and in development mode the service's is simulated.
const CLOCK = "fieldlink.monteur.clock";

/** The service's clock as last read, against the phone's: a wrong phone clock and the development mode's simulated one both hold. */
export function noteClock(serviceNow: string) {
  const offset = Date.parse(serviceNow) - Date.now();
  if (Number.isNaN(offset)) return;
  try {
    localStorage.setItem(CLOCK, String(offset));
  } catch {
    /* the phone's own clock then */
  }
}

/** Now, on the service's clock as far as the phone knows it, and never before `notBefore`. */
export function serviceNow(notBefore?: string): string {
  let offset = 0;
  try {
    offset = Number(localStorage.getItem(CLOCK) ?? 0) || 0;
  } catch {
    /* the phone's own clock */
  }
  const now = Date.now() + offset;
  const floor = notBefore ? Date.parse(notBefore) : Number.NaN;
  return new Date(Number.isNaN(floor) ? now : Math.max(now, floor)).toISOString();
}
