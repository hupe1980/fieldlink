import { useState } from "react";
import { useT } from "../i18n";
import { announce } from "./announce";
import { Button } from "./Button";

/** Put text on the clipboard; `false` where the browser will not. */
async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** „Kopieren" for a value shown beside it; what happened is said beside the button and to a screen reader. */
export function Copy({ text, label, firm = false }: { text: string; label: string; firm?: boolean }) {
  const t = useT();
  const [said, setSaid] = useState<string>();
  return (
    <span className="copy">
      <Button
        variant="quiet"
        aria-label={label}
        onPress={async () => {
          const sentence = (await copyText(text)) ? t("visit.copied") : t(firm ? "record.copyFailedFirm" : "visit.copyFailed");
          setSaid(sentence);
          announce(sentence);
        }}
      >
        {t("visit.copy")}
      </Button>
      {said ? <span className="faint">{said}</span> : null}
    </span>
  );
}
