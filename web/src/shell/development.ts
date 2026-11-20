import { useQuery } from "@tanstack/react-query";
import { sessionQuery } from "../api/queries";
import { sawDevelopment } from "../api/session";

/** Whether the service runs in development mode, as far as this browser knows without asking. */
export function useDevelopment(): boolean {
  const { data } = useQuery({ ...sessionQuery, enabled: false });
  return data?.development ?? sawDevelopment();
}
