import { useCallback } from "react";
import { Band } from "../../lite/Band";
import { Button } from "../../lite/Button";
import { navigate } from "../../lite/location";
import { Redirect } from "../capture/Capture";
import { CameraApp, useShutter } from "../capture/shutter";
import { useDev } from "../development";
import { setOutcome } from "../draft";
import { Frame, Waiting } from "../Frame";
import { useT } from "../i18n";
import { jobPath, outcomePath } from "../paths";
import { Problem } from "../Problem";
import type { Home, JobDetail, Photo } from "../queries";
import { useStream } from "../stream";
import { Viewfinder } from "../Viewfinder";
import { useVisit } from "./Outcome";

/** The photo of a visit that could not be done: the door, the card left behind, the finding. It needs no sharpness verdict. */
export function OutcomePhoto({ id }: { id: string }) {
  const t = useT();
  const { home, job, error } = useVisit(id);
  if (!job || !home) {
    return error ? (
      <Frame back={outcomePath(id)} where={t("field.name")} heading={t("field.outcome.photo")}>
        <Problem error={error} />
      </Frame>
    ) : (
      <Waiting back={outcomePath(id)} />
    );
  }
  if (!job.visit) return <Redirect to={jobPath(id)} />;
  return <Taking job={job} home={home} visit={job.visit.id} />;
}

function Taking({ job, home, visit }: { job: JobDetail; home: Home; visit: string }) {
  const t = useT();
  const back = outcomePath(job.id);
  const onDone = useCallback(
    (photo: Photo) => {
      setOutcome(visit, { photo: photo.digest });
      navigate(back, { replace: true });
    },
    [visit, back],
  );
  const shutter = useShutter(job, home, visit, "outcome", onDone);
  const stream = useStream(!shutter.pending);
  const dev = useDev(home.development);
  const samples = dev ? <dev.SamplePhotos onPick={(picture) => void shutter.send(picture)} /> : null;

  return (
    <Frame
      back={back}
      where={t("field.outcome.title")}
      heading={t("field.outcome.photo")}
      actions={
        shutter.pending ? (
          <Button variant="primary" large pending>
            {t("field.capture.photo.checking")}
          </Button>
        ) : (
          <>
            {stream.hasLamp || samples ? (
              <div className="e-second">
                {stream.hasLamp ? (
                  <Button variant="quiet" aria-pressed={stream.lamp} onClick={stream.toggleLamp}>
                    {t("field.capture.photo.lamp")}
                  </Button>
                ) : null}
                {samples}
              </div>
            ) : null}
            {stream.state === "none" ? (
              <CameraApp onFile={(file) => void shutter.sendFile(file)} />
            ) : (
              <Button variant="primary" large disabled={stream.state !== "live"} onClick={() => void stream.take().then(shutter.send, () => undefined)}>
                {t("field.capture.photo.take")}
              </Button>
            )}
          </>
        )
      }
    >
      <Problem error={shutter.error} />
      {shutter.unreadable ? (
        <Band kind="critical" urgent>
          {t("field.capture.photo.unreadable")}
        </Band>
      ) : null}
      {shutter.noRoom ? (
        <Band kind="critical" urgent>
          {t("field.capture.photo.noRoom")}
        </Band>
      ) : null}
      {shutter.pending && shutter.shown ? (
        <img className="e-shot" src={shutter.shown} alt={t("field.capture.photo.taken")} />
      ) : stream.state === "none" ? (
        <p className="e-lead">{t("field.capture.photo.noCamera")}</p>
      ) : (
        <Viewfinder stream={stream} label={t("field.capture.photo.live")} />
      )}
    </Frame>
  );
}
