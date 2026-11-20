import { useQuery } from "@tanstack/react-query";
import { Link, Outlet, useRouterState } from "@tanstack/react-router";
import { useEffect } from "react";
import { ApiProblem } from "../api/problem";
import { useT } from "../i18n";
import { formatDate } from "../i18n/format";
import { Brand } from "../ui/icons";
import { ErrorState, Skeleton } from "../ui/states";
import { firmHomeQuery, useLinkRefused } from "./queries";

/** The firm's workspace: a slim bar with three tabs around a screen, or the one sentence that the link is no longer valid. */
export function FirmFrame() {
  const t = useT();
  const refused = useLinkRefused();
  const home = useQuery({ ...firmHomeQuery, enabled: !refused });
  // Every page that is not one of the other two tabs is a job's: a street, a job's Akte.
  const onOther = useRouterState({ select: (state) => /^\/f\/(monteure|abrechnung)/.test(state.location.pathname) });
  const invalid = refused || (home.error instanceof ApiProblem && home.error.status === 401);
  // The name is known only when the workspace was read before the link ended.
  const auftraggeber = home.data?.auftraggeber.name;

  useEffect(() => {
    if (invalid) document.title = `${t("firm.invalid")} · ${t("app.name")}`;
  }, [invalid, t]);

  if (invalid) {
    return (
      <main id="content" className="firm-invalid" tabIndex={-1}>
        <h1 tabIndex={-1}>{auftraggeber ? t("firm.invalidNamed", { auftraggeber }) : t("firm.invalid")}</h1>
      </main>
    );
  }

  return (
    <div className="firm">
      <header className="firm-top">
        <p className="firm-name">
          <Brand />
          {home.data ? (
            <span>
              <strong>{home.data.firm.name}</strong>
              {` · ${t("firm.workspace", { auftraggeber: home.data.auftraggeber.name })}`}
            </span>
          ) : null}
        </p>
        <nav className="firm-tabs" aria-label={t("firm.areas")}>
          <Link to="/f" className="firm-tab" activeOptions={{ exact: true, includeSearch: false }} {...(onOther ? {} : { "aria-current": "page" as const })}>
            {t("firm.tabs.jobs")}
          </Link>
          <Link to="/f/monteure" className="firm-tab">
            {t("firm.tabs.people")}
          </Link>
          <Link to="/f/abrechnung" className="firm-tab">
            {t("firmMoney.tab")}
          </Link>
        </nav>
        {home.data ? <p className="firm-until num">{t("firm.linkUntil", { date: formatDate(home.data.link_expires_at) })}</p> : null}
      </header>
      <main id="content" className="firm-content" tabIndex={-1}>
        {home.data ? (
          <Outlet />
        ) : home.error ? (
          <>
            <h1 className="sr-only" tabIndex={-1}>
              {t("error.title")}
            </h1>
            <ErrorState error={home.error} onRetry={() => void home.refetch()} />
          </>
        ) : (
          <Skeleton rows={4} />
        )}
      </main>
    </div>
  );
}
