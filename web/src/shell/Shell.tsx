import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import type { Schemas } from "../api/client";
import { waitingCountQuery } from "../api/money";
import { inboxQuery } from "../api/queries";
import { useT } from "../i18n";
import { Button } from "../ui/Button";
import { AboIcon, AcceptIcon, Brand, ImportIcon, InboxIcon, JobsIcon, KeyIcon, PackageIcon, StatementIcon } from "../ui/icons";
import { Keys } from "./Keys";

const AREAS = [
  { to: "/desk", key: "e", label: "nav.inbox", Icon: InboxIcon, exact: true },
  { to: "/desk/import", key: "i", label: "nav.import", Icon: ImportIcon, exact: false },
  { to: "/desk/auftraege", key: "a", label: "nav.jobs", Icon: JobsIcon, exact: false },
  { to: "/desk/abnahme", key: "n", label: "nav.abnahme", Icon: AcceptIcon, exact: false },
  { to: "/desk/pakete", key: "p", label: "nav.packages", Icon: PackageIcon, exact: false },
  { to: "/desk/abrechnung", key: "r", label: "nav.abrechnung", Icon: StatementIcon, exact: false },
  { to: "/desk/abos", key: "b", label: "nav.abos", Icon: AboIcon, exact: false },
] as const;

const TYPING = "input, textarea, select, [contenteditable='true'], [role='dialog'], [role='alertdialog'], [role='listbox']";
const searchField = () => document.querySelector<HTMLInputElement>("[data-search] input");

/** `g` then a letter jumps between areas, `/` goes to the search, `?` lists the keys. */
function useKeys(showKeys: () => void) {
  const navigate = useNavigate();
  useEffect(() => {
    let jumpUntil = 0;
    const onKey = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented) return;
      if (event.target instanceof Element && event.target.closest(TYPING)) return;
      if (event.timeStamp < jumpUntil) {
        jumpUntil = 0;
        const area = AREAS.find((candidate) => candidate.key === event.key);
        if (area) {
          event.preventDefault();
          void navigate({ to: area.to });
        }
        return;
      }
      if (event.key === "g") {
        jumpUntil = event.timeStamp + 1500;
      } else if (event.key === "/") {
        event.preventDefault();
        const field = searchField();
        if (field) field.focus();
        else void navigate({ to: "/desk/auftraege" }).then(() => setTimeout(() => searchField()?.focus(), 60));
      } else if (event.key === "?") {
        event.preventDefault();
        showKeys();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [navigate, showKeys]);
}

/** The coordinator's frame: a slim rail on a wide screen, a bar at the bottom of a narrow one. */
export function Shell({ me, children }: { me: Schemas["Me"]; children: ReactNode }) {
  const t = useT();
  const [keys, setKeys] = useState(false);
  const { data: inbox } = useQuery(inboxQuery);
  const open = inbox?.items.length ?? 0;
  const marked = useQuery(waitingCountQuery).data?.marked ?? 0;
  useKeys(useCallback(() => setKeys(true), []));

  const links = AREAS.map(({ to, label, Icon, exact }) => (
    <Link key={to} to={to} className="nav-link" activeOptions={{ exact, includeSearch: false }}>
      <Icon />
      {t(label)}
      {to === "/desk" && open > 0 ? (
        <span className="count">
          <span aria-hidden="true">{open}</span>
          <span className="sr-only">{t("nav.open", { count: open })}</span>
        </span>
      ) : null}
      {to === "/desk/abnahme" && marked > 0 ? (
        <span className="count">
          <span aria-hidden="true">{marked}</span>
          <span className="sr-only">{t("nav.marked", { count: marked })}</span>
        </span>
      ) : null}
    </Link>
  ));

  return (
    <div className="shell">
      <nav className="rail" aria-label={t("nav.label")}>
        <Link to="/desk" className="brand">
          <Brand />
          {t("app.name")}
        </Link>
        {links}
      </nav>
      <div className="top">
        <Link to="/desk" className="brand">
          <Brand />
          {t("app.name")}
        </Link>
        <div className="row flex-nowrap min-w-0 gap-2">
          <span className="principal">
            {me.auftraggeber.name}
            {me.operator ? (
              <span className="faint">
                {" · "}
                <span className="sr-only">{`${t("nav.signedIn")} `}</span>
                {me.operator.name}
              </span>
            ) : null}
          </span>
          <Button variant="quiet" className="keys-button" aria-label={t("nav.keys")} onPress={() => setKeys(true)}>
            <KeyIcon />
          </Button>
        </div>
      </div>
      <main id="content" className="content" tabIndex={-1}>
        {children}
      </main>
      <nav className="tabs" aria-label={t("nav.label")}>
        {links}
      </nav>
      <Keys isOpen={keys} onOpenChange={setKeys} />
    </div>
  );
}
