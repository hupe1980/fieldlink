import { Outlet, useRouteContext } from "@tanstack/react-router";
import { lazy, Suspense } from "react";
import { Pending } from "./fallbacks";
import { Shell } from "./Shell";

// Asked for only without a token: a signed-in Desk never loads the form.
const SignIn = lazy(() => import("./SignIn").then((module) => ({ default: module.SignIn })));

/** The coordinator's frame: the shell around a screen, or the question for the token. */
export function Desk() {
  const { me } = useRouteContext({ from: "/desk" });
  if (!me)
    return (
      <Suspense fallback={<Pending />}>
        <SignIn />
      </Suspense>
    );
  return (
    <Shell me={me}>
      <Outlet />
    </Shell>
  );
}
