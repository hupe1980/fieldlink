import { Outlet, useRouter, useRouterState } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useRef } from "react";
import { I18nProvider, RouterProvider } from "react-aria-components";
import { useT } from "../i18n";
import { Announcer } from "../ui/announce";
import { UndoRegion } from "../ui/undo";
import { useDevelopment } from "./development";

const DevBar = lazy(() => import("../dev/DevBar").then((module) => ({ default: module.DevBar })));

/** After a navigation the new screen's heading has the focus, unless the person is already inside the screen. */
function useFocusOnNavigate() {
  const pathname = useRouterState({ select: (state) => state.resolvedLocation?.pathname });
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    const main = document.querySelector("main");
    if (main?.contains(document.activeElement)) return;
    main?.querySelector<HTMLElement>("h1")?.focus();
  }, [pathname]);
}

export function Root() {
  const t = useT();
  const router = useRouter();
  const development = useDevelopment();
  useFocusOnNavigate();
  return (
    // Numbers and dates are German whatever the language of the labels.
    <I18nProvider locale="de-DE">
      <RouterProvider navigate={(href) => router.history.push(href)}>
        <a className="skip" href="#content">
          {t("app.skip")}
        </a>
        {development ? (
          <Suspense fallback={<div className="dev-bar" />}>
            <DevBar />
          </Suspense>
        ) : null}
        <div className={development ? "has-dev-bar" : undefined}>
          <Outlet />
        </div>
        <Announcer />
        <UndoRegion />
      </RouterProvider>
    </I18nProvider>
  );
}
