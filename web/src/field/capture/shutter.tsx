// From a picture to the service's answer, or to the phone's own when there is no
// connection: what the photo screens share.
import { useCallback, useEffect, useRef, useState, type ChangeEvent } from "react";
import { fromFile, pixelsOf } from "../camera";
import { measure } from "../domain";
import { useT } from "../i18n";
import { keepPhoto, StoreRefused } from "../kept";
import { isOffline, useAction } from "../net";
import { uploadPhoto, type Home, type JobDetail, type Photo } from "../queries";

/** How long a photo may take to reach the service before the phone keeps it itself. */
const UPLOAD_WAIT = 20_000;

/**
 * Judge a picture as the service would: the same measure, the job's threshold,
 * and keeping allowed from the same picture on.
 */
async function judged(job: JobDetail, home: Home, capture: string, picture: Blob, canvas: HTMLCanvasElement): Promise<Omit<Photo, "digest" | "created_at">> {
  const pixels = await pixelsOf(picture, canvas);
  const measured = await measure(pixels.data, pixels.width, pixels.height).catch(() => null);
  const sharpness = measured?.sharpness ?? 0;
  const sharp = sharpness >= job.sharp_threshold;
  const pictures = new Set(job.photos.filter((photo) => photo.capture === capture).map((photo) => photo.digest)).size + 1;
  return {
    capture,
    bytes: picture.size,
    width: pixels.width,
    height: pixels.height,
    sharpness,
    brightness: measured?.brightness ?? 0,
    threshold: job.sharp_threshold,
    sharp,
    upload: pictures,
    may_keep: !sharp && pictures > home.limits.retakes_before_keep,
  };
}

/**
 * Send a picture at once and hand the service's answer on. Without a connection,
 * or when the service takes too long, the phone measures it and keeps it until
 * the sender has it with the service.
 */
export function useShutter(job: JobDetail, home: Home, visit: string, capture: string, onDone: (photo: Photo) => void) {
  const upload = useAction();
  const [shown, setShown] = useState<string | null>(null);
  const [unreadable, setUnreadable] = useState(false);
  const [noRoom, setNoRoom] = useState(false);
  const canvas = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => () => void (shown && URL.revokeObjectURL(shown)), [shown]);

  const { run } = upload;
  const send = useCallback(
    (picture: Blob) => {
      setUnreadable(false);
      setNoRoom(false);
      setShown(URL.createObjectURL(picture));
      const keep = async () => {
        canvas.current ??= document.createElement("canvas");
        return keepPhoto(job.id, visit, picture, await judged(job, home, capture, picture, canvas.current));
      };
      return run(async () => {
        let photo: Photo;
        try {
          photo = navigator.onLine === false ? await keep() : await uploadPhoto(job.id, visit, capture, picture, AbortSignal.timeout(UPLOAD_WAIT));
        } catch (error) {
          if (error instanceof StoreRefused) return setNoRoom(true);
          if (!isOffline(error)) throw error;
          try {
            photo = await keep();
          } catch (refused) {
            if (refused instanceof StoreRefused) return setNoRoom(true);
            throw refused;
          }
        }
        onDone(photo);
      });
    },
    [run, job, home, visit, capture, onDone],
  );

  /** A file of the phone: decoded, drawn and encoded anew before it is sent. */
  const sendFile = useCallback(
    async (file: Blob) => {
      canvas.current ??= document.createElement("canvas");
      try {
        await send(await fromFile(file, canvas.current));
      } catch {
        setUnreadable(true);
      }
    },
    [send],
  );

  const forget = useCallback(() => setShown(null), []);
  return { pending: upload.pending, error: upload.error, shown, unreadable, noRoom, send, sendFile, forget };
}

/** The way without a camera stream: the phone's own camera app, through a file field. */
export function CameraApp({ onFile, primary = true }: { onFile: (file: File) => void; primary?: boolean }) {
  const t = useT();
  const pick = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    // The same file may be chosen again after a refusal.
    event.target.value = "";
    if (file) onFile(file);
  };
  return (
    <label className={`btn large e-file${primary ? " primary" : ""}`}>
      <input type="file" accept="image/jpeg" capture="environment" className="sr-only" onChange={pick} />
      {t("field.capture.photo.fromApp")}
    </label>
  );
}
