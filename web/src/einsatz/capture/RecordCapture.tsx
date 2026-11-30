import { useEffect, useRef, useState } from "react";
import { Button } from "../../lite/Button";
import { Field } from "../../lite/Field";
import { validOpaque } from "../domain";
import { setCapture, validText } from "../draft";
import { Frame } from "../Frame";
import { useT } from "../i18n";
import { useCaptureDraft, type CaptureProps } from "./Capture";

export function TextCapture(props: CaptureProps) {
  const t = useT();
  const { capture } = props.place;
  const draft = useCaptureDraft(props);
  const value = draft?.kind === "text" ? draft.value : "";
  const ready = validText(value);
  return (
    <form onSubmit={(event) => { event.preventDefault(); if (ready) props.onNext(); }}>
      <Frame
        where={props.where}
        back={props.back}
        heading={capture.label}
        actions={<Button type="submit" variant="primary" large disabled={!ready}>{t("einsatz.capture.next")}</Button>}
      >
        <Field
          label={capture.label}
          value={value}
          required
          maxLength={80}
          big
          autoCapitalize="none"
          spellCheck={false}
          error={value && !ready ? t("einsatz.capture.invalidText") : undefined}
          onChange={(text) => setCapture(props.visit, capture.id, text ? { kind: "text", value: text } : null)}
        />
      </Frame>
    </form>
  );
}

/** The exact selected bytes enter the draft only after the domain accepts the envelope. */
export function OpaqueCapture(props: CaptureProps) {
  const t = useT();
  const { capture } = props.place;
  const draft = useCaptureDraft(props);
  const [error, setError] = useState<"fileSize" | "fileInvalid" | "fileFailed" | null>(null);
  const [checking, setChecking] = useState(false);
  const selection = useRef(0);
  useEffect(() => () => { selection.current++; }, []);

  async function choose(file: File) {
    const current = ++selection.current;
    setError(null);
    if (!file.size || file.size > 4096) {
      setError("fileSize");
      return;
    }
    setChecking(true);
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const value = btoa(String.fromCharCode(...bytes));
      const valid = await validOpaque(value);
      if (current !== selection.current) return;
      if (valid) setCapture(props.visit, capture.id, { kind: "opaque", value });
      else setError("fileInvalid");
    } catch {
      if (current === selection.current) setError("fileFailed");
    } finally {
      if (current === selection.current) setChecking(false);
    }
  }

  return (
    <Frame
      where={props.where}
      back={props.back}
      heading={capture.label}
      actions={<Button variant="primary" large disabled={checking || draft?.kind !== "opaque"} onClick={props.onNext}>{t("einsatz.capture.next")}</Button>}
    >
      <label className="btn large e-file">
        {t("einsatz.capture.file")}
        <input
          className="sr-only"
          type="file"
          disabled={checking}
          aria-describedby="device-record-status"
          onChange={(event) => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) void choose(file);
          }}
        />
      </label>
      <p id="device-record-status" role="status">
        {checking ? t("app.loading") : error ? t(`einsatz.capture.${error}`) : draft?.kind === "opaque" ? t("einsatz.capture.fileSaved") : ""}
        {error && draft?.kind === "opaque" ? ` ${t("einsatz.capture.previousFile")}` : null}
      </p>
    </Frame>
  );
}
