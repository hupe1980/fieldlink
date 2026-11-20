// A refusal as the service states it (RFC 9457), or the lack of an answer.
import type { Schemas } from "./lite";

type Wire = Schemas["Problem"];
export type ProblemCode = Wire["code"] | "offline" | "unknown";

/** The stable prefix of every problem `type`; the code is its last segment. */
export const PROBLEM_TYPE = "https://fieldlink.dev/problems/";

export class ApiProblem extends Error {
  readonly status: number;
  readonly code: ProblemCode;
  /** A German sentence from the service, shown as it is; absent when the service did not answer. */
  readonly detail: string | null;
  readonly faults: readonly { field: string; code: string; sentence: string }[];
  /** The earliest day on which a refusal for a missing right no longer holds, where waiting cures it. */
  readonly from: string | null;

  constructor(status: number, code: ProblemCode, detail: string | null, faults: ApiProblem["faults"] = [], from: string | null = null) {
    super(detail ?? code);
    this.name = "ApiProblem";
    this.status = status;
    this.code = code;
    this.detail = detail;
    this.faults = faults;
    this.from = from;
  }

  static from(status: number, body: unknown): ApiProblem {
    const wire = (body && typeof body === "object" ? body : {}) as Partial<Wire>;
    const fromType = typeof wire.type === "string" && wire.type.startsWith(PROBLEM_TYPE) ? wire.type.slice(PROBLEM_TYPE.length) : undefined;
    const code = (wire.code ?? fromType ?? "unknown") as ProblemCode;
    return new ApiProblem(
      status,
      code,
      typeof wire.detail === "string" ? wire.detail : null,
      Array.isArray(wire.faults) ? wire.faults : [],
      typeof wire.from === "string" ? wire.from : null,
    );
  }

  static offline(): ApiProblem {
    return new ApiProblem(0, "offline", null);
  }
}

/** The sentence for a failure: the service's own when it gave one, else the caller's words for no answer and for anything else. */
export const problemSentence = (error: unknown, words: { offline: string; unknown: string }): string =>
  error instanceof ApiProblem ? (error.detail ?? (error.code === "offline" ? words.offline : words.unknown)) : words.unknown;
