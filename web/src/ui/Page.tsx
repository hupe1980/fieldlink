import { useEffect, type ReactNode } from "react";
import { useT } from "../i18n";

type Props = { title: string; lead?: ReactNode; actions?: ReactNode; children: ReactNode };

/** A screen: its one `h1`, which names the document and takes focus after a navigation. */
export function Page({ title, lead, actions, children }: Props) {
  const t = useT();
  useEffect(() => {
    document.title = `${title} · ${t("app.name")}`;
  }, [title, t]);
  return (
    <>
      <header className="row justify-between">
        <div>
          <h1 tabIndex={-1}>{title}</h1>
          {lead ? <p className="lead">{lead}</p> : null}
        </div>
        {actions}
      </header>
      {children}
    </>
  );
}
