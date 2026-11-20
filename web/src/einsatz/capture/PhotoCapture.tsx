import { useCallback, useState, type FormEvent } from "react";
import { Band } from "../../lite/Band";
import { Button } from "../../lite/Button";
import { Field } from "../../lite/Field";
import { navigate, useLocation, withQuery } from "../../lite/location";
import { Radios } from "../../lite/Radio";
import { Sheet } from "../../lite/Sheet";
import { announce } from "../../ui/announce";
import { Photo as Picture } from "../../ui/Photo";
import { Status } from "../../ui/Status";
import { useDev } from "../development";
import { setCapture } from "../draft";
import { keptText } from "../evidence";
import { Frame } from "../Frame";
import { useT } from "../i18n";
import { Problem } from "../Problem";
import { photoBytes, type Photo } from "../queries";
import { SharpnessBar } from "../SharpnessBar";
import { useLiveMeasure, useStream } from "../stream";
import { Viewfinder } from "../Viewfinder";
import { useCaptureDraft, type CaptureProps } from "./Capture";
import { CameraApp, useShutter } from "./shutter";

/**
 * A photo: the sharpness of the picture is shown before the shutter, the photo
 * is sent at once, and what the service found comes back in words. A photo
 * that will not get sharper may be kept with a reason after two retakes.
 */
export function PhotoCapture(props: CaptureProps) {
  const t = useT();
  const { job, home, visit, place } = props;
  const { query } = useLocation();
  const draft = useCaptureDraft(props);
  const held = draft?.kind === "photo" ? draft : null;
  const photo = held ? (job.photos.findLast((candidate) => candidate.digest === held.digest && candidate.capture === place.capture.id) ?? null) : null;
  const [retaking, setRetaking] = useState(false);
  const checked = place.capture.checks?.includes("sharp") ?? false;

  const onDone = useCallback(
    (taken: Photo) => {
      setCapture(visit, place.capture.id, { kind: "photo", digest: taken.digest, kept: null });
      setRetaking(false);
      announce(
        taken.sharp || !checked
          ? t("einsatz.capture.photo.isSharp", { measure: taken.sharpness })
          : t("einsatz.capture.photo.isBlurred", { measure: taken.sharpness, threshold: taken.threshold }),
      );
    },
    [visit, place.capture.id, checked, t],
  );
  const shutter = useShutter(job.id, visit, place.capture.id, onDone);
  const live = (!photo || retaking) && !shutter.pending;
  const stream = useStream(live);
  const measure = useLiveMeasure(stream, live && checked);
  const dev = useDev(home.development);

  const kept = photo && held?.kept && photo.may_keep ? held.kept : null;
  const good = photo !== null && (photo.sharp || !checked || kept !== null);
  const keeping = query.get("behalten") === "1" && photo !== null && photo.may_keep;
  const closeKeep = () => navigate(withQuery("behalten", null), { replace: true });
  const again = () => {
    shutter.forget();
    setRetaking(true);
  };
  const take = () => void stream.take().then(shutter.send, () => undefined);

  const samples = dev ? <dev.SamplePhotos onPick={(picture) => void shutter.send(picture)} /> : null;
  const actions = shutter.pending ? (
    <Button variant="primary" large pending>
      {t("einsatz.capture.photo.checking")}
    </Button>
  ) : live ? (
    <>
      {stream.hasLamp || samples ? (
        <div className="e-second">
          {stream.hasLamp ? (
            <Button variant="quiet" aria-pressed={stream.lamp} onClick={stream.toggleLamp}>
              {t("einsatz.capture.photo.lamp")}
            </Button>
          ) : null}
          {samples}
        </div>
      ) : null}
      {stream.state === "none" ? (
        <CameraApp onFile={(file) => void shutter.sendFile(file)} />
      ) : (
        <Button variant="primary" large disabled={stream.state !== "live"} onClick={take}>
          {t("einsatz.capture.photo.take")}
        </Button>
      )}
    </>
  ) : good ? (
    <>
      <div className="e-second">
        <Button variant="quiet" onClick={again}>
          {t("einsatz.capture.photo.again")}
        </Button>
      </div>
      <Button variant="primary" large onClick={props.onNext}>
        {t("einsatz.capture.next")}
      </Button>
    </>
  ) : (
    <>
      {photo?.may_keep ? (
        <div className="e-second">
          <Button variant="quiet" onClick={() => navigate(withQuery("behalten", "1"))}>
            {t("einsatz.capture.photo.keep")}
          </Button>
        </div>
      ) : null}
      <Button variant="primary" large onClick={again}>
        {t("einsatz.capture.photo.again")}
      </Button>
    </>
  );

  return (
    <Frame back={props.back} where={props.where} heading={place.capture.label} actions={actions}>
      <Problem error={shutter.error} />
      {shutter.unreadable ? (
        <Band kind="no" urgent>
          {t("einsatz.capture.photo.unreadable")}
        </Band>
      ) : null}
      {shutter.pending && shutter.shown ? (
        <>
          <img className="e-shot" src={shutter.shown} alt={t("einsatz.capture.photo.taken")} />
          <p className="e-verdict" role="status">
            {t("einsatz.capture.photo.checking")}
          </p>
        </>
      ) : live ? (
        stream.state === "none" ? (
          <p className="e-lead">{t("einsatz.capture.photo.noCamera")}</p>
        ) : (
          <>
            <Viewfinder stream={stream} label={t("einsatz.capture.photo.live")} />
            {checked ? <SharpnessBar measure={measure} threshold={job.sharp_threshold} darkBelow={home.limits.dark_below} /> : null}
          </>
        )
      ) : photo ? (
        <>
          {shutter.shown ? (
            <img className="e-shot" src={shutter.shown} alt={t("einsatz.capture.photo.taken")} />
          ) : (
            <Picture
              id={photo.digest}
              load={() => photoBytes(visit, photo.digest)}
              alt={t("einsatz.capture.photo.taken")}
              failed={t("einsatz.capture.photo.loadFailed")}
              width={photo.width}
              height={photo.height}
              className="e-shot"
            />
          )}
          <p className="e-verdict">
            {photo.sharp || !checked ? (
              <Status kind="yes">{t("einsatz.capture.photo.isSharp", { measure: photo.sharpness })}</Status>
            ) : (
              <Status kind="mark">{t("einsatz.capture.photo.isBlurred", { measure: photo.sharpness, threshold: photo.threshold })}</Status>
            )}
          </p>
          {kept ? <p className="soft">{`${t("einsatz.capture.photo.kept", { reason: keptText(home.keep_reasons, kept) })} ${t("einsatz.capture.photo.keepSeen")}`}</p> : null}
        </>
      ) : null}
      {keeping ? (
        <KeepSheet
          reasons={home.keep_reasons}
          onClose={closeKeep}
          onKeep={(reason, note) => {
            setCapture(visit, place.capture.id, { kind: "photo", digest: photo.digest, kept: { reason, note } });
            closeKeep();
            announce(t("einsatz.capture.photo.keepSeen"));
          }}
        />
      ) : null}
    </Frame>
  );
}

