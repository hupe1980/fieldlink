// Every house component in every state, with invented data: the place to review a change first.
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { useT } from "../i18n";
import { Button } from "../ui/Button";
import { Field } from "../ui/Field";
import { Icon, type IconName } from "../ui/Icon";
import { Page } from "../ui/Page";
import { restoreScheme, showScheme, type Scheme } from "../ui/scheme";
import { Select } from "../ui/Select";
import { EmptyState, ErrorState, Skeleton } from "../ui/states";
import { Status } from "../ui/Status";
import { Stepper } from "../ui/Stepper";
import { Timeline } from "../ui/Timeline";
import { offerUndo } from "../ui/undo";

const route = getRouteApi("/dev/gallery");

// A record, so a new icon in the stack's set fails the type check until it is shown here.
const ICONS = Object.keys({
  back: 1, bars: 1, blocked: 1, check: 1, chevron: 1, clock: 1, close: 1, copy: 1, doc: 1, download: 1, external: 1, flow: 1, grid: 1, info: 1,
  lock: 1, menu: 1, person: 1, renew: 1, search: 1, sparkle: 1, stop: 1, thumb: 1, tray: 1, tune: 1, undo: 1, unknown: 1, warn: 1,
} satisfies Record<IconName, 1>) as IconName[];
const SCHEMES: readonly Scheme[] = ["system", "light", "dark"];
const DAY = "2026-12-14";

export function Gallery() {
  const t = useT();
  const theme = route.useSearch().theme ?? "system";
  const navigate = useNavigate({ from: "/dev/gallery" });
  useEffect(() => {
    showScheme(theme);
    return restoreScheme;
  }, [theme]);

  return (
    <Page title={t("dev.gallery.title")} lead={t("dev.gallery.lead")}>
      <div className="gallery">
        <ToggleButtonGroup
          aria-label={t("dev.gallery.scheme")}
          className="chips"
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={[theme]}
          onSelectionChange={(selected) => {
            const next = SCHEMES.find((option) => selected.has(option)) ?? "system";
            void navigate({ search: next === "system" ? {} : { theme: next }, replace: true });
          }}
        >
          {SCHEMES.map((option) => (
            <ToggleButton key={option} id={option} className="chip">
              {t(`keys.${option}`)}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>

        <section className="card pad stack gap-3" aria-labelledby="g-status">
          <h2 id="g-status">{t("dev.gallery.status")}</h2>
          <div className="row">
            <Status kind="critical">{t("status.job.failed")}</Status>
            <Status kind="soon">{t("abnahme.today")}</Status>
            <Status kind="done">{t("status.job.accepted")}</Status>
            <Status kind="info">{t("abos.delivery.pending")}</Status>
            <Status kind="neutral">{t("status.job.created")}</Status>
          </div>
        </section>

        <section className="card pad stack gap-3" aria-labelledby="g-buttons">
          <h2 id="g-buttons">{t("dev.gallery.buttons")}</h2>
          <div className="row">
            <Button variant="primary">{t("abos.ping")}</Button>
            <Button>{t("abos.pause")}</Button>
            <Button variant="quiet">{t("abos.remove")}</Button>
            <Button isPending>{t("abos.resume")}</Button>
            <Button isDisabled>{t("abos.renew")}</Button>
          </div>
          <Button variant="primary" large>
            {t("abnahme.accept")}
          </Button>
        </section>

        <section className="card pad stack gap-4" aria-labelledby="g-fields">
          <h2 id="g-fields">{t("dev.gallery.fields")}</h2>
          <Field label={t("dev.gallery.field")} hint={t("dev.gallery.hint")} defaultValue="1ESY1160512345" />
          <Field label={t("dev.gallery.field")} error={t("dev.gallery.invalid")} />
          <Select
            label={t("keys.scheme")}
            options={SCHEMES.map((option) => ({ id: option, label: t(`keys.${option}`) }))}
            value="system"
            onChange={() => undefined}
          />
        </section>

        <section className="card pad stack gap-3" aria-labelledby="g-notices">
          <h2 id="g-notices">{t("dev.gallery.notices")}</h2>
          <p className="notice">
            <Icon name="info" className="icon" />
            {t("dev.gallery.noticeInfo")}
          </p>
          <p className="notice info">
            <Icon name="info" className="icon" />
            {t("dev.gallery.noticeInfo")}
          </p>
          <p className="notice critical">
            <Icon name="warn" className="icon" />
            {t("dev.gallery.notice")}
          </p>
        </section>

        <section className="stack gap-3" aria-labelledby="g-states">
          <h2 id="g-states">{t("dev.gallery.states")}</h2>
          <EmptyState title={t("dev.gallery.empty")} />
          <Skeleton rows={3} />
          <ErrorState error={new Error("invented")} onRetry={() => undefined} />
        </section>

        <section className="card pad stack gap-3" aria-labelledby="g-steps">
          <h2 id="g-steps">{t("dev.gallery.steps")}</h2>
          <Stepper label={t("dev.gallery.steps")} steps={[t("dev.gallery.step1"), t("dev.gallery.step2"), t("dev.gallery.step3")]} current={1} />
          <h3>{t("dev.gallery.timeline")}</h3>
          <Timeline
            entries={[
              { id: "1", at: `${DAY}T08:02:00Z`, label: t("status.job.created") },
              { id: "2", at: `${DAY}T09:15:00Z`, label: t("status.job.placed") },
              { id: "3", at: `${DAY}T14:40:00Z`, label: t("status.job.submitted") },
            ]}
          />
        </section>

        <section className="card pad stack gap-3" aria-labelledby="g-icons">
          <h2 id="g-icons">{t("dev.gallery.icons")}</h2>
          <ul className="gallery-icons" aria-labelledby="g-icons">
            {ICONS.map((name) => (
              <li key={name}>
                <Icon name={name} className="icon" />
              </li>
            ))}
          </ul>
        </section>

        <section className="card pad stack gap-3" aria-labelledby="g-undo">
          <h2 id="g-undo">{t("dev.gallery.undo")}</h2>
          <div className="row">
            <Button onPress={() => offerUndo({ text: t("dev.gallery.undoText"), undo: () => undefined })}>{t("dev.gallery.undoTry")}</Button>
          </div>
        </section>
      </div>
    </Page>
  );
}
