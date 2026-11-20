// Development mode on a light entry: one line of 28 px above the page with the
// role, the simulated time and one way to move it. Fetched only where the
// service was seen in development mode.
import { useCallback, useEffect, useState } from "react";
import { markDevelopment } from "../api/development";
import { call, open } from "../api/lite";
import { ApiProblem } from "../api/problem";
import { createI18n } from "../i18n/core";
import { dev } from "../i18n/de/dev";
import { formatDateTime } from "../i18n/format";
import "./devline.css";
import { invalidate } from "./resource";

const { useT } = createI18n<typeof dev>(dev, async () => (await import("../i18n/en/dev")).dev);

export function DevLine({ role }: { role: "firm" | "monteur" }) {
  const t = useT();
  const [now, setNow] = useState<string | null>(null);
  const [gone, setGone] = useState(false);
  const read = useCallback(() => {
    call(open.GET("/api/v1/dev/clock")).then(
      (clock) => setNow(clock.now),
      (error: unknown) => {
        // Not development mode after all: the line is not there, and nothing asks again.
        if (error instanceof ApiProblem && error.status === 404) {
          markDevelopment(false);
          setGone(true);
        }
      },
    );
  }, []);
  useEffect(read, [read]);
  useEffect(() => {
    document.documentElement.classList.toggle("has-dev-line", !gone);
    return () => document.documentElement.classList.remove("has-dev-line");
  }, [gone]);
  if (gone) return null;

  const advance = () =>
    void call(open.POST("/api/v1/dev/clock/advance", { body: { days: 1 } })).then((clock) => {
      setNow(clock.now);
      // Moving the clock runs the service's passes: everything on screen may have changed.
      invalidate();
    }, read);

  return (
    <div className="dev-line" role="region" aria-label={t("dev.mode")}>
      {/* The page may sit in the phone frame of the development pages: the link leaves the frame. */}
      <a href="/dev" target="_top">
        {t("dev.mode")}
      </a>
      <span>{t(role === "firm" ? "dev.firm" : "dev.monteur")}</span>
      <time className="num" dateTime={now ?? undefined}>
        {now ? formatDateTime(now) : null}
      </time>
      <button type="button" onClick={advance}>
        {t("dev.plusOne")}
      </button>
    </div>
  );
}
