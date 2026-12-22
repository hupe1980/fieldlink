import { Button, ListBox, ListBoxItem, Popover, Select as AriaSelect, SelectValue, type Key } from "react-aria-components";
import { cls } from "./Button";
import { Icon } from "./Icon";

export type Option = { id: string; label: string; divide?: boolean };

type Props = {
  /** The accessible name; a select in a table has no visible label of its own. */
  label: string;
  options: readonly Option[];
  value: string;
  onChange: (value: string) => void;
  /** Drawn dashed: a choice that is still open. */
  unset?: boolean;
  isDisabled?: boolean;
};

/** One choice from a short list, with type-ahead and arrow keys. */
export function Select({ label, options, value, onChange, unset = false, isDisabled = false }: Props) {
  return (
    <AriaSelect aria-label={label} selectedKey={value} onSelectionChange={(key: Key | null) => key != null && onChange(String(key))} isDisabled={isDisabled}>
      <Button className={cls("select-button", unset && "unset")}>
        <SelectValue />
        <Icon name="chevron" className="icon" />
      </Button>
      <Popover className="popover">
        <ListBox items={options}>
          {(option) => (
            <ListBoxItem id={option.id} className={cls("option", option.divide && "divide")}>
              {option.label}
            </ListBoxItem>
          )}
        </ListBox>
      </Popover>
    </AriaSelect>
  );
}
