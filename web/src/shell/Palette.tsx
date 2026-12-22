import { Autocomplete, Dialog, Header, Input, Keyboard, Menu, MenuItem, MenuSection, Modal, ModalOverlay, SearchField, Text, useFilter } from "react-aria-components";
import { useT, type MessageKey } from "../i18n";
import { Icon, type IconName } from "../ui/Icon";

export type Command = { id: string; label: MessageKey; icon: IconName; keys?: readonly string[]; run: () => void };

/** Every area and every global action by name: ⌘K or Ctrl K, type, ↵. */
export function Palette({ isOpen, onOpenChange, areas, actions }: { isOpen: boolean; onOpenChange: (open: boolean) => void; areas: readonly Command[]; actions: readonly Command[] }) {
  const t = useT();
  const { contains } = useFilter({ sensitivity: "base" });
  const run = (id: React.Key) => {
    const command = [...areas, ...actions].find((candidate) => candidate.id === id);
    onOpenChange(false);
    command?.run();
  };
  const item = (command: Command) => (
    <MenuItem key={command.id} id={command.id} textValue={t(command.label)} className="option palette-item">
      <Icon name={command.icon} className="icon" />
      <Text slot="label">{t(command.label)}</Text>
      {command.keys ? (
        <Keyboard className="palette-keys">
          {command.keys.map((key) => (
            <kbd key={key}>{key}</kbd>
          ))}
        </Keyboard>
      ) : null}
    </MenuItem>
  );
  return (
    <ModalOverlay className="scrim palette-scrim" isOpen={isOpen} onOpenChange={onOpenChange} isDismissable>
      <Modal className="palette">
        <Dialog aria-label={t("palette.title")}>
          <Autocomplete filter={contains}>
            <SearchField className="search palette-search" aria-label={t("palette.field")} autoFocus>
              <Icon name="search" className="icon" />
              <Input className="input" placeholder={t("palette.placeholder")} />
            </SearchField>
            <Menu className="palette-list" onAction={run} renderEmptyState={() => <p className="palette-empty">{t("palette.empty")}</p>}>
              <MenuSection>
                <Header className="palette-head">{t("palette.areas")}</Header>
                {areas.map(item)}
              </MenuSection>
              <MenuSection>
                <Header className="palette-head">{t("palette.actions")}</Header>
                {actions.map(item)}
              </MenuSection>
            </Menu>
          </Autocomplete>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
