import { useEffect } from "react";
import { ApiProblem } from "../../api/problem";
import { Link } from "../../lite/Link";
import { navigate } from "../../lite/location";
import { useDraft } from "../draft";
import { places, type Place } from "../evidence";
import { Frame, Waiting } from "../Frame";
import { useT } from "../i18n";
import { capturePath, dayPath, jobPath, outcomePath } from "../paths";
import { Problem } from "../Problem";
import { useHome, useJob, type Home, type JobDetail } from "../queries";
import { TextCapture, OpaqueCapture } from "./RecordCapture";
import { ChoiceCapture } from "./ChoiceCapture";
import { PhotoCapture } from "./PhotoCapture";
import { ReadingCapture } from "./ReadingCapture";
import { ScanCapture } from "./ScanCapture";

/** What every capture screen is given: where it stands, and where „Weiter" leads. */
export type CaptureProps = {
  job: JobDetail;
  home: Home;
  visit: string;
  place: Place;
  /** The top line. */
  where: string;
  back: string;
  /** Go on: to the next capture, after the last one to the job. */
  onNext: () => void;
};

/** One capture, one screen: under its step's name, counted over the job. */
export function Capture({ id, step, capture }: { id: string; step: string; capture: string }) {
  const t = useT();
  const home = useHome();
  const job = useJob(id);
  const back = jobPath(id);
  if (job.error instanceof ApiProblem && job.error.status === 404) {
    return (
      <Frame back={dayPath()} where={t("einsatz.name")} heading={t("einsatz.notFound")}>
        <Link to={dayPath()} className="btn large mt-5">
          {t("einsatz.toDay")}
        </Link>
      </Frame>
    );
  }
  if (!job.data || !home.data) {
    return job.error || home.error ? (
      <Frame back={back} where={t("einsatz.name")} heading={t("einsatz.name")}>
        <Problem error={job.error ?? home.error} />
      </Frame>
    ) : (
      <Waiting back={back} />
    );
  }
  return <CaptureOf job={job.data} home={home.data} step={step} capture={capture} />;
}

function CaptureOf({ job, home, step, capture }: { job: JobDetail; home: Home; step: string; capture: string }) {
  const t = useT();
  const all = places(job);
  const at = all.findIndex((place) => place.step.id === step && place.capture.id === capture);
  const place = all[at];
  const visit = job.visit?.id;
  // A capture is recorded during a visit; without one, or at an address that is no capture, the job's overview is the place.
  if (!place || !visit) return <Redirect to={jobPath(job.id)} />;
  const next = all[at + 1];
  const props: CaptureProps = {
    job,
    home,
    visit,
    place,
    where: t("einsatz.capture.position", { step: place.step.label, n: place.n, total: place.total }),
    back: jobPath(job.id),
    onNext: () => navigate(next ? capturePath(job.id, next.step.id, next.capture.id) : jobPath(job.id)),
  };
  switch (place.capture.kind) {
    case "text":
      return <TextCapture {...props} />;
    case "opaque":
      return <OpaqueCapture {...props} />;
    case "scan":
      return <ScanCapture {...props} />;
    case "reading":
      return <ReadingCapture {...props} />;
    case "photo":
      return <PhotoCapture {...props} />;
    case "choice":
      return <ChoiceCapture {...props} />;
    default:
      return (
        <Frame
          back={props.back}
          where={props.where}
          heading={place.capture.label}
          actions={
            <Link to={outcomePath(job.id)} className="btn primary large">
              {t("einsatz.job.cannot")}
            </Link>
          }
        >
          <p className="e-lead">{t("einsatz.capture.signature")}</p>
        </Frame>
      );
  }
}

/** Leave an address that shows nothing for the one that does. */
export function Redirect({ to }: { to: string }) {
  useEffect(() => navigate(to, { replace: true }), [to]);
  return null;
}

/** The draft of the visit a capture screen writes to. */
export const useCaptureDraft = (props: CaptureProps) => useDraft(props.visit).captures[props.place.capture.id];
