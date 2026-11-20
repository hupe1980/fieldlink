// Addresses of the light entries: a pattern matched against a path, and a path
// written from its segments.

/** The parameters of `path` under `pattern` (`/einsatz/auftrag/:id`), or `null` when it is another address. */
export function match(pattern: string, path: string): Record<string, string> | null {
  const want = pattern.split("/").filter(Boolean);
  const have = path.split("/").filter(Boolean);
  if (want.length !== have.length) return null;
  const found: Record<string, string> = {};
  for (const [index, part] of want.entries()) {
    const segment = have[index] ?? "";
    if (part.startsWith(":")) {
      try {
        found[part.slice(1)] = decodeURIComponent(segment);
      } catch {
        return null;
      }
    } else if (part !== segment) return null;
  }
  return found;
}

/** A path from its segments, each written so that `match` reads it back. */
export const path = (...segments: string[]): string => `/${segments.map(encodeURIComponent).join("/")}`;
