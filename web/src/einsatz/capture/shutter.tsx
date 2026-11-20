// From a picture to the service's answer: what the photo screens share.
import { useCallback, useEffect, useRef, useState, type ChangeEvent } from "react";
import { fromFile } from "../camera";
import { useT } from "../i18n";
import { useAction } from "../net";
import { uploadPhoto, type Photo } from "../queries";

/**
 * Send a picture at once and hand the service's answer on. The picture stays in
 * this page while it is under way, so a lost connection can send it again.
 */
export function useShutter(job: string, visit: string, capture: string, onDone: (photo: Photo) => void) {
  const upload = useAction();
  const [shown, setShown] = useState<string | null>(null);
  const [unreadable, setUnreadable] = useState(false);
  const canvas = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => () => void (shown && URL.revokeObjectURL(shown)), [shown]);

  const { run } = upload;
  const send = useCallback(
    (picture: Blob) => {
      setUnreadable(false);
      setShown(URL.createObjectURL(picture));
      return run(async () => onDone(await uploadPhoto(job, visit, capture, picture)));
    },
    [run, job, visit, capture, onDone],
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
  return { pending: upload.pending, error: upload.error, shown, unreadable, send, sendFile, forget };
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
      {t("einsatz.capture.photo.fromApp")}
    </label>
  );
}
