// What the start page remembers of the road: what each step produced, for this tab.
import { useSyncExternalStore } from "react";

export type RoadState = {
  arrival?: string;
  check?: { ready: number; total: number; refused: number };
  imported?: { created: number; packages: number; package: string };
  calledOff?: { due: string };
  mail?: { subject: string; offerPath: string };
  taken?: boolean;
  back?: { count: number };
  /** The secret is not kept here: it is shown once, by the page that got it. */
  subscription?: { id: string; delivered: boolean; status: number | null; error: string | null };
  assigned?: { count: number; name: string };
  submitted?: { job: string; reference: string };
  result?: { type: string; subject: string };
  accepted?: { sentences: string[] };
  sealed?: { sentences: string[]; statement: string | null; job: string | null };
  record?: { job: string };
};

const KEY = "fieldlink.road";
const read = (): RoadState => {
  try {
    return JSON.parse(sessionStorage.getItem(KEY) ?? "{}") as RoadState;
  } catch {
    return {};
  }
};

let state = read();
const listeners = new Set<() => void>();

export function setRoad(next: RoadState) {
  state = next;
  try {
    sessionStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    /* the road is remembered as long as the page */
  }
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export const useRoad = (): RoadState => useSyncExternalStore(subscribe, () => state, () => state);

/** The command lines that do what a step's button did. */
export function commands(origin: string, road: RoadState, offerKey: string | undefined, day = "<day>") {
  const auth = `-H "Authorization: Bearer $TOKEN"`;
  const v1 = `${origin}/api/v1`;
  const list = "examples/field-work/liste.csv";
  return {
    check: {
      curl: [
        `TOKEN=$(curl -s "${v1}/dev/session?role=coordinator" | jq -r .token)`,
        `curl -s ${auth} -F file=@${list} ${v1}/arrivals`,
        `curl -s -X POST ${auth} ${v1}/arrivals/${road.arrival ?? "<id>"}/check`,
      ],
      cli: `fieldlink job import ${list} --server ${origin} --dry-run`,
    },
    import: {
      curl: [`curl -s -X POST ${auth} ${v1}/arrivals/${road.arrival ?? "<id>"}/commit`],
      cli: `fieldlink job import ${list} --server ${origin}`,
    },
    callOff: { curl: [`curl -s -X POST ${auth} ${v1}/packages/${road.imported?.package ?? "<id>"}/call-off`], cli: null },
    mail: { curl: [`curl -s ${v1}/dev/mail`], cli: null },
    take: {
      curl: [`curl -s -X POST -H "Origin: ${origin}" -H "Content-Type: application/json" -d '{}' ${v1}/offers/${offerKey ?? "<key>"}/take`],
      cli: null,
    },
    back: {
      curl: [`curl -s ${auth} ${v1}/packages/${road.imported?.package ?? "<id>"}`, `curl -s ${auth} "${v1}/events?limit=100"`],
      cli: `fieldlink job why PM-4711 --server ${origin}`,
    },
    subscribe: {
      curl: [
        `curl -s -X POST ${auth} -H "Content-Type: application/json" -d '{"name":"Testempfänger","url":"${v1}/dev/sink","filters":[{"any":[{"prefix":{"type":"de.fieldlink.job."}},{"prefix":{"type":"de.fieldlink.visit."}}]}]}' ${v1}/subscriptions`,
        `curl -s -X POST ${auth} ${v1}/subscriptions/${road.subscription?.id ?? "<id>"}/ping`,
      ],
      cli: null,
    },
    assign: {
      curl: [
        `FIRM=$(curl -s "${v1}/dev/session?role=firm" | jq -r .token)`,
        `curl -s -X POST -H "Authorization: Bearer $FIRM" ${v1}/firm/people/jonas-keller/link`,
        `curl -s -X POST -H "Authorization: Bearer $FIRM" -H "Content-Type: application/json" -d '{"person":"jonas-keller","day":"${day}","jobs":null,"street":{"postcode":"48143","street":"Hauptstraße"}}' ${v1}/firm/assignments`,
      ],
      cli: null,
    },
    visit: {
      curl: [`MONTEUR=$(curl -s "${v1}/dev/session?role=monteur" | jq -r .token)`, `curl -s -H "Authorization: Bearer $MONTEUR" ${v1}/field/jobs`],
      cli: null,
    },
    result: {
      curl: [`curl -s ${v1}/dev/sink`, `curl -s ${auth} ${v1}/jobs/${road.submitted?.job ?? "<id>"}/result`],
      cli: `fieldlink job result ${road.submitted?.reference ?? "PM-4712"} --server ${origin}`,
    },
    accept: {
      curl: [`curl -s -X POST -H "Content-Type: application/json" -d '{"until":"accepted"}' ${v1}/dev/play`],
      cli: `fieldlink play --until accepted --server ${origin}`,
    },
    seal: {
      curl: [`curl -s -X POST -H "Content-Type: application/json" -d '{"until":"sealed"}' ${v1}/dev/play`],
      cli: `fieldlink play --until sealed --server ${origin}`,
    },
    record: {
      curl: [`curl -s ${auth} -o record.zip ${v1}/jobs/${road.sealed?.job ?? road.submitted?.job ?? "<id>"}/record/bundle`],
      cli: `fieldlink record export ${road.submitted?.reference ?? "PM-4712"} --server ${origin} --out record.zip && fieldlink record verify record.zip`,
    },
  } as const;
}
