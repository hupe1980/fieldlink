// The sender: what waits on the phone goes to the service while Einsatz is open,
// when it opens, when the connection returns and every 30 seconds while
// something waits. Photos go first, oldest first; a visit goes once its photos
// are the service's. The service answers a repeat as it answered the first send,
// so a send cut off anywhere is simply sent again.
import { ApiProblem } from "../api/problem";
import type { Schemas } from "../api/lite";
import { dropDraft, replacePhoto } from "./draft";
import {
  allLocalPhotos,
  allWaiting,
  dropPhoto,
  dropWait,
  LOCAL,
  markArrived,
  queueVisit,
  refusePhoto,
  replaceInWaits,
  updateWait,
  waitingFor,
  type Refusal,
  type WaitingVisit,
} from "./kept";
import { serviceNow } from "./clock";
import { isOffline } from "./net";
import { endVisit, refreshStale, submitVisit, uploadPhoto, type Ended } from "./queries";
import { namespace, onNamespace } from "./store";

const EVERY = 30_000;
/** How a refusal reads on the phone: the service's sentence and those of its faults. */
export function refusalOf(error: unknown): Refusal {
  if (error instanceof ApiProblem) return { code: error.code, detail: error.detail ?? "", sentences: error.faults.map((fault) => fault.sentence) };
  return { code: "unknown", detail: "", sentences: [] };
}

/** Whether a failure means „try again later": no connection, or the link is no longer taken (a new one will send it). */
const later = (error: unknown) => isOffline(error) || (error instanceof ApiProblem && error.status === 401);

async function sendPhotos(visit?: string): Promise<boolean> {
  for (const photo of allLocalPhotos()) {
    if (photo.reason || (visit && photo.visit !== visit)) continue;
    try {
      const held = await uploadPhoto(photo.job, photo.visit, photo.photo.capture, photo.blob);
      const local = `${LOCAL}${photo.id}`;
      replacePhoto(local, held.digest);
      replaceInWaits(local, held.digest);
      dropPhoto(photo.id);
    } catch (error) {
      if (later(error)) return false;
      const refusal = refusalOf(error);
      refusePhoto(photo.id, refusal.detail);
      updateWait(photo.visit, { state: "needs", refusal });
    }
  }
  return true;
}

/** Send one waiting visit whose photos are the service's. The service's answer, or `null` when it waits on. */
async function sendVisit(wait: WaitingVisit): Promise<Ended | null> {
  if (wait.state === "needs" || JSON.stringify(wait.body).includes(`"${LOCAL}`)) return null;
  updateWait(wait.visit, { state: "sending" });
  try {
    const body = { ...wait.body, finished_at: wait.finished_at };
    const ended =
      wait.kind === "submit"
        ? await submitVisit(wait.job, wait.visit, body as Schemas["SubmitVisit"])
        : await endVisit(wait.job, wait.visit, body as Schemas["OutcomeInput"]);
    dropWait(wait.visit);
    dropDraft(wait.visit);
    markArrived(wait.job);
    return ended;
  } catch (error) {
    if (later(error)) {
      updateWait(wait.visit, { state: "stored" });
      throw error;
    }
    updateWait(wait.visit, { state: "needs", refusal: refusalOf(error) });
    return null;
  }
}

let running: Promise<void> | null = null;
let onArrived: (count: number) => void = () => undefined;

/** Send what waits, once at a time. */
export function flush(): Promise<void> {
  if (!namespace()) return Promise.resolve();
  running ??= (async () => {
    try {
      if (!(await sendPhotos())) return;
      let arrived = 0;
      for (const wait of allWaiting()) {
        try {
          if (await sendVisit(wait)) arrived += 1;
        } catch {
          return;
        }
      }
      if (arrived > 0) {
        onArrived(arrived);
        refreshStale();
      }
    } finally {
      running = null;
    }
  })();
  return running;
}

/**
 * „Fertig" or „Geht nicht": the visit is frozen on the phone with the time the
 * Monteur finished, and sent at once if the connection allows. The service's
 * answer when it took the visit; `null` when it waits on the phone; a refusal is
 * thrown and the visit waits for the Monteur.
 */
export async function finishVisit(wait: Omit<WaitingVisit, "queued_at" | "state" | "refusal" | "finished_at">, startedAt: string): Promise<Ended | null> {
  await queueVisit({ ...wait, finished_at: serviceNow(startedAt) });
  await running;
  if (!(await sendPhotos(wait.visit))) return null;
  // Read again: the photos' digests are now the service's.
  const entry = waitingFor(wait.visit);
  if (!entry) return null;
  try {
    const ended = await sendVisit(entry);
    if (ended) return ended;
  } catch {
    return null;
  }
  const after = waitingFor(wait.visit);
  if (after?.state === "needs" && after.refusal) throw new WaitRefused(after.refusal);
  return null;
}

/** The service refused a visit sent at „Fertig". */
export class WaitRefused extends Error {
  constructor(readonly refusal: Refusal) {
    super(refusal.detail);
  }
}

let started = false;
/** Start sending: now, when the connection returns, and every 30 seconds while something waits. `arrived` hears how many visits the service took. */
export function startSender(arrived: (count: number) => void) {
  onArrived = arrived;
  if (started) return;
  started = true;
  const tick = () => {
    if (allWaiting().length > 0 || allLocalPhotos().some((photo) => !photo.reason)) void flush();
  };
  window.addEventListener("online", () => {
    refreshStale();
    void flush();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") tick();
  });
  setInterval(tick, EVERY);
  void flush();
}

// What another link of the same Monteur left is sent as soon as his link names him.
onNamespace(async () => {
  if (started) void flush();
});
