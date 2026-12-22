import { useCallback, useEffect, useState } from "react";
import type { Schemas } from "../api/lite";
import {
  formatDate,
  formatMoney,
  formatPostcodes,
  formatWeekday,
  lastDay,
} from "../i18n/format";
import { Button } from "../lite/Button";
import { announce, focusOn } from "../ui/announce";
import { Brand } from "../ui/Brand";
import { Icon } from "../ui/Icon";
import { useT } from "./i18n";
import type * as LaterModule from "./later";

type OfferData = Schemas["Offer"];
export type AnswerSheet = "take" | "decline" | null;
type Later = typeof LaterModule;
/** How many streets show before „Alle … Straßen zeigen". */
const FIRST_STREETS = 4;

/**
 * The two confirmations and the list of a taken Paket's jobs. They are no part of
 * the first screen, so their script arrives after it; a tap that comes first waits
 * for it, and asks again if it failed.
 */
function useLater(wanted: boolean, onFail: () => void) {
  const [later, setLater] = useState<Later | null>(null);
  const [failed, setFailed] = useState(false);
  const [tries, setTries] = useState(0);
  useEffect(() => {
    let live = true;
    import("./later").then(
      (module) => {
        if (!live) return;
        setFailed(false);
        setLater(module);
      },
      () => {
        // Only a tap that is waiting needs to hear it; the quiet first try may fail unseen.
        if (live && tries > 0) {
          setFailed(true);
          onFail();
        }
      },
    );
    return () => {
      live = false;
    };
  }, [tries, onFail]);
  useEffect(() => {
    if (wanted && !later) setTries((count) => count + 1);
  }, [wanted, later]);
  return { later, failed };
}

/** An offer in whatever state it is: open with its two answers, taken with its addresses, or closed. */
export function Offer({ offerKey, offer, onChange, onStale }: { offerKey: string; offer: OfferData; onChange: (offer: OfferData) => void; onStale: () => void }) {
  const t = useT();
  const { package: pkg } = offer;
  const [sheet, setSheet] = useState<AnswerSheet>(null);
  const [allStreets, setAllStreets] = useState(false);
  const { later, failed } = useLater(
    sheet !== null,
    useCallback(() => setSheet(null), []),
  );
  const answered = useCallback(
    (next: OfferData) => {
      onChange(next);
      setSheet(null);
      announce(t(next.state === "taken" ? "offer.takenAt" : "offer.declinedAt", { date: formatWeekday(next.answered_at ?? "") }));
      focusOn("offer-outcome");
    },
    [t, onChange],
  );

  const title = t("offer.title", { count: pkg.count, type: pkg.job_type_name });
  const due = formatDate(pkg.last_due);
  useEffect(() => {
    document.title = `${title} · ${offer.auftraggeber.name}`;
  }, [title, offer.auftraggeber.name]);

  const streets = allStreets
    ? pkg.streets
    : pkg.streets.slice(0, FIRST_STREETS);

  return (
    <>
      <div className="offer-body">
        <p className="from-name">
          <Brand />
          {offer.auftraggeber.name}
        </p>
        <h1 tabIndex={-1}>{title}</h1>
        <p className="sub">{pkg.postcodes.length ? t("offer.sub", { postcodes: formatPostcodes(pkg.postcodes), due }) : t("offer.dueBy", { date: due })}</p>

        {offer.state === "taken" ? (
          <p className="outcome yes" id="offer-outcome" tabIndex={-1}>
            <Icon name="check" className="icon" />
            {t("offer.takenAt", { date: formatWeekday(offer.answered_at ?? "") })}
          </p>
        ) : offer.state === "unplaced" ? (
          <>
            <p className="outcome info" id="offer-outcome" tabIndex={-1}>
              <Icon name="info" className="icon" />
              {offer.reason?.code === "no-answer" || !offer.answered_at
                ? t("offer.expired", { date: formatDate(lastDay(offer.answer_due)) })
                : t("offer.declinedAt", { date: formatWeekday(offer.answered_at) })}
            </p>
            <p className="soft">
              {offer.reason && offer.reason.code !== "no-answer" ? `${t("offer.declinedReason", { reason: offer.reason.label })} ` : null}
              {t("offer.closed")}
            </p>
          </>
        ) : null}

        {offer.state !== "unplaced" ? (
          <section className="part" aria-label={t("offer.prices")}>
            <dl className="prices">
              {pkg.prices.map((price) => (
                <div key={price.item} className="contents">
                  <dt>{formatMoney(price.amount)}</dt>
                  <dd>{price.label}</dd>
                </div>
              ))}
            </dl>
            {/* The framework's sentence, „Zahlung 14 Tage nach der Wochenabrechnung", as it comes. */}
            <p className="term">{pkg.payment_term}</p>
          </section>
        ) : null}

        {offer.state === "offered" ? (
          <>
            {streets.length > 0 ? <section className="part" aria-labelledby="offer-where">
              <h2 id="offer-where">{t("offer.where")}</h2>
              <ul className="streets" id="offer-streets" tabIndex={-1}>
                {streets.map((street) => (
                  <li key={`${street.postcode}-${street.street}`}>
                    <span className="plz">{street.postcode}</span>
                    <span>{street.street}</span>
                    <span className="n">{street.count}</span>
                  </li>
                ))}
              </ul>
              {!allStreets && pkg.streets.length > FIRST_STREETS ? (
                <Button
                  variant="quiet"
                  className="mt-1 -ml-3"
                  onClick={() => {
                    setAllStreets(true);
                    focusOn("offer-streets");
                  }}
                >
                  {t("offer.allStreets", { count: pkg.streets.length })}
                </Button>
              ) : null}
            </section> : null}

            <div className="decline">
              <Button variant="quiet" onClick={() => setSheet("decline")}>
                {t("offer.cannot")}
              </Button>
            </div>
          </>
        ) : null}

        {offer.state === "taken" && offer.jobs ? (
          <>
            {pkg.streets.length > 0 ? <p className="soft mt-5 mb-0">{t("offer.takenLead")}</p> : null}
            {later ? <later.TakenJobs jobs={offer.jobs} /> : null}
          </>
        ) : null}
      </div>

      {offer.state === "offered" ? (
        <div className="decide">
          <p className="deadline">{t("offer.answerBy", { date: formatWeekday(lastDay(offer.answer_due)) })}</p>
          <Button variant="primary" large onClick={() => setSheet("take")}>
            {t("offer.take")}
          </Button>
          {failed ? (
            <p className="field-error mt-2 mb-0" role="alert">
              {t("error.offline")}
            </p>
  
      ) : null}
      </div>
      ) : null}

      {later ? <later.Answers offerKey={offerKey} offer={offer} sheet={sheet} onClose={() => setSheet(null)} onDone={answered} onStale={onStale} /> : null}
    </>
  );
}
