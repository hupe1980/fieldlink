import { useMutation, useQuery, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { useState } from "react";
import { api, call, type Schemas } from "../../api/client";
import { inboxQuery, paketEventsQuery, paketQuery } from "../../api/queries";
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
import { PAKET_SHAPE, paketStanding, useCallOff } from "./paket";

const route = getRouteApi("/desk/pakete/$id");

/** A Paket's own events, said in German. */
function timeline(t: T, events: readonly Schemas["Event"][]): TimelineEntry[] {
  return events.flatMap((event) => {
    const reason = (event.data.reason as Schemas["Reason"] | undefined)?.label;
    const label =
      event.type === "de.fieldlink.paket.offered"
        ? t("pakete.events.offered")
        : event.type === "de.fieldlink.paket.taken"
          ? t("pakete.events.taken")
          : event.type === "de.fieldlink.paket.unplaced"
            ? reason
              ? t("pakete.events.unplaced", { reason })
              : t("pakete.events.unplacedPlain")
            : null;
    return label ? [{ id: event.id, at: event.time, label }] : [];
  });
}

/** One Paket: what it is, whether the firm may, and the one action when it may. */
export function PaketPage() {
  const t = useT();
  const { id } = route.useParams();
  const { data: paket } = useSuspenseQuery(paketQuery(id));
  const events = useQuery(paketEventsQuery(id));
  const callOff = useCallOff();
  const queryClient = useQueryClient();
  const [resending, setResending] = useState(false);
  const [resent, setResent] = useState<string>();
  const resend = useMutation({
    mutationFn: () => call(api.POST("/api/v1/firms/{firm}/link", { params: { path: { firm: paket.firm } }, body: {} })),
    onSuccess: (sent) => {
      const sentence = t("pakete.resent", { date: formatDate(sent.expires_at) });
      setResending(false);
      setResent(sentence);
      announce(sentence);
      focusOn("paket-resent");
      return queryClient.invalidateQueries({ queryKey: inboxQuery.queryKey });
    },
  });

  const callable = paket.state === "proposed" || paket.state === "unplaced";
  const allowed = paket.eligibility?.eligible !== false;
  const offeredAt = events.data?.findLast((event) => event.type === "de.fieldlink.paket.offered")?.time;
  const standing = paketStanding(t, paket, offeredAt);
  const entries = timeline(t, events.data ?? []);

  return (
    <Page
      title={`${paket.firm_name}\u00a0· ${paket.count}\u00a0${paket.job_type_name}`}
      lead={[formatPostcodes(paket.postcodes), t("pakete.due", { date: formatDate(paket.last_due) })].filter(Boolean).join(" · ")}
    >
      <div className="row mb-5" id="paket-state" tabIndex={-1}>
        <Status kind={PAKET_SHAPE[paket.state]}>{t(`status.paket.${paket.state}`)}</Status>
        {standing ? <span className="soft num">{standing}</span> : null}
      </div>
      {paket.note ? <p className="notice mb-5">{t("pakete.note", { note: paket.note })}</p> : null}

      <div className="two">
        <div className="stack gap-5">
          {paket.streets.length > 0 ? <section className="card pad" aria-labelledby="paket-streets">
            <h2 id="paket-streets" className="row justify-between mt-0 mb-2">
              {t("pakete.streets")}
              <span className="faint num">{t("pakete.streetCount", { count: paket.streets.length })}</span>
            </h2>
            <ul className="streets">
              {paket.streets.map((street) => (
                <li key={`${street.postcode}-${street.street}`}>
                  <span className="plz">{street.postcode}</span>
                  <span>{street.street}</span>
                  <span className="n">{street.count}</span>
                </li>
              ))}
            </ul>
          </section> : null}
          <section className="card pad" aria-labelledby="paket-prices">
            <h2 id="paket-prices" className="mt-0 mb-3">
              {t("pakete.prices")}
            </h2>
            <dl className="prices">
              {paket.prices.map((price) => (
                <div key={price.item} className="contents">
                  <dt>{formatMoney(price.amount)}</dt>
                  <dd>{price.label}</dd>
                </div>
              ))}
            </dl>
            <p className="mt-3 mb-0">{paket.payment_term}</p>
          </section>
          <p className="faint m-0">
            <Link to="/desk/auftraege" search={{ paket: paket.id }}>
              {t("pakete.jobs")}
            </Link>
            {` · ${t("pakete.versions", { catalog: paket.catalog_version, framework: paket.framework_version })}`}
          </p>
        </div>

        <div className="stack gap-5 aside">
          <Answer title={t("eligibility.firm")} eligibility={paket.eligibility} />
          {callable ? (
            <div className="stack gap-2">
              {allowed ? (
                <Button
                  variant="primary"
                  isPending={callOff.isPending}
                  onPress={() =>
                    callOff.mutate(paket.id, {
                      onSuccess: (next) => {
                        announce(t("pakete.announceCalledOff", { due: formatDate(lastDay(next.answer_due ?? "")) }));
                        focusOn("paket-state");
                      },
                    })
                  }
                >
                  {t(paket.state === "unplaced" ? "pakete.callOffAgain" : "pakete.callOff")}
                </Button>
              ) : (
                <p className="soft m-0">{t("pakete.notAllowed")}</p>
              )}
              {callOff.error ? (
                <p className="field-error m-0" role="alert">
                  {problemLine(t, callOff.error)}
                </p>
              ) : null}
            </div>
          ) : null}
          {paket.state === "taken" ? (
            <div className="stack gap-2">
              <Button onPress={() => setResending(true)}>{t("pakete.resend")}</Button>
              {resent ? (
                <p className="soft m-0" id="paket-resent" tabIndex={-1}>
                  {resent}
                </p>
              ) : null}
            </div>
          ) : null}
          <section className="card pad" aria-labelledby="paket-timeline">
            <h2 id="paket-timeline" className="mt-0 mb-3">
              {t("pakete.timeline")}
            </h2>
            {entries.length > 0 ? <Timeline entries={entries} /> : <p className="soft m-0">{events.isPending ? t("app.loading") : t("pakete.noTimeline")}</p>}
          </section>
        </div>
      </div>
      <Sheet title={t("pakete.resendTitle")} role="alertdialog" isOpen={resending} onOpenChange={setResending}>
        <p>{t("pakete.resendConsequence", { firm: paket.firm_name })}</p>
        {resend.error ? (
          <p className="field-error" role="alert">
            {problemLine(t, resend.error)}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button variant="primary" isPending={resend.isPending} onPress={() => resend.mutate()}>
            {t("pakete.resendConfirm")}
          </Button>
          <Button variant="quiet" onPress={() => setResending(false)}>
            {t("app.back")}
          </Button>
        </div>
      </Sheet>
    </Page>
  );
}
