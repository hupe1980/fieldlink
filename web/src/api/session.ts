// Who is at the Desk. In production a person enters the coordinator token
// once per tab; in development mode the service hands one out.
import { api, call, setToken, token, type Schemas } from "./client";
import { markDevelopment } from "./development";
import { ApiProblem } from "./problem";

export { sawDevelopment } from "./development";

async function developmentToken(): Promise<boolean> {
  try {
    const session = await call(api.GET("/api/v1/dev/session", { params: { query: { role: "coordinator" } } }));
    setToken(session.token);
    markDevelopment(true);
    return true;
  } catch (error) {
    if (error instanceof ApiProblem && error.status === 404) markDevelopment(false);
    return false;
  }
}

/** The signed-in coordinator, or `null` when a token must be asked for. */
export async function openSession(): Promise<Schemas["Me"] | null> {
  if (!token() && !(await developmentToken())) return null;
  try {
    return await call(api.GET("/api/v1/me"));
  } catch (error) {
    if (!(error instanceof ApiProblem) || error.status !== 401) throw error;
    // A token from before a reset of the development service: ask for a new one.
    if (!(await developmentToken())) return null;
    return await call(api.GET("/api/v1/me"));
  }
}
