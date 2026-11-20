// The development helpers of Einsatz arrive only when the service says it runs
// in development mode; a production page never fetches them.
import { useEffect, useState } from "react";
import type * as DevModule from "./dev";

type Dev = typeof DevModule;

export function useDev(development: boolean): Dev | null {
  const [dev, setDev] = useState<Dev | null>(null);
  useEffect(() => {
    if (!development) return;
    let live = true;
    void import("./dev").then(
      (module) => live && setDev(module),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [development]);
  return development ? dev : null;
}
