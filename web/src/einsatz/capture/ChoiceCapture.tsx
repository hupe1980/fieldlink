import { Button } from "../../lite/Button";
import { Radios } from "../../lite/Radio";
import { setCapture } from "../draft";
import { Frame } from "../Frame";
import { useT } from "../i18n";
import { useCaptureDraft, type CaptureProps } from "./Capture";

/** One of the job type's options. */
export function ChoiceCapture(props: CaptureProps) {
  const t = useT();
  const { place, visit } = props;
  const draft = useCaptureDraft(props);
  const chosen = draft?.kind === "choice" ? draft.option : null;
  return (
    <Frame
      back={props.back}
      where={props.where}
      heading={place.capture.label}
      actions={
        <Button variant="primary" large disabled={chosen === null} onClick={props.onNext}>
          {t("einsatz.capture.next")}
        </Button>
      }
    >
      <Radios
        legend={place.capture.label}
        legendHidden
        options={(place.capture.options ?? []).map((option) => ({ value: option.id, label: option.label }))}
        value={chosen}
        onChange={(option) => setCapture(visit, place.capture.id, { kind: "choice", option })}
      />
    </Frame>
  );
}
