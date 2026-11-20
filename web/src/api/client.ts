// The only way the screens reach the service: `openapi-fetch` over the types
// of schema.d.ts. A path, method or field the document lacks does not type-check.
import createClient, { type Middleware } from "openapi-fetch";
import type { Paths } from "./lite";

export { call, type Schemas } from "./lite";

const TOKEN = "fieldlink.token";

const storage = (): Storage | null => {
  try {
    return sessionStorage;
  } catch {
    return null;
  }
};

/** The coordinator's token; it lives as long as the tab. */
export const token = (): string | null => storage()?.getItem(TOKEN) ?? null;
export const setToken = (value: string | null) => {
  if (value) storage()?.setItem(TOKEN, value);
  else storage()?.removeItem(TOKEN);
};

let onUnauthorised = () => {};
/** Called when the service refuses the stored token. */
export const whenUnauthorised = (listener: () => void) => {
  onUnauthorised = listener;
};

const auth: Middleware = {
  onRequest({ request, schemaPath }) {
    // An offer's key is its capability; the token never travels with it.
    const bearer = schemaPath.startsWith("/api/v1/offers/") ? null : token();
    if (bearer) request.headers.set("authorization", `Bearer ${bearer}`);
    request.headers.set("accept", "application/json, application/problem+json");
    return request;
  },
  onResponse({ response, schemaPath }) {
    if (response.status === 401 && !schemaPath.startsWith("/api/v1/dev/")) {
      setToken(null);
      onUnauthorised();
    }
    return response;
  },
};

// `fetch` is looked up per call, so a test double or service worker installed
// after this module loads is still used.
export const api = createClient<Paths>({
  baseUrl: typeof location === "undefined" ? "" : location.origin,
  fetch: (request) => globalThis.fetch(request),
});
api.use(auth);

/** A fresh key for a `POST` that creates, so a repeated click or a retry creates nothing twice. */
export const idempotencyKey = () => ({ "Idempotency-Key": crypto.randomUUID() });
