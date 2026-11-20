import { useState, type FormEvent } from "react";
import { Button } from "../../lite/Button";
import { Field } from "../../lite/Field";
import { readingFault, setCapture } from "../draft";
import { Frame } from "../Frame";
import { useT } from "../i18n";
import { useCaptureDraft, type CaptureProps } from "./Capture";

/** A reading per register, asked by the client's code and its unit. Which register is the high tariff differs between networks, so no such word appears. */
export function ReadingCapture(props: CaptureProps) {
  const t = useT();
  const { job, place, visit } = props;
  const draft = useCaptureDraft(props);
  const values = draft?.kind === "reading" ? draft.values : {};
  // A field's fault shows once he has left the field or asked to go on, not at the first digit.
  const [touched, setTouched] = useState<Record<string, boolean>>({});
  const [tried, setTried] = useState(false);
  const filled = job.registers.every((register) => (values[register.code] ?? "").trim() !== "");
  const faulty = job.registers.some((register) => readingFault(values[register.code] ?? "") !== null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (filled && !faulty) props.onNext();
  };

  return (
    <form onSubmit={submit} noValidate>
      <Frame
        back={props.back}
        where={props.where}
        heading={place.capture.label}
        actions={
          <Button type="submit" variant="primary" large disabled={!filled}>
            {t("einsatz.capture.next")}
          </Button>
        }
      >
        <div className="e-fields">
          {job.registers.map((register, index) => {
            const typed = values[register.code] ?? "";
            const fault = tried || touched[register.code] ? readingFault(typed) : null;
            return (
              <Field
                key={register.code}
                big
                label={t("einsatz.capture.reading.field", { code: register.code, unit: register.unit })}
                hint={index === 0 ? t("einsatz.capture.reading.hint") : undefined}
                error={fault ? t(`einsatz.capture.reading.${fault}`) : undefined}
                value={typed}
                inputMode="decimal"
                enterKeyHint={index === job.registers.length - 1 ? "done" : "next"}
                onChange={(next) => setCapture(visit, place.capture.id, { kind: "reading", values: { ...values, [register.code]: next } })}
                onBlur={() => setTouched((before) => ({ ...before, [register.code]: true }))}
              />
            );
          })}
        </div>
      </Frame>
    </form>
  );
}
