import { beforeEach, describe, expect, it } from "vitest";
import { dropDraft, forgetDrafts, readDraft, readingFault, replacePhoto, setCapture, setOutcome, toDecimal } from "./draft";
import { entries, identify, readEntry, resetStore } from "./store";

beforeEach(() => resetStore("m-1"));

describe("a visit's draft", () => {
  it("is written to the Monteur's store under the visit's id at every change", async () => {
    setCapture("v1", "old-serial", { kind: "scan", value: "1ESY1160131375", entered: "typed" });
    setCapture("v1", "old-reading", { kind: "reading", values: { "1.8.1": "45210,5" } });
    expect(await readEntry("m-1:draft:v1")).toMatchObject({
      captures: { "old-serial": { kind: "scan", value: "1ESY1160131375", entered: "typed" }, "old-reading": { values: { "1.8.1": "45210,5" } } },
    });
    expect(await readEntry("m-1:draft:v2")).toBeUndefined();
  });

  it("is read back after a reload", async () => {
    setCapture("v1", "old-photo", { kind: "photo", digest: "sha256:aa", kept: { reason: "too-dark", note: null } });
    setOutcome("v1", { outcome: "no-access", reason: "room-locked" });
    await forgetDrafts();
    const draft = readDraft("v1");
    expect(draft.captures["old-photo"]).toEqual({ kind: "photo", digest: "sha256:aa", kept: { reason: "too-dark", note: null } });
    expect(draft.outcome).toEqual({ outcome: "no-access", reason: "room-locked", note: "", photo: null });
  });

  it("loses a capture that is taken back, and everything when the visit ends", async () => {
    setCapture("v1", "marks", { kind: "choice", option: "intact" });
    setCapture("v1", "marks", null);
    expect(readDraft("v1").captures).toEqual({});
    setCapture("v1", "marks", { kind: "choice", option: "damaged" });
    dropDraft("v1");
    expect(await readEntry("m-1:draft:v1")).toBeUndefined();
    expect(readDraft("v1").captures).toEqual({});
  });

  it("names the service's digest once a photo on the phone has been sent", () => {
    setCapture("v1", "old-photo", { kind: "photo", digest: "local:p1", kept: null });
    setOutcome("v1", { photo: "local:p2" });
    replacePhoto("local:p1", "sha256:aa");
    replacePhoto("local:p2", "sha256:bb");
    expect(readDraft("v1").captures["old-photo"]).toEqual({ kind: "photo", digest: "sha256:aa", kept: null });
    expect(readDraft("v1").outcome.photo).toBe("sha256:bb");
  });

  it("is another person's under another link, and not shown", async () => {
    setCapture("v1", "marks", { kind: "choice", option: "intact" });
    await identify("m-2");
    expect(readDraft("v1").captures).toEqual({});
    expect(await entries("draft")).toEqual([]);
    await identify("m-1");
    expect(readDraft("v1").captures).toEqual({ marks: { kind: "choice", option: "intact" } });
  });
});

describe("a typed reading", () => {
  it("is sent with a dot where a comma was typed", () => {
    expect(toDecimal("45210,5")).toBe("45210.5");
    expect(toDecimal(" 1200 ")).toBe("1200");
    expect(toDecimal("0.25")).toBe("0.25");
  });

  it("is refused at the field for other characters, and for too many digits", () => {
    for (const fine of ["0", "45210,5", "123456789012,123", "7.5", ""]) expect(readingFault(fine), fine).toBeNull();
    for (const odd of ["12a", "1,2,3", "-5", "1 000", ",5", "5,", "1e3", "1.000,5"]) expect(readingFault(odd), odd).toBe("characters");
    for (const long of ["1234567890123", "1,2345"]) expect(readingFault(long), long).toBe("digits");
  });
});
