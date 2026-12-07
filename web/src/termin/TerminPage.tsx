import { useCallback, useEffect, useState } from "react";
import { call, open as api, type Schemas } from "../api/lite";
import { ApiProblem, problemSentence } from "../api/problem";
import { Button } from "../lite/Button";
import { Announcer } from "../ui/announce";
import { useT, type Anrede } from "./i18n";
import { Termin } from "./Termin";

type Read = { household?: Schemas["Household"]; error?: unknown };

/** The household's page behind the link from its letter: no shell, no account, no name. */
export function TerminPage() {
  const [read, setRead] = useState<Read>({});
  const t = useT((read.household?.anrede as Anrede | undefined) ?? "sie");
  // The address is `/t/{key}`; the key is sent as it stands in it.
  const key = location.pathname.split("/")[2] ?? "";
  const load = useCallback(() => {
    call(api.GET("/api/v1/household/{key}", { params: { path: { key } } })).then(
      (household) => setRead({ household }),
      (error: unknown) => setRead((before) => ({ ...before, error })),
    );
  }, [key]);
  useEffect(load, [load]);
  const gone = read.error instanceof ApiProblem && read.error.status === 404;

  useEffect(() => {
    if (gone) document.title = t("termin.gone");
  }, [gone, t]);

  return (
    <>
      <a className="skip" href="#content">
        {t("app.skip")}
      </a>
      <main id="content" className="termin" tabIndex={-1}>
        {gone ? (
          <div className="termin-body gone">
            <h1>{t("termin.gone")}</h1>
            <p>{t("termin.goneLead")}</p>
          </div>
        ) : read.household ? (
          <Termin linkKey={key} household={read.household} onChange={(household) => setRead({ household })} />
        ) : read.error ? (
          <div className="termin-body" role="alert">
            <h1>{t("termin.failure")}</h1>
            <p>{problemSentence(read.error, { offline: t("termin.offline"), unknown: t("termin.offline") })}</p>
            <Button
              onClick={() => {
                setRead({});
                load();
              }}
            >
              {t("termin.retry")}
            </Button>
          </div>
        ) : (
          <div className="termin-body stack gap-4" aria-busy="true" aria-label={t("app.loading")}>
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
