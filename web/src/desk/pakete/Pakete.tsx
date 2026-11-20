import { useSuspenseQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { Schemas } from "../../api/client";
import { paketeQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { Page } from "../../ui/Page";
import { EmptyState } from "../../ui/states";
import { Status } from "../../ui/Status";
import { PAKET_SHAPE, paketLine, paketStanding } from "./paket";

const ORDER: readonly Schemas["PaketState"][] = ["proposed", "offered", "taken", "unplaced"];

/** Every Paket, grouped by where it stands. */
export function Pakete() {
  const t = useT();
  const { data } = useSuspenseQuery(paketeQuery);
  return (
    <Page title={t("pakete.title")} lead={t("pakete.lead")}>
      {data.items.length === 0 ? (
        <EmptyState title={t("pakete.empty")}>
          <Link to="/desk/import" className="btn primary">
            {t("pakete.toImport")}
          </Link>
        </EmptyState>
      ) : (
        ORDER.map((state) => {
          const group = data.items.filter((paket) => paket.state === state);
          if (group.length === 0) return null;
          return (
            <section key={state} className="section" aria-labelledby={`pakete-${state}`}>
              <h2 id={`pakete-${state}`} className="row gap-2">
                <Status kind={PAKET_SHAPE[state]}>{t(`status.paket.${state}`)}</Status>
                <span className="faint num">{group.length}</span>
              </h2>
              <ul className="list card">
                {group.map((paket) => {
                  const standing = paketStanding(t, paket);
                  return (
                    <li key={paket.id}>
                      <Link to="/desk/pakete/$id" params={{ id: paket.id }} className="item-link">
                        <strong>{paket.firm_name}</strong>
                        <span className="soft">{` · ${paketLine(t, paket)}`}</span>
                        {standing ? <span className="faint block mt-1">{standing}</span> : null}
                      </Link>
                    </li>
                  );
                })}
              </ul>
            </section>
          );
        })
      )}
    </Page>
  );
}
