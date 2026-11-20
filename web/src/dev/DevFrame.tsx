import { Outlet, useRouteContext } from "@tanstack/react-router";
import { useT } from "../i18n";
import { Shell } from "../shell/Shell";
import { SignIn } from "../shell/SignIn";
import { EmptyState } from "../ui/states";

/** The development pages sit in the Desk's shell and exist in development mode only. */
export function DevFrame() {
  const t = useT();
  const { me } = useRouteContext({ from: "/dev" });
  if (!me) return <SignIn />;
  return (
    <Shell me={me}>
      {me.development ? (
        <Outlet />
      ) : (
        <>
          <h1 className="sr-only" tabIndex={-1}>
            {t("dev.mode")}
          </h1>
          <EmptyState title={t("dev.only")} />
        </>
      )}
    </Shell>
  );
}
