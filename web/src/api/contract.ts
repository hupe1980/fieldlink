// Short names for the generated shapes of acceptance, statements and the Akte,
// and the defects' codes.
import type { Schemas } from "./lite";

type S = Schemas;
export type Coded = S["Reason"];
export type Money = S["Money"];
export type Week = S["Week"];
export type Notice = S["Notice"];
export type Acceptance = S["Acceptance"];
export type Objection = S["Objection"];
export type Mark = S["Mark"];
export type Rework = S["Rework"];
export type LineState = S["LineState"];
export type MoneyLine = S["MoneyLine"];
export type JobMoney = S["JobMoney"];
export type ResultEntry = S["ResultEntry"];
export type JobState = S["JobState"];
export type JobListItem = S["JobListItem"];
export type Job = S["Job"];
export type AcceptanceInput = S["AcceptanceInput"];
export type AcceptanceItem = S["AcceptanceItem"];
export type Page<T> = { items: T[]; next_cursor: string | null };
export type FirmJob = S["FirmJob"];
export type FirmJobDetail = S["FirmJobDetail"];
export type StatementState = S["StatementState"];
export type StatementSummary = S["StatementSummary"];
export type LineObjection = S["LineObjection"];
export type Statement = S["Statement"];
export type StatementLine = S["StatementLine"];
export type LineObjectionInput = S["LineObjectionInput"];
/** The reasons a firm objects to a line for; the wire carries them as text. */
export type LineObjectionReason = "price-wrong" | "party-wrong" | "missing-line" | "other";
export type Answer = S["Answer"];
export type RecordNachweis = S["RecordNachweis"];
export type JobRecord = S["JobRecord"];
export type InboxKind = S["InboxKind"];
export type InboxItem = S["InboxItem"];
export type FieldJob = S["FieldJob"];
export type PlayStep = S["PlayUntil"];
export type PlayReport = S["PlayReport"];

/** The defects an objection or a reservation names, with their German labels. */
export const DEFECTS = ["serial-mismatch", "reading-implausible", "photo-unusable", "seals-damaged", "installation-faulty", "other"] as const;
export type Defect = (typeof DEFECTS)[number];
