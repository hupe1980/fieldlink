import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { Schemas } from "../../api/client";
import { jobPhotoQuery } from "../../api/queries";
import { useT, type T } from "../../i18n";
import { Button } from "../../ui/Button";
import { Photo } from "../../ui/Photo";
import { Sheet } from "../../ui/Sheet";
import { Status } from "../../ui/Status";
import { formatDecimal } from "../format";

type Capture = Schemas["CaptureView"];
type PhotoView = Schemas["PhotoView"];

/** Why a photo was kept, in words: the reason, and what was written with it. */
const keptText = (t: T, kept: NonNullable<PhotoView["kept"]>) => t("visit.kept", { reason: kept.note ? `${kept.reason.label}: ${kept.note}` : kept.reason.label });

/** A photo of a visit: the service's small picture in its place, the whole one in a dialog when asked for. The bytes are fetched with the token and never linked to. */
export function EvidencePhoto({ jobId, photo, label, measured = true }: { jobId: string; photo: PhotoView; label: string; measured?: boolean }) {
  const t = useT();
  const [large, setLarge] = useState(false);
  const queryClient = useQueryClient();
  const small = () => queryClient.fetchQuery(jobPhotoQuery(jobId, photo.digest, true));
  const whole = () => queryClient.fetchQuery(jobPhotoQuery(jobId, photo.digest, false));
  return (
    <div className="evidence-photo">
      <Button className="thumb" aria-label={t("visit.enlarge", { label })} onPress={() => setLarge(true)}>
        <Photo id={photo.digest} load={small} alt={label} failed={t("visit.photoFailed")} width={photo.width} height={photo.height} />
      </Button>
      {measured ? (
        <div className="stack gap-1">
          <span className="num">{t("visit.sharpness", { measure: photo.sharpness, threshold: photo.threshold })}</span>
          {photo.kept ? <Status kind="info">{keptText(t, photo.kept)}</Status> : null}
        </div>
      ) : null}
      <Sheet title={label} isOpen={large} onOpenChange={setLarge}>
        {large ? <Photo id={photo.digest} load={whole} alt={label} failed={t("visit.photoFailed")} width={photo.width} height={photo.height} className="large" /> : null}
        <Button onPress={() => setLarge(false)}>{t("app.close")}</Button>
      </Sheet>
    </div>
  );
}

function Value({ jobId, capture }: { jobId: string; capture: Capture }) {
  const t = useT();
  if (capture.kind === "text") return <>{capture.text}</>;
  if (capture.kind === "opaque") return <>{t("visit.deviceRecord")}</>;
  if (capture.scan) {
    const { scan } = capture;
    return (
      <div className="stack gap-1">
        <span>
          <span className="font-mono text-text">{scan.serial}</span>
          <span className="soft">{` · ${t(scan.entered === "scanned" ? "visit.scanned" : "visit.typed")}`}</span>
        </span>
        {scan.raw !== scan.serial ? (
          <details className="raw">
            <summary>{t("visit.raw")}</summary>
            <pre>{scan.raw}</pre>
          </details>
        ) : null}
      </div>
    );
  }
  if (capture.readings) {
    return (
      <ul className="plain">
        {capture.readings.map((reading) => (
          <li key={reading.register} className="num">
            {t("visit.reading", { register: reading.register, value: formatDecimal(reading.value), unit: reading.unit })}
          </li>
        ))}
      </ul>
    );
  }
  if (capture.photo) return <EvidencePhoto jobId={jobId} photo={capture.photo} label={capture.label} />;
  return <>{capture.choice?.label ?? null}</>;
}

/** What a submitted visit recorded, capture by capture. Every value is text. */
export function Evidence({ jobId, visit }: { jobId: string; visit: Schemas["VisitView"] }) {
  const t = useT();
  return (
    <div className="table-wrap">
      <table className="table stack" aria-label={t("visit.evidenceOf", { n: visit.attempt })}>
        <thead>
          <tr>
            <th scope="col">{t("visit.columns.step")}</th>
            <th scope="col">{t("visit.columns.what")}</th>
            <th scope="col">{t("visit.columns.value")}</th>
          </tr>
        </thead>
        <tbody>
          {visit.captures.map((capture) => (
            <tr key={capture.capture}>
              <td className="soft">{capture.step_label}</td>
              <th scope="row">{capture.label}</th>
              <td>
                <Value jobId={jobId} capture={capture} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
