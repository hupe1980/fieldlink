import { useState, type FormEvent } from "react";
import { Band } from "../../lite/Band";
import { Button } from "../../lite/Button";
import { Field } from "../../lite/Field";
import { announce } from "../../ui/announce";
import { useDev } from "../development";
import { setCapture } from "../draft";
import { Frame } from "../Frame";
import { useT } from "../i18n";
import { scanFits, serialOf } from "../scan";
import { useCanReadCodes, useCodes, useStream } from "../stream";
import { Viewfinder } from "../Viewfinder";
import { useCaptureDraft, type CaptureProps } from "./Capture";

/**
 * A meter's number: read by the camera where the browser reads codes, typed
 * always. What was read is kept as it was read; it is compared, where the job
 * type says so, by the serial a label holds.
 */
export function ScanCapture(props: CaptureProps) {
  const t = useT();
  const { job, place, visit, home } = props;
  const draft = useCaptureDraft(props);
  const value = draft?.kind === "scan" ? draft.value : "";
  const scanned = draft?.kind === "scan" && draft.entered === "scanned" && value !== "";
  // What he types is compared when he asks to go on, not letter by letter.
  const [asked, setAsked] = useState(false);
  const can = useCanReadCodes();
  const stream = useStream(can === true && !scanned);
  const dev = useDev(home.development);

  const expected = place.capture.expect === "device.serial" ? job.serial : null;
  const serial = serialOf(value);
  const compared = expected !== null && expected !== undefined && serial !== "";
  const matches = compared && serial === expected;
  const mismatch = compared && serial !== expected && (scanned || asked);

  const take = (text: string, entered: "scanned" | "typed") => {
    if (!scanFits(text)) return announce(t("einsatz.capture.scan.tooLong"));
    setCapture(visit, place.capture.id, { kind: "scan", value: text, entered });
    if (entered === "scanned") announce(t("einsatz.capture.scan.read", { serial: serialOf(text) }));
  };
  useCodes(stream, !scanned, (text) => take(text, "scanned"));
  const again = () => {
    setCapture(visit, place.capture.id, null);
    setAsked(false);
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setAsked(true);
    if (serial !== "" && !(compared && serial !== expected)) props.onNext();
  };

  return (
    <form onSubmit={submit} noValidate>
      <Frame
        back={props.back}
        where={props.where}
        heading={place.capture.label}
        actions={
          <>
            {dev ? <dev.SampleScan job={job.id} onPick={(text, entered) => take(text, entered)} /> : null}
            {scanned && mismatch ? (
              <Button variant="primary" large onClick={again}>
                {t("einsatz.capture.scan.again")}
              </Button>
            ) : (
              <>
                {scanned ? (
                  <div className="e-second">
                    <Button variant="quiet" onClick={again}>
                      {t("einsatz.capture.scan.again")}
                    </Button>
                  </div>
                ) : null}
                <Button type="submit" variant="primary" large disabled={serial === ""}>
                  {t("einsatz.capture.next")}
                </Button>
              </>
            )}
          </>
        }
      >
        {scanned ? (
          <p className="e-read num">{t("einsatz.capture.scan.read", { serial })}</p>
        ) : (
          <>
            {can === true && stream.state !== "none" ? (
              <>
                <Viewfinder stream={stream} label={t("einsatz.capture.photo.live")} />
                <p className="soft">{t("einsatz.capture.scan.aim")}</p>
              </>
            ) : can === false ? (
              <p className="soft">{t("einsatz.capture.scan.cannot")}</p>
            ) : can === true ? (
              <p className="soft">{t("einsatz.capture.scan.noCamera")}</p>
            ) : null}
            <Field
              big
              label={t("einsatz.capture.scan.field")}
              value={value}
              inputMode="text"
              autoCapitalize="characters"
              autoCorrect="off"
              spellCheck={false}
              enterKeyHint="done"
              onChange={(next) => {
                setAsked(false);
                setCapture(visit, place.capture.id, next === "" ? null : { kind: "scan", value: next, entered: "typed" });
              }}
            />
          </>
        )}
        <div role="status">
          {matches ? <Band kind="yes">{t("einsatz.capture.scan.match")}</Band> : null}
          {mismatch ? (
            <Band kind="no">
              <p>{t("einsatz.capture.scan.mismatch", { expected: expected ?? "", actual: serial })}</p>
              <p className="soft">{t("einsatz.capture.scan.wrongMeter")}</p>
            </Band>
          ) : null}
        </div>
      </Frame>
    </form>
  );
}
