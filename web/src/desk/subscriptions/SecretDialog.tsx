import { useState } from "react";
import { Checkbox, Dialog, Heading, Input, Label, Modal, ModalOverlay, TextField } from "react-aria-components";
import { useT } from "../../i18n";
import { announce } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { copyText } from "../format";

/**
 * A subscription's secret, shown once. It lives in the caller's state and
 * nowhere else. Escape and a click beside the dialog do nothing: a stray key
 * would lose a secret that can only be replaced, not read again.
 */
export function SecretDialog({ secret, onDone }: { secret: string | null; onDone: () => void }) {
  const t = useT();
  const [saved, setSaved] = useState(false);
  const [note, setNote] = useState<string>();
  const close = () => {
    setSaved(false);
    setNote(undefined);
    onDone();
  };

  async function copy() {
    if (!secret) return;
    const said = t((await copyText(secret)) ? "visit.copied" : "visit.copyFailed");
    setNote(said);
    announce(said);
  }

  return (
    <ModalOverlay className="scrim" isOpen={secret !== null} isDismissable={false} isKeyboardDismissDisabled>
      <Modal className="sheet">
        <Dialog role="alertdialog">
          <Heading slot="title">{t("abos.secret")}</Heading>
          <TextField className="field" isReadOnly value={secret ?? ""}>
            <Label className="sr-only">{t("abos.secret")}</Label>
            <Input className="input secret" onFocus={(event) => event.currentTarget.select()} />
          </TextField>
          <div className="row">
            <Button onPress={() => void copy()}>{t("visit.copy")}</Button>
            {note ? <span className="faint">{note}</span> : null}
          </div>
          <p>{t("abos.secretOnce")}</p>
          <Checkbox className="check" isSelected={saved} onChange={setSaved}>
            <span className="box" aria-hidden="true" />
            {t("abos.secretSaved")}
          </Checkbox>
          <div className="sheet-actions">
            <Button variant="primary" isDisabled={!saved} onPress={close}>
              {t("abos.done")}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
