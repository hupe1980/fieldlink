// The light entries' way to the service: the calls of `openapi-fetch` that the
// screens use, typed by the same generated schema, in a fraction of its script.
// A path, method or field the document lacks does not type-check here either.
import type { Client } from "openapi-fetch";
import { ApiProblem } from "./problem";
import type { components, paths } from "./schema";

export type Schemas = components["schemas"];
export type Paths = paths;

type Options = {
  params?: { path?: Record<string, string>; query?: Record<string, unknown>; header?: Record<string, string> };
  body?: unknown;
  headers?: Record<string, string>;
  parseAs?: "json" | "blob" | "text";
  /** Sends the body as it is (a photo) instead of as JSON. */
  bodySerializer?: (body: unknown) => BodyInit;
  signal?: AbortSignal;
};

/** `{name}` filled from the path parameters, the query appended; an absent or `null` parameter is left out. */
export function address(template: string, params: Options["params"] = {}): string {
  const path = template.replace(/\{(\w+)\}/g, (_, name: string) => encodeURIComponent(params.path?.[name] ?? ""));
  const query = new URLSearchParams();
  for (const [name, value] of Object.entries(params.query ?? {})) if (value !== undefined && value !== null) query.set(name, String(value));
  const text = query.toString();
  return text ? `${path}?${text}` : path;
}

/**
 * A client for one credential. `bearer` is asked per call; `onUnauthorised` hears a `401`.
 * `fetch` is looked up per call, so a test double or service worker installed later is still used.
 */
export function createLiteClient(bearer: () => string | null, onUnauthorised: () => void = () => {}): Client<Paths> {
  const send = (method: string) => async (template: string, options: Options = {}) => {
    const headers = new Headers({ accept: "application/json, application/problem+json", ...options.params?.header, ...options.headers });
    const credential = bearer();
    if (credential) headers.set("authorization", `Bearer ${credential}`);
    let body: BodyInit | undefined;
    if (options.body !== undefined) {
      if (options.bodySerializer) body = options.bodySerializer(options.body);
      else {
        body = JSON.stringify(options.body);
        headers.set("content-type", "application/json");
      }
    }
    const response = await globalThis.fetch(address(template, options.params), { method, headers, ...(body === undefined ? {} : { body }), ...(options.signal ? { signal: options.signal } : {}) });
    if (response.status === 401 && credential === bearer()) onUnauthorised();
    if (!response.ok) return { error: await response.json().catch(() => undefined), response };
    if (response.status === 204 || response.headers.get("content-length") === "0") return { data: {}, response };
    return { data: await response[options.parseAs ?? "json"](), response };
  };
  return { GET: send("GET"), POST: send("POST"), PUT: send("PUT"), DELETE: send("DELETE") } as unknown as Client<Paths>;
}

type Result = { data?: unknown; error?: unknown; response: Response };

/** Await a call: the data on success, an `ApiProblem` otherwise. */
export async function call<R extends Result>(request: Promise<R>): Promise<NonNullable<R["data"]>> {
  let result: R;
  try {
    result = await request;
  } catch (error) {
    if (error instanceof ApiProblem) throw error;
    throw ApiProblem.offline();
  }
  if (!result.response.ok) throw ApiProblem.from(result.response.status, result.error);
  return result.data as NonNullable<R["data"]>;
}

/** Without a credential: an offer's key is its capability, and the development routes ask for none. */
export const open = createLiteClient(() => null);
