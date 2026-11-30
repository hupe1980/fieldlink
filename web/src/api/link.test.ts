import { http, HttpResponse } from "msw";
import { afterEach, describe, expect, it } from "vitest";
import { server } from "../mocks/node";
import { createLinkClient, linkKey, takeLinkKey } from "./link";

const FIRM = `flf_${"a".repeat(43)}`;
const MONTEUR = `flm_${"B-_9".repeat(10)}abc`;

afterEach(() => history.replaceState(null, "", "/"));

describe("a link's key", () => {
  it("is taken from the fragment, stored, and gone from the address", () => {
    history.replaceState(null, "", `/einsatz?tag=2026-11-24#${MONTEUR}`);
    expect(takeLinkKey("monteur")).toBe(true);
    expect(linkKey("monteur")).toBe(MONTEUR);
    expect(localStorage.getItem("fieldlink.monteur")).toBe(MONTEUR);
    expect(location.pathname + location.search + location.hash).toBe("/einsatz?tag=2026-11-24");
    expect(linkKey("firm")).toBeNull();
  });

  it("of the other kind, or anything that is no key, is left where it is", () => {
    for (const fragment of [MONTEUR, "content", `flf_${"a".repeat(42)}`, `flf_${"a".repeat(44)}`, `flf_${"a".repeat(42)}!`, ""]) {
      history.replaceState(null, "", `/f#${fragment}`);
      expect(takeLinkKey("firm"), fragment).toBe(false);
      expect(linkKey("firm")).toBeNull();
      expect(location.hash).toBe(fragment ? `#${fragment}` : "");
    }
  });

  it("replaces an older key", () => {
    localStorage.setItem("fieldlink.firm", `flf_${"z".repeat(43)}`);
    history.replaceState(null, "", `/f#${FIRM}`);
    takeLinkKey("firm");
    expect(linkKey("firm")).toBe(FIRM);
  });

  it("keeps the current link when a request made with the previous link is refused", async () => {
    const replacement = `flf_${"b".repeat(43)}`;
    localStorage.setItem("fieldlink.firm", FIRM);
    server.use(http.get("*/api/v1/me", ({ request }) => {
      expect(request.headers.get("authorization")).toBe(`Bearer ${FIRM}`);
      localStorage.setItem("fieldlink.firm", replacement);
      return HttpResponse.json({ code: "unauthorised" }, { status: 401 });
    }));
    let refused = 0;
    const client = createLinkClient("firm", () => (refused += 1));

    expect((await client.GET("/api/v1/me")).response.status).toBe(401);
    expect(linkKey("firm")).toBe(replacement);
    expect(refused).toBe(0);
  });

  it("travels as a bearer token and is forgotten on a 401", async () => {
    const seen: (string | null)[] = [];
    let status = 200;
    server.use(
      http.get("*/api/v1/me", ({ request }) => {
        seen.push(request.headers.get("authorization"));
        expect(request.url).not.toContain("flf_");
        return HttpResponse.json(status === 200 ? {} : { code: "unauthorised" }, { status });
      }),
    );
    localStorage.setItem("fieldlink.firm", FIRM);
    let refused = 0;
    const client = createLinkClient("firm", () => (refused += 1));
    await client.GET("/api/v1/me");
    expect(seen).toEqual([`Bearer ${FIRM}`]);
    expect(refused).toBe(0);

    status = 401;
    await client.GET("/api/v1/me");
    expect(refused).toBe(1);
    expect(linkKey("firm")).toBeNull();
    await client.GET("/api/v1/me");
    expect(seen.at(-1)).toBeNull();
  });
});
