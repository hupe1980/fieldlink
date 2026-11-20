import { useEffect, useId, useRef, type ReactNode } from "react";

type Props = {
  title: string;
  open: boolean;
  onClose: () => void;
  /** `alertdialog` for a confirmation whose consequence must be read. */
  role?: "dialog" | "alertdialog";
  children: ReactNode;
};

/**
 * A sheet on the platform's `<dialog>`: it rises from the bottom of a phone, keeps
 * the focus inside, closes with Escape or a tap beside it, and gives the focus back.
 */
export function Sheet({ title, open, onClose, role = "dialog", children }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  const wanted = useRef(open);
  useEffect(() => {
    wanted.current = open;
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    else if (!open && dialog.open) dialog.close();
  }, [open]);
  return (
    <dialog
      ref={ref}
      className="lsheet"
      role={role}
      aria-labelledby={id}
      onClose={() => {
        // The dialog reports its closing late. If the owner closed it, that is no news,
        // and by then the owner may have opened another sheet that the report must not close.
        if (wanted.current) onClose();
      }}
      onCancel={(event) => {
        // The address holds whether the sheet is open; the owner closes it.
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === ref.current) onClose();
      }}
    >
      {open ? (
        <div className="lsheet-body">
          <h2 id={id} tabIndex={-1}>
            {title}
          </h2>
          {children}
        </div>
      ) : null}
    </dialog>
  );
}
