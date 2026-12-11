import { useMutation, useQuery, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { useState } from "react";
import { api, call, type Schemas } from "../../api/client";
import { inboxQuery, packageEventsQuery, packageQuery } from "../../api/queries";
import { useT, type T } from "../../i18n";
import { formatDate, formatMoney, formatPostcodes, lastDay } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { problemLine } from "../../ui/states";
import { Status } from "../../ui/Status";
import { Timeline, type TimelineEntry } from "../../ui/Timeline";
import { Answer } from "../Answer";
import { PACKAGE_SHAPE, packageStanding, useCallOff } from "./package";

const route = getRouteApi("/desk/pakete/$id");

/** A Paket's own events, said in German. */
function timeline(t: T, events: readonly Schemas["Event"][]): TimelineEntry[] {
  return events.flatMap((event) => {
    const reason = (event.data.reason as Schemas["Reason"] | undefined)?.label;
    const label =
      event.type === "de.fieldlink.package.offered"
        ? t("packages.events.offered")
        : event.type === "de.fieldlink.package.taken"
          ? t("packages.events.taken")
          : event.type === "de.fieldlink.package.unplaced"
            ? reason
              ? t("packages.events.unplaced", { reason })
              : t("packages.events.unplacedPlain")
            : null;
    return label ? [{ id: event.id, at: event.time, label }] : [];
  });
}

/** One Paket: what it is, whether the firm may, and the one action when it may. */
export function PackagePage() {
  const t = useT();
  const { id } = route.useParams();
  const { data: pkg } = useSuspenseQuery(packageQuery(id));
  const events = useQuery(packageEventsQuery(id));
  const callOff = useCallOff();
  const queryClient = useQueryClient();
  const [resending, setResending] = useState(false);
  const [resent, setResent] = useState<string>();
  const resend = useMutation({
    mutationFn: () => call(api.POST("/api/v1/firms/{firm}/link", { params: { path: { firm: pkg.firm } }, body: {} })),
    onSuccess: (sent) => {
      const sentence = t("packages.resent", { date: formatDate(sent.expires_at) });
      setResending(false);
      setResent(sentence);
      announce(sentence);
      focusOn("package-resent");
      return queryClient.invalidateQueries({ queryKey: inboxQuery.queryKey });
    },
  });

  const callable = pkg.state === "proposed" || pkg.state === "unplaced";
  const allowed = pkg.eligibility?.eligible !== false;
  const offeredAt = events.data?.findLast((event) => event.type === "de.fieldlink.package.offered")?.time;
  const standing = packageStanding(t, pkg, offeredAt);
  const entries = timeline(t, events.data ?? []);

  return (
    <Page
      title={`${pkg.firm_name}\u00a0· ${pkg.count}\u00a0${pkg.job_type_name}`}
      lead={[formatPostcodes(pkg.postcodes), t("packages.due", { date: formatDate(pkg.last_due) }), pkg.plan ? t("packages.plan", { plan: pkg.plan }) : null].filter(Boolean).join(" · ")}
    >
      <div className="row mb-5" id="package-state" tabIndex={-1}>
        <Status kind={PACKAGE_SHAPE[pkg.state]}>{t(`status.package.${pkg.state}`)}</Status>
        {standing ? <span className="soft num">{standing}</span> : null}
      </div>
      {pkg.note ? <p className="notice mb-5">{t("packages.note", { note: pkg.note })}</p> : null}

      <div className="two">
        <div className="stack gap-5">
          {pkg.streets.length > 0 ? <section className="card pad" aria-labelledby="package-streets">
            <h2 id="package-streets" className="row justify-between mt-0 mb-2">
              {t("packages.streets")}
              <span className="faint num">{t("packages.streetCount", { count: pkg.streets.length })}</span>
            </h2>
            <ul className="streets">
              {pkg.streets.map((street) => (
                <li key={`${street.postcode}-${street.street}`}>
                  <span className="plz">{street.postcode}</span>
                  <span>{street.street}</span>
                  <span className="n">{street.count}</span>
                </li>
              ))}
            </ul>
          </section> : null}
          <section className="card pad" aria-labelledby="package-prices">
            <h2 id="package-prices" className="mt-0 mb-3">
              {t("packages.prices")}
            </h2>
            <dl className="prices">
              {pkg.prices.map((price) => (
                <div key={price.item} className="contents">
                  <dt>{formatMoney(price.amount)}</dt>
                  <dd>{price.label}</dd>
                </div>
              ))}
            </dl>
            <p className="mt-3 mb-0">{pkg.payment_term}</p>
          </section>
          <p className="faint m-0">
            <Link to="/desk/auftraege" search={{ package: pkg.id }}>
              {t("packages.jobs")}
            </Link>
            {` · ${t("packages.versions", { catalog: pkg.catalog_version, framework: pkg.framework_version })}`}
          </p>
        </div>

        <div className="stack gap-5 aside">
          <Answer title={t("eligibility.firm")} eligibility={pkg.eligibility} />
          {callable ? (
            <div className="stack gap-2">
              {allowed ? (
                <Button
                  variant="primary"
                  isPending={callOff.isPending}
                  onPress={() =>
                    callOff.mutate(pkg.id, {
                      onSuccess: (next) => {
                        announce(t("packages.announceCalledOff", { due: formatDate(lastDay(next.answer_due ?? "")) }));
                        focusOn("package-state");
                      },
                    })
                  }
                >
                  {t(pkg.state === "unplaced" ? "packages.callOffAgain" : "packages.callOff")}
                </Button>
              ) : (
                <p className="soft m-0">{t("packages.notAllowed")}</p>
              )}
              {callOff.error ? (
                <p className="field-error m-0" role="alert">
                  {problemLine(t, callOff.error)}
                </p>
              ) : null}
            </div>
          ) : null}
          {pkg.state === "taken" ? (
            <div className="stack gap-2">
              <Button onPress={() => setResending(true)}>{t("packages.resend")}</Button>
              {resent ? (
                <p className="soft m-0" id="package-resent" tabIndex={-1}>
                  {resent}
                </p>
              ) : null}
            </div>
          ) : null}
          <section className="card pad" aria-labelledby="package-timeline">
            <h2 id="package-timeline" className="mt-0 mb-3">
              {t("packages.timeline")}
            </h2>
            {entries.length > 0 ? <Timeline entries={entries} /> : <p className="soft m-0">{events.isPending ? t("app.loading") : t("packages.noTimeline")}</p>}
          </section>
        </div>
      </div>
      <Sheet title={t("packages.resendTitle")} role="alertdialog" isOpen={resending} onOpenChange={setResending}>
        <p>{t("packages.resendConsequence", { firm: pkg.firm_name })}</p>
        {resend.error ? (
          <p className="field-error" role="alert">
            {problemLine(t, resend.error)}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button variant="primary" isPending={resend.isPending} onPress={() => resend.mutate()}>
            {t("packages.resendConfirm")}
          </Button>
          <Button variant="quiet" onPress={() => setResending(false)}>
            {t("app.back")}
          </Button>
        </div>
      </Sheet>
    </Page>
  );
}
