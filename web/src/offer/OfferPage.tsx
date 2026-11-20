import { useCallback, useEffect, useState } from "react";
import { call, open as api, type Schemas } from "../api/lite";
import { ApiProblem, problemSentence } from "../api/problem";
import { DevSlot } from "../lite/DevSlot";
import { Failure } from "../lite/Failure";
import { Announcer } from "../ui/announce";
import { useT } from "./i18n";
import { Offer } from "./Offer";

type Read = { offer?: Schemas["Offer"]; error?: unknown };

/** The firm's page behind the link of its e-mail: no shell, no navigation, no account. */
export function OfferPage() {
  const t = useT();
  // The address is `/a/{key}`; the key is sent as it stands in it.
  const key = location.pathname.split("/")[2] ?? "";
  const [read, setRead] = useState<Read>({});
  const load = useCallback(() => {
    call(api.GET("/api/v1/offers/{key}", { params: { path: { key } } })).then(
      (offer) => setRead({ offer }),
      // What was read before stays on the screen.
      (error: unknown) => setRead((before) => ({ ...before, error })),
    );
  }, [key]);
  useEffect(load, [load]);
  const gone = read.error instanceof ApiProblem && read.error.status === 404;

  useEffect(() => {
    if (gone) document.title = t("offer.document");
  }, [gone, t]);

  return (
    <>
      <DevSlot role="firm" />
      <a className="skip" href="#content">
        {t("app.skip")}
      </a>
      <main id="content" className="offer" tabIndex={-1}>
        {gone ? (
          <h1 className="gone" tabIndex={-1}>
            {t("offer.gone")}
          </h1>
        ) : read.offer ? (
          <Offer offerKey={key} offer={read.offer} onChange={(offer) => setRead({ offer })} onStale={load} />
        ) : read.error ? (
          <div className="offer-body">
            <Failure
              title={t("error.title")}
              text={problemSentence(read.error, { offline: t("error.offline"), unknown: t("error.unknown") })}
              retry={t("error.retry")}
              onRetry={() => {
                setRead({});
                load();
              }}
            />
          </div>
        ) : (
          <div className="offer-body stack gap-4" aria-busy="true" aria-label={t("app.loading")}>
            <span className="skeleton" />
            <span className="skeleton" />
            <span className="skeleton" />
          </div>
        )}
      </main>
      <Announcer />
    </>
  );
}
