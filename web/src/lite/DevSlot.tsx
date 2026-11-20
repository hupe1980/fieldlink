import { useEffect, useState, type ComponentType } from "react";
import { sawDevelopment } from "../api/development";

type Line = ComponentType<{ role: "firm" | "monteur" }>;

/** The development line, where the service was seen in development mode; otherwise nothing, and nothing is fetched. */
export function DevSlot({ role, known = false }: { role: "firm" | "monteur"; known?: boolean }) {
  const [Line, setLine] = useState<Line | null>(null);
  const wanted = known || sawDevelopment();
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    void import("./DevLine").then(
      (module) => live && setLine(() => module.DevLine),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [wanted]);
  return Line ? <Line role={role} /> : null;
}
