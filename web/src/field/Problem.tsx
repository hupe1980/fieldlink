import { ApiProblem, problemSentence } from "../api/problem";
import { Band } from "../lite/Band";
import { useT } from "./i18n";

/** A refusal in the service's words, each fault's sentence with it. Nothing for a lost connection: the band above says that. */
export function Problem({ error }: { error: unknown }) {
  const t = useT();
  if (!error || (error instanceof ApiProblem && error.code === "offline")) return null;
  const faults = error instanceof ApiProblem ? error.faults : [];
  return (
    <Band kind="critical" urgent>
      <p>{problemSentence(error, { offline: t("field.connection.lost"), unknown: t("field.failed") })}</p>
      {faults.length > 0 ? (
        <ul className="e-plain">
          {faults.map((fault) => (
            <li key={`${fault.field}-${fault.code}`}>{fault.sentence}</li>
          ))}
        </ul>
      ) : null}
    </Band>
  );
}
