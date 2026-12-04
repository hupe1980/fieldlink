import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { setLanguage, useLanguage, useT, type MessageKey } from "../i18n";
import { Button } from "../ui/Button";
import { Sheet } from "../ui/Sheet";

const KEYS: readonly { keys: readonly string[]; chord?: boolean; label: MessageKey }[] = [
  { keys: ["g", "e"], chord: true, label: "keys.inbox" },
  { keys: ["g", "i"], chord: true, label: "keys.import" },
  { keys: ["g", "a"], chord: true, label: "keys.jobs" },
  { keys: ["g", "n"], chord: true, label: "keys.abnahme" },
  { keys: ["g", "p"], chord: true, label: "keys.packages" },
  { keys: ["g", "r"], chord: true, label: "keys.abrechnung" },
  { keys: ["g", "b"], chord: true, label: "keys.abos" },
  { keys: ["/"], label: "keys.search" },
  { keys: ["↑", "↓"], label: "keys.rows" },
  { keys: ["↵"], label: "keys.enter" },
  { keys: ["Esc"], label: "keys.escape" },
  { keys: ["?"], label: "keys.help" },
];

/** The list of keys, and the one setting the screens have: the language of the labels. */
export function Keys({ isOpen, onOpenChange }: { isOpen: boolean; onOpenChange: (open: boolean) => void }) {
  const t = useT();
  const language = useLanguage();
  return (
    <Sheet title={t("keys.title")} isOpen={isOpen} onOpenChange={onOpenChange}>
      <dl className="keys">
        {KEYS.map((entry) => (
          <div key={entry.label} className="contents">
            <dt>
              {entry.keys.map((key, index) => (
                <span key={key} className="contents">
                  {index > 0 && entry.chord ? t("keys.then") : null}
                  <kbd>{key}</kbd>
                </span>
              ))}
            </dt>
            <dd>{t(entry.label)}</dd>
          </div>
        ))}
      </dl>
      <div className="row justify-between">
        <ToggleButtonGroup
          aria-label={t("keys.language")}
          className="chips"
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={[language]}
          onSelectionChange={(selected) => void setLanguage(selected.has("en") ? "en" : "de")}
        >
          <ToggleButton id="de" className="chip">
            {t("keys.german")}
          </ToggleButton>
          <ToggleButton id="en" className="chip">
            {t("keys.english")}
          </ToggleButton>
        </ToggleButtonGroup>
        <Button onPress={() => onOpenChange(false)}>{t("app.close")}</Button>
      </div>
    </Sheet>
  );
}
