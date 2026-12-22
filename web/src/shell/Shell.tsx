import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import type { Schemas } from "../api/client";
import { waitingCountQuery } from "../api/money";
import { inboxQuery } from "../api/queries";
import { setLanguage, useLanguage, useT } from "../i18n";
import { Button } from "../ui/Button";
import { Brand } from "../ui/Brand";
import { Icon, type IconName } from "../ui/Icon";
import { setScheme } from "../ui/scheme";
import { Keys } from "./Keys";
import type { Command } from "./Palette";

// The palette loads when first opened: its menu is not part of the first screen.
const Palette = lazy(() => import("./Palette").then((module) => ({ default: module.Palette })));

const AREAS = [
  { to: "/desk", key: "e", label: "nav.inbox", icon: "tray", exact: true },
  { to: "/desk/import", key: "i", label: "nav.import", icon: "download", exact: false },
  { to: "/desk/auftraege", key: "a", label: "nav.jobs", icon: "menu", exact: false },
  { to: "/desk/abnahme", key: "n", label: "nav.abnahme", icon: "check", exact: false },
  { to: "/desk/pakete", key: "p", label: "nav.packages", icon: "grid", exact: false },
  { to: "/desk/abrechnung", key: "r", label: "nav.abrechnung", icon: "doc", exact: false },
  { to: "/desk/abos", key: "b", label: "nav.abos", icon: "flow", exact: false },
] as const satisfies readonly { to: string; key: string; label: string; icon: IconName; exact: boolean }[];

const TYPING = "input, textarea, select, [contenteditable='true'], [role='dialog'], [role='alertdialog'], [role='listbox']";
const searchField = () => document.querySelector<HTMLInputElement>("[data-search] input");

/** Focus the jobs' search, opening the jobs first where the view has none. */
function useGoSearch() {
  const navigate = useNavigate();
  return useCallback(() => {
    const field = searchField();
    if (field) field.focus();
    else void navigate({ to: "/desk/auftraege" }).then(() => setTimeout(() => searchField()?.focus(), 60));
  }, [navigate]);
}

/** ⌘K or Ctrl K opens the palette, `g` then a letter jumps between areas, `/` goes to the search, `?` lists the keys. */
function useKeys(showKeys: () => void, showPalette: () => void) {
  const navigate = useNavigate();
  const goSearch = useGoSearch();
  useEffect(() => {
    let jumpUntil = 0;
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && !event.altKey && event.key.toLowerCase() === "k") {
        event.preventDefault();
        showPalette();
        return;
      }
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
        goSearch();
      } else if (event.key === "?") {
        event.preventDefault();
        showKeys();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [navigate, showKeys, showPalette, goSearch]);
}

/** The coordinator's frame: a slim rail on a wide screen, a bar at the bottom of a narrow one. */
export function Shell({ me, children }: { me: Schemas["Me"]; children: ReactNode }) {
  const t = useT();
  const [keys, setKeys] = useState(false);
  const [palette, setPalette] = useState(false);
  const navigate = useNavigate();
  const goSearch = useGoSearch();
  const language = useLanguage();
  const { data: inbox } = useQuery(inboxQuery);
  const open = inbox?.items.length ?? 0;
  const marked = useQuery(waitingCountQuery).data?.marked ?? 0;
  useKeys(
    useCallback(() => setKeys(true), []),
    useCallback(() => setPalette(true), []),
  );
  const areas = useMemo<Command[]>(
    () => AREAS.map(({ to, key, label, icon }) => ({ id: to, label, icon, keys: ["g", key], run: () => void navigate({ to }) })),
    [navigate],
  );
  const actions = useMemo<Command[]>(
    () => [
      { id: "search", label: "palette.search", icon: "search", keys: ["/"], run: goSearch },
      { id: "keys", label: "palette.keys", icon: "tune", keys: ["?"], run: () => setKeys(true) },
      language === "de"
        ? { id: "english", label: "palette.english", icon: "renew", run: () => void setLanguage("en") }
        : { id: "german", label: "palette.german", icon: "renew", run: () => void setLanguage("de") },
      { id: "light", label: "palette.light", icon: "tune", run: () => setScheme("light") },
      { id: "dark", label: "palette.dark", icon: "tune", run: () => setScheme("dark") },
      { id: "system", label: "palette.system", icon: "tune", run: () => setScheme("system") },
    ],
    [goSearch, language],
  );

  const links = AREAS.map(({ to, label, icon, exact }) => (
    <Link key={to} to={to} className="nav-link" activeOptions={{ exact, includeSearch: false }}>
      <Icon name={icon} className="icon" />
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
      <div className="top material">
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
          <Button variant="quiet" className="keys-button" aria-label={t("nav.palette")} onPress={() => setPalette(true)}>
            <Icon name="search" className="icon" />
          </Button>
          <Button variant="quiet" className="keys-button" aria-label={t("nav.keys")} onPress={() => setKeys(true)}>
            <Icon name="tune" className="icon" />
          </Button>
        </div>
      </div>
      <main id="content" className="content" tabIndex={-1}>
        {children}
      </main>
      <nav className="tabs material" aria-label={t("nav.label")}>
        {links}
      </nav>
      <Keys isOpen={keys} onOpenChange={setKeys} />
      {palette ? (
        <Suspense fallback={null}>
          <Palette isOpen onOpenChange={setPalette} areas={areas} actions={actions} />
        </Suspense>
      ) : null}
    </div>
  );
}
