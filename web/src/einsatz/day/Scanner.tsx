import { useState, type FormEvent } from "react";
import { Button } from "../../lite/Button";
import { Field } from "../../lite/Field";
import { Link } from "../../lite/Link";
import { navigate } from "../../lite/location";
import { Sheet } from "../../lite/Sheet";
import { useDev } from "../development";
import { useT } from "../i18n";
import { jobPath } from "../paths";
import { Problem } from "../Problem";
import { useSerials, type Day, type Home } from "../queries";
import { scanFits, serialOf } from "../scan";
import { useCanReadCodes, useCodes, useStream } from "../stream";
import { Viewfinder } from "../Viewfinder";
import { serialTail, shortDay } from "../words";

type Match = { job_id: string; serial: string; day: string };

/**
 * Scan any meter of the cellar and its job opens. The camera reads where the
 * browser can; the number can always be typed. A meter's label counts as the
 * serial it holds, exactly as the service compares it.
 */
export function Scanner({ home, today, onClose }: { home: Home; today: Day | null; onClose: () => void }) {
  const t = useT();
  const serials = useSerials(true);
  const can = useCanReadCodes();
  const stream = useStream(can === true);
  const [typed, setTyped] = useState("");
  const [found, setFound] = useState<{ asked: string; matches: Match[] } | null>(null);
  const dev = useDev(home.development);

  /** Open the job whose meter has this serial; say so when none or several have it. */
  const look = (text: string) => {
    if (!serials.data || !scanFits(text)) return;
    const serial = serialOf(text);
    if (!serial) return;
    const matches = serials.data.items.filter((item) => item.serial === serial);
    const only = matches.length === 1 ? matches[0] : undefined;
    if (only) return navigate(jobPath(only.job_id), { replace: true });
    setFound({ asked: serial, matches });
  };
  useCodes(stream, found === null, look);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    look(typed);
  };
  const nameOf = (id: string) => today?.buildings.flatMap((building) => building.jobs).find((job) => job.id === id)?.customer_name;

  return (
    <Sheet title={t("einsatz.scanner.title")} open onClose={onClose}>
      {can === true && stream.state !== "none" ? (
        <>
          <Viewfinder stream={stream} label={t("einsatz.scanner.camera")} />
          <p className="soft">{t("einsatz.scanner.aim")}</p>
        </>
      ) : can === false ? (
        <p className="soft">{t("einsatz.scanner.cannot")}</p>
      ) : can === true ? (
        <p className="soft">{t("einsatz.scanner.noCamera")}</p>
      ) : null}
      <form onSubmit={submit} noValidate className="e-typed">
        <Field
          label={t("einsatz.scanner.typed")}
          value={typed}
          onChange={(value) => {
            setTyped(value);
            setFound(null);
          }}
          inputMode="text"
          autoCapitalize="characters"
          autoCorrect="off"
          spellCheck={false}
          enterKeyHint="go"
        />
        <Button type="submit" variant="primary" large disabled={typed.trim() === "" || !serials.data}>
          {t("einsatz.scanner.open")}
        </Button>
      </form>
      <Problem error={serials.error} />
      <div role="status">
        {found && found.matches.length === 0 ? <p className="field-error">{t("einsatz.scanner.none")}</p> : null}
        {found && found.matches.length > 1 ? (
          <>
            <p>{t("einsatz.scanner.several")}</p>
            <ul className="e-plain">
              {found.matches.map((match) => (
                <li key={match.job_id}>
                  <Link to={jobPath(match.job_id)} replace className="e-job">
                    <span className="e-serial">{serialTail(match.serial)}</span>
                    <span className="e-name">{nameOf(match.job_id) ?? shortDay(match.day)}</span>
                  </Link>
                </li>
              ))}
            </ul>
          </>
        ) : null}
      </div>
      {dev && today ? <dev.SampleScans jobs={today.buildings.flatMap((building) => building.jobs).filter((job) => job.state === "open" || job.state === "started")} onPick={look} /> : null}
      <Button variant="quiet" large onClick={onClose}>
        {t("einsatz.scanner.close")}
      </Button>
    </Sheet>
  );
}