type Reasons = CaptureProps["home"]["keep_reasons"];

/** Why the photo will not get sharper: a reason from the list, a sentence where the reason asks for one. */
function KeepSheet({ reasons, onClose, onKeep }: { reasons: Reasons; onClose: () => void; onKeep: (reason: string, note: string | null) => void }) {
  const t = useT();
  const [reason, setReason] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [tried, setTried] = useState(false);
  const needsNote = reasons.find((candidate) => candidate.code === reason)?.needs_note ?? false;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (!reason || (needsNote && !note.trim())) return;
    onKeep(reason, needsNote ? note.trim() : null);
  };
  return (
    <Sheet title={t("einsatz.capture.photo.keepTitle")} open onClose={onClose}>
      <form onSubmit={submit} noValidate className="grid gap-4">
        <Radios
          legend={t("einsatz.capture.photo.keepTitle")}
          legendHidden
          options={reasons.map((candidate) => ({ value: candidate.code as string, label: candidate.label }))}
          value={reason}
          onChange={setReason}
          error={tried && !reason ? t("einsatz.capture.photo.keepReasonMissing") : undefined}
        />
        {needsNote ? (
          <Field label={t("einsatz.capture.photo.keepNote")} value={note} onChange={setNote} maxLength={200} required error={tried && !note.trim() ? t("einsatz.capture.photo.keepNoteMissing") : undefined} />
        ) : null}
        <div className="sheet-actions">
          <Button type="submit" variant="primary" large>
            {t("einsatz.capture.photo.keepConfirm")}
          </Button>
          <Button variant="quiet" large onClick={onClose}>
            {t("einsatz.back")}
          </Button>
        </div>
        <p className="soft">{t("einsatz.capture.photo.keepSeen")}</p>
      </form>
    </Sheet>
  );
}
