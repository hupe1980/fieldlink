import { Button, DropZone, FileTrigger } from "react-aria-components";
import { Icon } from "./Icon";

type Props = {
  label: string;
  hint: string;
  onFile: (file: File) => void;
  /** Called when a drop holds no single file. */
  onRefuse: () => void;
  isDisabled?: boolean;
};

/** A large area that takes a dropped file and is also the button that opens the file chooser. */
export function DropArea({ label, hint, onFile, onRefuse, isDisabled = false }: Props) {
  return (
    <DropZone
      className="drop"
      isDisabled={isDisabled}
      onDrop={(event) => {
        const files = event.items.filter((item) => item.kind === "file");
        const only = files.length === 1 ? files[0] : undefined;
        if (!only) return onRefuse();
        void only.getFile().then(onFile);
      }}
    >
      <FileTrigger
        onSelect={(files) => {
          const file = files?.[0];
          if (file) onFile(file);
        }}
      >
        <Button className="drop-button" isDisabled={isDisabled}>
          <Icon name="doc" className="icon" />
          {label}
          <small>{hint}</small>
        </Button>
      </FileTrigger>
    </DropZone>
  );
}
