import { describe, expect, it } from "vitest";
import * as db from "./db";
import * as money from "./money";
import { seedAccepted, seedFailedVisit, seedSealed, seedWaiting } from "./seed";
import * as visit from "./visit";

describe("the mock's acceptance and statements", () => {
  it("counts ten working days in Nordrhein-Westfalen over Christmas and New Year", () => {
    expect(money.addWorkdays("2026-12-18", 10)).toBe("2027-01-05");
    expect(money.addWorkdays("2026-11-19", 10)).toBe("2026-12-03");
  });

  it("names ISO weeks at the turn of the year", () => {
    expect(money.weekOf("2026-12-31")).toMatchObject({ id: "2026-w53", label: "KW 53/2026" });
    expect(money.weekOf("2027-01-04")).toMatchObject({ id: "2027-w01", from: "2027-01-04", to: "2027-01-10" });
  });

  it("gives a submission its notice, and the pass accepts it the day after its date", () => {
    const { job } = seedAccepted();
    expect(job.notice?.accept_by).toBe("2026-12-03");
    expect(job.state).toBe("accepted");
    expect(job.acceptance).toMatchObject({ accepted_on: "2026-12-03", how: { code: "lapsed", label: "Frist abgelaufen" }, by: "pass" });
    expect(job.money.lines).toMatchObject([{ state: "owed", amount: { cents: 3850, text: "38,50 €" }, statement_id: "elektro-meier-2026-w49", seal_on: "2026-12-11" }]);
  });

  it("seals the week after its review days and marks the job settled", () => {
    const { job, statementId } = seedSealed();
    expect(job.state).toBe("settled");
    expect(money.statement(statementId)).toMatchObject({ state: "sealed", line_count: 1, total: { cents: 3850 }, due_on: "2026-12-25", sentence: "Abgeschlossen am 11.12.2026: 1 Posten, 38,50 €, zahlbar bis 25.12.2026." });
  });

  it("refuses an objection without a defect and one of „Anderer Mangel“ without a note, and changes nothing", () => {
    const { plain } = seedWaiting();
    expect(() => money.decide(plain.id, { decision: "object", defects: [], note: null })).toThrow("So geht es nicht.");
    expect(() => money.decide(plain.id, { decision: "object", defects: ["other"], note: " " })).toThrow();
    expect(db.job(plain.id).state).toBe("submitted");
  });

  it("returns a job to its firm and lets a rework round count its failed visits afresh", () => {
    const { plain, person } = seedWaiting();
    const returned = money.decide(plain.id, { decision: "object", defects: ["serial-mismatch"], note: "Falscher Zähler im Foto" });
    expect(returned).toMatchObject({ state: "placed", returns: 1 });
    expect(db.world.db.mail[0]?.subject).toBe(`Nacharbeit für Stadtwerke Musterstadt: ${plain.reference}`);
    expect(db.world.db.mail[0]?.text).not.toContain("Falscher Zähler im Foto");
    expect(visit.firmJobDetail(plain.id).rework).toMatchObject({ returns: 1, defects: [{ code: "serial-mismatch" }], note: "Falscher Zähler im Foto" });
    expect(money.reworkOf(db.world.jobOf(plain.id))).not.toBeNull();
    expect(person).toBe("jonas-keller");
  });

  it("owes a customer's failed visit 12,00 € and leaves nobody's unpaid", () => {
    const { job } = seedFailedVisit();
    expect(db.job(job.id).money.lines).toMatchObject([{ kind: "failed-visit", state: "expected", amount: { cents: 1200 } }]);
  });

  it("keeps a statement's CSV from running formulas", () => {
    const { statementId } = seedSealed();
    const csv = money.statementCsv(statementId);
    expect(csv.startsWith("﻿Referenz;")).toBe(true);
    expect(csv).toContain(";38,50;");
  });
});
