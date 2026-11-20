import type { ReactNode } from "react";
import { Dialog, Heading, Modal, ModalOverlay } from "react-aria-components";

type Props = {
  title: string;
  isOpen: boolean;
  onOpenChange: (open: boolean) => void;
  /** `alertdialog` for a confirmation whose consequence must be read. */
  role?: "dialog" | "alertdialog";
  children: ReactNode;
};

/** A dialog that rises from the bottom on a phone and sits centred on a wide screen. Focus returns to what opened it. */
export function Sheet({ title, isOpen, onOpenChange, role = "dialog", children }: Props) {
  return (
    <ModalOverlay className="scrim" isOpen={isOpen} onOpenChange={onOpenChange} isDismissable>
      <Modal className="sheet">
        <Dialog role={role}>
          <Heading slot="title">{title}</Heading>
          {children}
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
