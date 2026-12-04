// What a scanned code says, and reading codes with the camera where the browser can.

// Rust's `str::trim` removes the characters with the Unicode property White_Space;
// JavaScript's `trim` differs by two (U+0085, U+FEFF), so the set is written out.
const BLANK = "\\t-\\r \\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000";
const EDGES = new RegExp(`^[${BLANK}]+|[${BLANK}]+$`, "g");
const trim = (text: string) => text.replace(EDGES, "");

/**
 * The serial a scan is compared by, exactly as the service's `scan::serial_of`:
 * the `AA` field of a meter label's frame (`{V1`, one field per line, `}`), else
 * the text without surrounding blanks. Nothing else is recognised.
 */
export function serialOf(scan: string): string {
  const text = trim(scan);
  const lines = text.split("\n").map((line) => line.replace(/\r+$/, ""));
  if (lines.length < 2 || lines[0] !== "{V1" || lines[lines.length - 1] !== "}") return text;
  const field = lines.slice(1, -1).find((line) => line.startsWith("AA"));
  const serial = field === undefined ? "" : trim(field.slice(2));
  return serial || text;
}

/** The longest scan the service takes, in bytes. */
export const MAX_SCAN_BYTES = 4096;
export const scanFits = (text: string) => new TextEncoder().encode(text).length <= MAX_SCAN_BYTES;

// ── Reading codes ────────────────────────────────────────────────────────────

type Detected = { rawValue: string };
type Detector = { detect(source: CanvasImageSource): Promise<Detected[]> };
type DetectorClass = { new (options: { formats: string[] }): Detector; getSupportedFormats(): Promise<string[]> };

/** What a meter's label may be printed as. */
const WANTED = ["data_matrix", "code_128", "qr_code"];

/**
 * A reader for the codes this browser can read, or `null` when it reads none:
 * the serial is then typed. No reader is brought along.
 */
export async function codeReader(): Promise<Detector | null> {
  const Reader = (globalThis as { BarcodeDetector?: DetectorClass }).BarcodeDetector;
  if (!Reader) return null;
  try {
    const formats = (await Reader.getSupportedFormats()).filter((format) => WANTED.includes(format));
    return formats.length > 0 ? new Reader({ formats }) : null;
  } catch {
    return null;
  }
}

/** The first code in the camera's picture right now, as it was read. */
export async function readCode(reader: Detector, video: HTMLVideoElement): Promise<string | null> {
  if (video.readyState < 2) return null;
  try {
    return (await reader.detect(video))[0]?.rawValue ?? null;
  } catch {
    return null;
  }
}
