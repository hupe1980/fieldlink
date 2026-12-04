import { useSuspenseQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { Schemas } from "../../api/client";
import { packagesQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { Page } from "../../ui/Page";
import { EmptyState } from "../../ui/states";
import { Status } from "../../ui/Status";
import { PACKAGE_SHAPE, packageLine, packageStanding } from "./package";

const ORDER: readonly Schemas["PackageState"][] = ["proposed", "offered", "taken", "unplaced"];

/** Every Paket, grouped by where it stands. */
export function Packages() {
  const t = useT();
  const { data } = useSuspenseQuery(packagesQuery);
  return (
    <Page title={t("packages.title")} lead={t("packages.lead")}>
      {data.items.length === 0 ? (
        <EmptyState title={t("packages.empty")}>
          <Link to="/desk/import" className="btn primary">
            {t("packages.toImport")}
          </Link>
        </EmptyState>
      ) : (
        ORDER.map((state) => {
          const group = data.items.filter((pkg) => pkg.state === state);
          if (group.length === 0) return null;
          return (
            <section key={state} className="section" aria-labelledby={`packages-${state}`}>
              <h2 id={`packages-${state}`} className="row gap-2">
                <Status kind={PACKAGE_SHAPE[state]}>{t(`status.package.${state}`)}</Status>
                <span className="faint num">{group.length}</span>
              </h2>
              <ul className="list card">
                {group.map((pkg) => {
                  const standing = packageStanding(t, pkg);
                  return (
                    <li key={pkg.id}>
                      <Link to="/desk/pakete/$id" params={{ id: pkg.id }} className="item-link">
                        <strong>{pkg.firm_name}</strong>
                        <span className="soft">{` · ${packageLine(t, pkg)}`}</span>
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
