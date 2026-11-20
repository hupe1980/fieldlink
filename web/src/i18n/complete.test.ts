import { describe, expect, it } from "vitest";

const german = import.meta.glob<Record<string, object>>("./de/*.ts", { eager: true });
const english = import.meta.glob<Record<string, object>>("./en/*.ts", { eager: true });

/** Every leaf as `path → its placeholders`; a plural counts as its two forms. */
function leaves(node: unknown, path = ""): Map<string, string> {
  if (typeof node === "string") return new Map([[path, [...node.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort().join(",")]]);
  const found = new Map<string, string>();
  for (const [key, value] of Object.entries(node as object)) for (const [at, holes] of leaves(value, `${path}.${key}`)) found.set(at, holes);
  return found;
}

describe("the English dictionaries", () => {
  it("exist for every German file", () => {
    expect(Object.keys(german).length).toBeGreaterThanOrEqual(6);
    expect(Object.keys(english).map((file) => file.replace("./en/", ""))).toEqual(Object.keys(german).map((file) => file.replace("./de/", "")));
  });

  it.each(Object.keys(german))("%s is translated key for key, placeholder for placeholder", (file) => {
    const source = leaves(german[file]);
    const translated = leaves(english[file.replace("./de/", "./en/")]);
    expect([...translated.keys()]).toEqual([...source.keys()]);
    for (const [path, holes] of source) expect(translated.get(path), path).toBe(holes);
    for (const text of translated.keys()) expect(text).not.toBe("");
  });
});
