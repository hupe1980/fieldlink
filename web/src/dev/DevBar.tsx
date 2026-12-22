import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useRouter, useRouterState } from "@tanstack/react-router";
import { api, call } from "../api/client";
import { clockQuery } from "../api/queries";
import { useT } from "../i18n";
import { formatDateTime } from "../i18n/format";
import { announce } from "../ui/announce";
import { Button } from "../ui/Button";
import { Select } from "../ui/Select";

type Role = "coordinator" | "firm" | "monteur";

/** From this width on Einsatz is shown in a phone-sized frame; below it the window is the phone. */
export const WIDE = "(min-width: 48rem)";

/** A fresh development key of a firm's office or of a Monteur. */
export const devKey = async (role: "firm" | "monteur") => (await call(api.GET("/api/v1/dev/session", { params: { query: { role } } }))).token;

/** Fixed above every screen in development mode: the role, the simulated time, and two ways to move it. */
export function DevBar() {
  const t = useT();
  const router = useRouter();
  const queryClient = useQueryClient();
  const role: Role = useRouterState({
    select: (state) => (state.location.pathname.startsWith("/f") ? "firm" : state.location.pathname.startsWith("/dev/einsatz") ? "monteur" : "coordinator"),
  });
  const clock = useQuery(clockQuery);
  const advance = useMutation({
    mutationFn: (days: number) => call(api.POST("/api/v1/dev/clock/advance", { body: { days } })),
    onSuccess: async (next) => {
      queryClient.setQueryData(clockQuery.queryKey, next);
      // Moving the clock runs the service's passes: everything on screen may have changed.
      await queryClient.invalidateQueries();
      announce(t("dev.advanced", { time: formatDateTime(next.now) }));
    },
  });

  // Not development mode after all: the bar is not there.
  if (clock.error) return null;

  async function switchRole(next: string) {
    if (next === "coordinator") return void router.navigate({ to: "/desk" });
    // The key travels in the fragment, as the office's and the Monteur's links carry it.
    if (next === "firm") return location.assign(`/f#${await devKey("firm")}`);
    if (window.matchMedia(WIDE).matches) return void router.navigate({ to: "/dev/einsatz" });
    location.assign(`/einsatz#${await devKey("monteur")}`);
  }

  return (
    <div className="dev-bar" role="region" aria-label={t("dev.mode")}>
      <Link to="/dev">{t("dev.mode")}</Link>
      <Link to="/dev/gallery" className="only-wide">
        {t("dev.toGallery")}
      </Link>
      <span className="dev-role">
        <span className="only-wide" aria-hidden="true">
          {t("dev.role")}
        </span>
        <Select
          label={t("dev.role")}
          value={role}
          onChange={(next) => void switchRole(next)}
          options={[
            { id: "coordinator", label: t("dev.coordinator") },
            { id: "firm", label: t("dev.firm") },
            { id: "monteur", label: t("dev.monteur") },
          ]}
        />
      </span>
      <span className="dev-time num">
        <span className="only-wide">{`${t("dev.time")}: `}</span>
        <time dateTime={clock.data?.now}>{clock.data ? formatDateTime(clock.data.now) : null}</time>
      </span>
      <Button isPending={advance.isPending && advance.variables === 1} onPress={() => advance.mutate(1)}>
        {t("dev.plusOne")}
      </Button>
      <Button isPending={advance.isPending && advance.variables === 3} onPress={() => advance.mutate(3)}>
        {t("dev.plusThree")}
      </Button>
    </div>
  );
}
