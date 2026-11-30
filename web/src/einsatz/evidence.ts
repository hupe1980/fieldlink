// A visit's draft as the domain function reads it, and as the service takes it.
// The browser states no finding of its own: a photo's `sharp` is the service's
// verdict on the upload, and a reason for keeping counts only where the service
// allowed keeping.
import type { Schemas } from "../api/lite";
import { toDecimal, validText, type Draft, type Kept } from "./draft";

type JobDetail = Schemas["EinsatzJobDetail"];
type Capture = Schemas["Capture"];
type KeepReason = Schemas["EinsatzHome"]["keep_reasons"][number];
export type Place = { step: Schemas["Step"]; capture: Capture; n: number; total: number };

/** Every capture of the job in the catalogue's order, counted over the job. */
export function places(job: Pick<JobDetail, "steps">): Place[] {
  const all = job.steps.flatMap((step) => step.captures.map((capture) => ({ step, capture })));
  return all.map((place, index) => ({ ...place, n: index + 1, total: all.length }));
}

/** What a kept photo's evidence says: the reason's label, or „Anderes: {note}" for the reason that needs a note. */
export function keptText(reasons: readonly KeepReason[], kept: Kept): string {
  const reason = reasons.find((candidate) => candidate.code === kept.reason);
  const note = kept.note?.trim();
  return reason?.needs_note && note ? `${reason.label}: ${note}` : (reason?.label ?? kept.reason);
}

/** The job's facts as the domain function takes them. */
export const factsOf = (job: JobDetail) => ({ ...(job.serial ? { device: { serial: job.serial } } : {}), registers: job.registers, facts: job.facts });

/** The evidence the draft amounts to. A capture without a value is absent; a photo the service no longer holds is absent too. */
export function evidenceOf(job: JobDetail, draft: Draft, reasons: readonly KeepReason[]): { captures: Record<string, unknown> } {
  const captures: Record<string, unknown> = {};
  for (const { capture } of places(job)) {
    const value = draft.captures[capture.id];
    if (!value || value.kind !== capture.kind) continue;
    if (value.kind === "scan") {
      if (value.value.trim()) captures[capture.id] = { scan: value.value };
    } else if (value.kind === "reading") {
      const typed = Object.entries(value.values).filter(([, text]) => text.trim() !== "");
      if (typed.length > 0) captures[capture.id] = { reading: Object.fromEntries(typed.map(([code, text]) => [code, toDecimal(text)])) };
    } else if (value.kind === "photo") {
      const photo = job.photos.findLast((candidate) => candidate.digest === value.digest && candidate.capture === capture.id);
      if (photo) captures[capture.id] = { photo: { digest: photo.digest, findings: { sharp: photo.sharp }, kept: value.kept && photo.may_keep ? keptText(reasons, value.kept) : null } };
    } else if (value.kind === "text" || value.kind === "opaque") {
      captures[capture.id] = { [value.kind]: value.value };
    } else {
      captures[capture.id] = { choice: value.option };
    }
  }
  return { captures };
}

/** The submission: every capture that has a value, readings with a dot. */
export function submissionOf(job: JobDetail, draft: Draft): Schemas["SubmitVisit"] {
  const captures: Schemas["SubmitVisit"]["captures"] = {};
  for (const { capture } of places(job)) {
    const value = draft.captures[capture.id];
    if (!value || value.kind !== capture.kind) continue;
    if (value.kind === "scan") captures[capture.id] = { kind: "scan", value: value.value, entered: value.entered };
    else if (value.kind === "reading") captures[capture.id] = { kind: "reading", values: Object.fromEntries(Object.entries(value.values).map(([code, text]) => [code, toDecimal(text)])) };
    else if (value.kind === "photo") captures[capture.id] = { kind: "photo", digest: value.digest, kept: value.kept ? { reason: value.kept.reason as Schemas["KeepCode"], note: value.kept.note } : null };
    else if (value.kind === "choice") captures[capture.id] = { kind: "choice", option: value.option };
    else captures[capture.id] = value;
  }
  return { captures };
}

/** Whether a capture holds something to go on with: the first one that does not is where „Weiter" leads. */
export function hasValue(job: JobDetail, draft: Draft, capture: Capture): boolean {
  const value = draft.captures[capture.id];
  if (!value || value.kind !== capture.kind) return false;
  if (value.kind === "scan") return value.value.trim() !== "";
  if (value.kind === "reading") return job.registers.every((register) => (value.values[register.code] ?? "").trim() !== "");
  if (value.kind === "photo") return job.photos.some((photo) => photo.digest === value.digest && (photo.sharp || (value.kept !== null && photo.may_keep)));
  if (value.kind === "text") return validText(value.value);
  if (value.kind === "opaque") return value.value.length > 0;
  return true;
}
