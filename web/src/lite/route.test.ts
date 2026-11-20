import { describe, expect, it } from "vitest";
import { address, createLiteClient } from "../api/lite";
import { match, path } from "./route";

describe("the path matcher", () => {
  it("reads the parameters of a path under its pattern", () => {
    expect(match("/einsatz/auftrag/:id", "/einsatz/auftrag/job-1")).toEqual({ id: "job-1" });
    expect(match("/einsatz/auftrag/:id/:step/:capture", "/einsatz/auftrag/j/old-meter/old-photo/")).toEqual({ id: "j", step: "old-meter", capture: "old-photo" });
    expect(match("/einsatz", "/einsatz/")).toEqual({});
  });
  it("is null for another address", () => {
    expect(match("/einsatz/auftrag/:id", "/einsatz")).toBeNull();
    expect(match("/einsatz/auftrag/:id", "/einsatz/auftrag/1/fertig")).toBeNull();
    expect(match("/a/:key", "/b/x")).toBeNull();
    expect(match("/a/:key", "/a/%E0%A4%A")).toBeNull();
  });
  it("writes what it reads back, whatever a segment holds", () => {
    const written = path("einsatz", "auftrag", "a/b c?#");
    expect(written).toBe("/einsatz/auftrag/a%2Fb%20c%3F%23");
    expect(match("/einsatz/auftrag/:id", written)).toEqual({ id: "a/b c?#" });
  });
});

describe("the light client", () => {
  it("fills the path and leaves absent query parameters out", () => {
    expect(address("/api/v1/jobs/{id}/photos/{digest}", { path: { id: "a b", digest: "sha256:ff" } })).toBe("/api/v1/jobs/a%20b/photos/sha256%3Aff");
    expect(address("/api/v1/einsatz/jobs", { query: { day: "2026-11-24", cursor: undefined, limit: null } })).toBe("/api/v1/einsatz/jobs?day=2026-11-24");
  });
  it("sends the credential as a bearer token, never in the address, and reports a 401", async () => {
    const seen: Request[] = [];
    const real = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      seen.push(new Request(new URL(String(input), location.origin), init));
      return new Response(JSON.stringify({ code: "unauthorised" }), { status: 401, headers: { "content-type": "application/problem+json" } });
    }) as typeof fetch;
    try {
      let refused = 0;
      const client = createLiteClient(() => "flm_secret", () => (refused += 1));
      const result = await client.GET("/api/v1/me");
      expect(result.response.status).toBe(401);
      expect(result.error).toMatchObject({ code: "unauthorised" });
      expect(refused).toBe(1);
      expect(seen[0]?.headers.get("authorization")).toBe("Bearer flm_secret");
      expect(seen[0]?.url).not.toContain("flm_secret");
    } finally {
      globalThis.fetch = real;
    }
  });
});
