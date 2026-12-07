import { useEffect } from "react";
import { useLocation } from "../lite/location";
import { DevSlot } from "../lite/DevSlot";
import { match } from "../lite/route";
import { announce, Announcer } from "../ui/announce";
import { Capture } from "./capture/Capture";
import { Day } from "./day/Day";
import { Done } from "./done/Done";
import { Frame } from "./Frame";
import { useT } from "./i18n";
import { Job } from "./job/Job";
import { useAllWaiting } from "./kept";
import { startSender } from "./outbox";
import { Outcome } from "./outcome/Outcome";
import { OutcomePhoto } from "./outcome/OutcomePhoto";
import { ROUTES } from "./paths";
import { useInvalid } from "./session";

/** The screen an address shows. A screen is made anew for every address, so each starts with the focus on its heading. */
function Screen({ path }: { path: string }) {
  const t = useT();
  if (match(ROUTES.day, path)) return <Day />;
  const job = match(ROUTES.job, path);
  if (job?.id) return <Job id={job.id} />;
  const outcome = match(ROUTES.outcome, path);
  if (outcome?.id) return <Outcome id={outcome.id} />;
  const photo = match(ROUTES.outcomePhoto, path);
  if (photo?.id) return <OutcomePhoto id={photo.id} />;
  const done = match(ROUTES.done, path);
  if (done?.id) return <Done id={done.id} />;
  const capture = match(ROUTES.capture, path);
  if (capture?.id && capture.step && capture.capture) return <Capture id={capture.id} step={capture.step} capture={capture.capture} />;
  return (
    <Frame back={ROUTES.day} where={t("field.name")} heading={t("error.notFoundTitle")}>
      <p className="e-lead">{t("error.notFound")}</p>
    </Frame>
  );
}

/** Einsatz: no shell, one screen at a time, the address as the state. */
export function App() {
  const t = useT();
  const invalid = useInvalid();
  const { path } = useLocation();
  const waiting = useAllWaiting();
  useEffect(() => startSender((count) => announce(t("field.waiting.announced", { count }))), [t]);
  return (
    <>
      <DevSlot role="monteur" />
      {invalid ? (
        <main id="content" className="field-app e-invalid" tabIndex={-1}>
          <h1 tabIndex={-1}>{t("field.invalid")}</h1>
          {waiting.length > 0 ? <p className="e-lead">{t("field.invalidWaiting", { count: waiting.length })}</p> : null}
        </main>
      ) : (
        <>
          <a className="skip" href="#content">
            {t("app.skip")}
          </a>
          <Screen key={path} path={path} />
        </>
      )}
      <Announcer />
    </>
  );
}
