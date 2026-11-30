// Development mode only: sample photos and sample scans in place of a camera.
// This module is fetched when the service says it runs in development mode.
import { useCallback, useState } from "react";
import { call, open, type Schemas } from "../api/lite";
import { Button } from "../lite/Button";
import { useResource } from "../lite/resource";
import { Sheet } from "../lite/Sheet";
import { useT } from "./i18n";
import { Problem } from "./Problem";
import { serialTail } from "./words";

const taken = new Map<string, number>();

/** The same picture moved a few pixels and encoded anew: what a second shot of the same motif is to the service. */
async function shotAgain(picture: Blob, shift: number): Promise<Blob> {
  const bitmap = await createImageBitmap(picture);
  try {
    const canvas = document.createElement("canvas");
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    const context = canvas.getContext("2d");
    if (!context) return picture;
    // The unmoved picture first, so the edge the move uncovers is not blank.
    context.drawImage(bitmap, 0, 0);
    context.drawImage(bitmap, shift, shift);
    return await new Promise((resolve) => canvas.toBlob((blob) => resolve(blob ?? picture), "image/jpeg", 0.92));
  } finally {
    bitmap.close();
  }
}

/**
 * A sample photo. The first use is the file as the service keeps it, so the service measures the very
 * file the sample set fixes. Used again, it is a new shot: the service counts a retake only for another
 * picture, and a camera never gives the same file twice. The mock varies its samples itself.
 */
async function samplePhoto(name: string): Promise<Blob> {
  const picture = (await call(open.GET("/api/v1/dev/sample-photos/{name}", { params: { path: { name } }, parseAs: "blob" }))) as unknown as Blob;
  const before = taken.get(name) ?? 0;
  taken.set(name, before + 1);
  if (before === 0 || import.meta.env.MODE === "mock" || typeof createImageBitmap !== "function") return picture;
  return shotAgain(picture, 1 + ((before * 7 + Date.now()) % 31));
}

/** „Beispielfoto verwenden": the sample set by its labels. */
export function SamplePhotos({ onPick }: { onPick: (picture: Blob) => void }) {
  const t = useT();
  const [open_, setOpen] = useState(false);
  const [failed, setFailed] = useState<unknown>(null);
  const samples = useResource(
    open_ ? "dev:sample-photos" : null,
    useCallback(() => call(open.GET("/api/v1/dev/sample-photos")), []),
  );
  const pick = (name: string) =>
    samplePhoto(name).then((picture) => {
      setOpen(false);
      onPick(picture);
    }, setFailed);
  return (
    <>
      <Button variant="quiet" onClick={() => setOpen(true)}>
        {t("einsatz.capture.photo.sample")}
      </Button>
      <Sheet title={t("einsatz.capture.photo.sampleTitle")} open={open_} onClose={() => setOpen(false)}>
        <Problem error={failed ?? samples.error} />
        <ul className="e-plain e-samples">
          {samples.data?.items.map((sample) => (
            <li key={sample.name}>
              <Button large onClick={() => void pick(sample.name)}>
                {sample.label}
              </Button>
            </li>
          ))}
        </ul>
        <Button variant="quiet" large onClick={() => setOpen(false)}>
          {t("einsatz.back")}
        </Button>
      </Sheet>
    </>
  );
}

const sampleScan = (job: string) => call(open.GET("/api/v1/dev/sample-scan", { params: { query: { job } } }));

/** „Beispiel-Scan" for one job: its serial as typed, or as a meter's label holds it. */
export function SampleScan({ job, onPick }: { job: string; onPick: (text: string, entered: "scanned" | "typed") => void }) {
  const t = useT();
  const pick = (as: "typed" | "label") => void sampleScan(job).then((scan) => onPick(as === "typed" ? scan.typed : scan.label, as === "typed" ? "typed" : "scanned"), () => undefined);
  return (
    <div className="e-second" role="group" aria-label={t("einsatz.capture.scan.sample")}>
      <span className="faint">{t("einsatz.capture.scan.sample")}</span>
      <Button variant="quiet" onClick={() => pick("typed")}>
        {t("einsatz.capture.scan.sampleTyped")}
      </Button>
      <Button variant="quiet" onClick={() => pick("label")}>
        {t("einsatz.capture.scan.sampleLabel")}
      </Button>
    </div>
  );
}

/** „Beispiel-Scan" on the day: any open job's meter, typed or as a label. */
export function SampleScans({ jobs, onPick }: { jobs: readonly Schemas["EinsatzJob"][]; onPick: (text: string) => void }) {
  const t = useT();
  const withSerial = jobs.filter((job) => job.serial);
  const [chosen, setChosen] = useState("");
  const job = withSerial.find((candidate) => candidate.id === chosen) ?? withSerial[0];
  if (!job) return null;
  return (
    <div className="e-sample-scans">
      <label className="field">
        <span>{t("einsatz.capture.scan.sampleFor")}</span>
        <select className="input" value={job.id} onChange={(event) => setChosen(event.target.value)}>
          {withSerial.map((candidate) => (
            <option key={candidate.id} value={candidate.id}>{`${serialTail(candidate.serial ?? "")} · ${candidate.customer_name ?? candidate.reference}`}</option>
          ))}
        </select>
      </label>
      <SampleScan job={job.id} onPick={(text) => onPick(text)} />
    </div>
  );
}
