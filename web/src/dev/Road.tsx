import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useRouter } from "@tanstack/react-router";
import { useEffect, useState, type MouseEvent } from "react";
import { api, call, idempotencyKey } from "../api/client";
import type { PlayReport } from "../api/contract";
import { createLinkClient, linkKey } from "../api/link";
import { ApiProblem } from "../api/problem";
import { clockQuery, mailListQuery, mailQuery, packageQuery, resultQuery, sinkQuery } from "../api/queries";
import { sampleList, useUpload } from "../desk/import/FileStep";
import { totals } from "../desk/import/sentences";
import { useCallOff } from "../desk/packages/package";
import { filtersOf } from "../desk/subscriptions/filters";
import { useT, type MessageKey } from "../i18n";
import { DOCS_SITE } from "../ui/record/RecordPage";
import { formatDate, lastDay } from "../i18n/format";
import { announce, focusOn } from "../ui/announce";
import { Button } from "../ui/Button";
import { Icon } from "../ui/Icon";
import { Page } from "../ui/Page";
import { problemLine } from "../ui/states";
import { Status } from "../ui/Status";
import { devKey } from "./DevBar";
import { commands, setRoad, useRoad } from "./steps";

type StepId = "check" | "import" | "callOff" | "mail" | "take" | "back" | "subscribe" | "assign" | "visit" | "result" | "accept" | "seal" | "record";
const STEPS: readonly StepId[] = ["check", "import", "callOff", "mail", "take", "back", "subscribe", "assign", "visit", "result", "accept", "seal", "record"];
/** Steps whose button stays after they are done: each leads somewhere worth going again. */
const AGAIN: readonly StepId[] = ["mail", "back", "visit", "record"];
/** The heading and the button of the steps after the result. */
const LATER: Partial<Record<StepId, { heading: MessageKey; button: MessageKey }>> = {
  accept: { heading: "roadMoney.accept", button: "roadMoney.acceptButton" },
  seal: { heading: "roadMoney.seal", button: "roadMoney.sealButton" },
  record: { heading: "roadMoney.record", button: "roadMoney.recordButton" },
};
/** The sentences a step of the play route reported. */
const said = (report: PlayReport, step: string) => report.steps.filter((entry) => entry.step === step || entry.step === "already").flatMap((entry) => entry.sentences);
const STREET = { postcode: "48143", street: "Hauptstraße" };
/** The calendar day of an instant in Europe/Berlin, as the service states days. */
const berlinDay = (instant: string) => new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(new Date(instant));

/** The start page of development mode: the whole road, a button a step. */
export function Road() {
  const t = useT();
  const router = useRouter();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const road = useRoad();
  const upload = useUpload();
  const callOff = useCallOff();

  // The Paket tells whether the firm has answered, and whether the service was emptied behind this page.
  const pkg = useQuery({ ...packageQuery(road.imported?.package ?? ""), enabled: Boolean(road.imported), staleTime: 0 });
  const emptied = pkg.error instanceof ApiProblem && pkg.error.status === 404;
  const taken = pkg.data?.state === "taken";
  // The secret of the test subscription, for as long as this page stays open.
  const [secret, setSecret] = useState<string>();
  const clock = useQuery(clockQuery);
  // The Monteur works in another document: whether a job of the road is submitted is read from the service.
  const submitted = useQuery({
    queryKey: ["dev", "submitted", road.imported?.package],
    queryFn: async () => (await call(api.GET("/api/v1/jobs", { params: { query: { state: "submitted", ...(road.imported ? { package: road.imported.package } : {}), limit: 1 } } }))).items[0] ?? null,
    enabled: Boolean(road.assigned),
    staleTime: 0,
  });
  const received = useQuery({ ...sinkQuery, enabled: Boolean(road.submitted), staleTime: 0, select: (data) => data.items.find((message) => message.type === "de.fieldlink.job.submitted") });
  const resultDocument = useQuery({ ...resultQuery(road.submitted?.job ?? ""), enabled: Boolean(road.result && road.submitted) });
  const submittedJob = submitted.data;
  useEffect(() => {
    if (emptied) setRoad({});
    else if (taken && !road.taken) setRoad({ ...road, taken: true });
    else if (submittedJob && !road.submitted) setRoad({ ...road, submitted: { job: submittedJob.id, reference: submittedJob.reference } });
  }, [emptied, taken, road, submittedJob]);

  const run = useMutation({
    mutationFn: async (step: StepId) => {
      if (step === "check") {
        const view = await upload.mutateAsync(await sampleList());
        const result = await call(api.POST("/api/v1/arrivals/{id}/check", { params: { path: { id: view.id } } }));
        const { ready, total } = totals(result.summary);
        setRoad({ arrival: view.id, check: { ready, total, refused: result.summary.refused } });
      } else if (step === "import" && road.arrival) {
        const result = await call(api.POST("/api/v1/arrivals/{id}/commit", { params: { path: { id: road.arrival }, header: idempotencyKey() } }));
        queryClient.setQueryData(["arrivals", road.arrival, "result"], result);
        setRoad({ ...road, imported: { created: result.summary.created, packages: result.packages?.length ?? 0, package: result.packages?.[0]?.id ?? "" } });
      } else if (step === "callOff" && road.imported) {
        const called = await callOff.mutateAsync(road.imported.package);
        setRoad({ ...road, calledOff: { due: called.answer_due ?? "" } });
      } else if (step === "mail") {
        const newest = (await queryClient.fetchQuery({ ...mailListQuery, staleTime: 0 })).items[0];
        if (!newest) return;
        const mail = await queryClient.fetchQuery(mailQuery(newest.id));
        const link = mail.links[0];
        setRoad({ ...road, mail: { subject: mail.subject, offerPath: link ? new URL(link).pathname : "" } });
        return void navigate({ to: "/dev/mail", search: { id: newest.id } });
      } else if (step === "take" && road.mail) {
        // The offer is a document of its own.
        return location.assign(road.mail.offerPath);
      } else if (step === "back" && road.imported) {
        setRoad({ ...road, back: { count: pkg.data?.count ?? 0 } });
        return void navigate({ to: "/desk/pakete/$id", params: { id: road.imported.package } });
      } else if (step === "subscribe") {
        const made = await call(
          api.POST("/api/v1/subscriptions", {
            body: { name: "Testempfänger", url: `${location.origin}/api/v1/dev/sink`, filters: filtersOf(["job", "visit"]) },
          }),
        );
        setSecret(made.secret);
        const ping = await call(api.POST("/api/v1/subscriptions/{id}/ping", { params: { path: { id: made.subscription.id } }, body: {} }));
        setRoad({ ...road, subscription: { id: made.subscription.id, delivered: ping.delivered, status: ping.status ?? null, error: ping.error?.label ?? null } });
      } else if (step === "assign") {
        // As the firm's office would: with a link key of its own, never with the coordinator's token.
        const key = await devKey("firm");
        localStorage.setItem("fieldlink.firm", key);
        const firm = createLinkClient("firm", () => undefined);
        const link = await call(firm.POST("/api/v1/firm/people/{person}/link", { params: { path: { person: "jonas-keller" } }, body: {} }));
        const today = berlinDay((await queryClient.fetchQuery({ ...clockQuery, staleTime: 0 })).now);
        const assigned = await call(firm.POST("/api/v1/firm/assignments", { body: { person: link.person, day: today, jobs: null, street: STREET } }));
        setRoad({ ...road, assigned: { count: assigned.assigned, name: assigned.name } });
      } else if (step === "visit") {
        return void navigate({ to: "/dev/einsatz" });
      } else if (step === "result") {
        const message = (await queryClient.fetchQuery({ ...sinkQuery, staleTime: 0 })).items.find((candidate) => candidate.type === "de.fieldlink.job.submitted");
        if (!message) return;
        setRoad({ ...road, result: { type: message.type, subject: message.subject ?? "" } });
      } else if (step === "accept" || step === "seal") {
        const until = step === "accept" ? "accepted" : "sealed";
        const report = await call(api.POST("/api/v1/dev/play", { body: { until } }));
        setRoad(step === "accept" ? { ...road, accepted: { sentences: said(report, until) } } : { ...road, sealed: { sentences: said(report, until), statement: report.statement_id, job: report.job_id } });
      } else if (step === "record") {
        const job = road.sealed?.job ?? road.submitted?.job;
        if (!job) return;
        setRoad({ ...road, record: { job } });
        return void navigate({ to: "/desk/auftraege/$id/akte", params: { id: job } });
      }
      await queryClient.invalidateQueries();
      focusOn(`road-${step}`);
    },
  });

  // The firm's statement opens with the firm's link, as the firm's office would open it.
  const asFirm = async (event: MouseEvent<HTMLAnchorElement>, statement: string) => {
    event.preventDefault();
    if (!linkKey("firm")) localStorage.setItem("fieldlink.firm", await devKey("firm"));
    void navigate({ to: "/f/abrechnung/$id", params: { id: statement } });
  };

  const restart = useMutation({
    mutationFn: () => call(api.POST("/api/v1/dev/reset")).catch((error: unknown) => (error instanceof ApiProblem ? Promise.reject(error) : undefined)),
    onSuccess: async () => {
      setRoad({});
      queryClient.clear();
      await router.invalidate();
      announce(t("dev.restarted"));
      focusOn("road-check");
    },
  });

  const results: Record<StepId, string | null> = {
    check: road.check ? t("dev.results.check", { ready: road.check.ready, count: road.check.total, refused: road.check.refused }) : null,
    import: road.imported ? t("dev.results.import", { created: road.imported.created, count: road.imported.packages }) : null,
    callOff: road.calledOff ? t("dev.results.callOff", { due: formatDate(lastDay(road.calledOff.due)) }) : null,
    mail: road.mail ? t("dev.results.mail", { subject: road.mail.subject }) : null,
    take: road.taken ? t("dev.results.take") : null,
    back: road.back ? t("dev.results.back", { count: road.back.count }) : null,
    subscribe: road.subscription
      ? road.subscription.delivered
        ? t("dev.results.subscribe", { status: road.subscription.status ?? 0 })
        : t("dev.results.subscribeFailed", { error: road.subscription.error ?? "" })
      : null,
    assign: road.assigned ? t("dev.results.assign", { count: road.assigned.count, name: road.assigned.name }) : null,
    visit: road.submitted ? t("dev.results.visit", { reference: road.submitted.reference }) : null,
    result: road.result ? t("dev.results.result", { type: road.result.type, subject: road.result.subject }) : null,
    accept: road.accepted ? road.accepted.sentences.join(" ") : null,
    seal: road.sealed ? road.sealed.sentences.join(" ") : null,
    record: road.record ? t("roadMoney.recordLine") : null,
  };
  const next = STEPS.find((step) => !results[step]);
  const lines = commands(location.origin, road, road.mail?.offerPath.split("/").pop(), clock.data ? berlinDay(clock.data.now) : undefined);

  return (
    <Page
      title={t("dev.title")}
      lead={t("dev.lead")}
      actions={
        <Button isPending={restart.isPending} onPress={() => restart.mutate()}>
          {t("dev.restart")}
        </Button>
      }
    >
      {run.error ? (
        <p className="notice critical mb-4" role="alert">
          {problemLine(t, run.error)}
        </p>
      ) : null}
      <ol className="road card">
        {STEPS.map((step) => {
          const result = results[step];
          const reachable = Boolean(result) || step === next;
          // The firm answers on its own page; the step is open again until it has.
          const again = step === "take" && Boolean(road.mail) && !road.taken;
          return (
            <li key={step} {...(result ? { "data-done": "" } : {})}>
              <span className="n" aria-hidden="true">
                {result ? <Icon name="check" className="icon" /> : null}
              </span>
              <div className="body">
                <div className="head">
                  <h2 id={`road-${step}`} tabIndex={-1}>
                    {t(LATER[step]?.heading ?? (`dev.steps.${step}` as MessageKey))}
                    {result ? <span className="sr-only">{` – ${t("dev.done")}`}</span> : null}
                  </h2>
                  {!result || again || AGAIN.includes(step) ? (
                    <Button
                      variant={step === next ? "primary" : "default"}
                      isDisabled={!reachable || (run.isPending && run.variables !== step)}
                      isPending={run.isPending && run.variables === step}
                      onPress={() => run.mutate(step)}
                    >
                      {t(LATER[step]?.button ?? (`dev.steps.${step}` as MessageKey))}
                    </Button>
                  ) : null}
                </div>
                {step === "visit" && reachable && !result ? (
                  <>
                    <p className="soft">{t("dev.visitHint")}</p>
                    <p className="soft">{t("dev.visitWaiting")}</p>
                  </>
                ) : null}
                {step === "result" && step === next && road.submitted && !received.data ? <p className="soft">{t("dev.resultWaiting")}</p> : null}
                {result ? (
                  <>
                    {step === "accept" || step === "seal" ? (
                      <ul className="plain soft">
                        {(step === "accept" ? road.accepted?.sentences : road.sealed?.sentences)?.map((sentence) => <li key={sentence}>{sentence}</li>)}
                      </ul>
                    ) : (
                      <p className="soft">{result}</p>
                    )}
                    {step === "seal" && road.sealed?.statement ? (
                      <p className="row">
                        <Link to="/desk/abrechnung/$id" params={{ id: road.sealed.statement }}>
                          {t("roadMoney.asCoordinator")}
                        </Link>
                        <a href={`/f/abrechnung/${encodeURIComponent(road.sealed.statement)}`} onClick={(event) => void asFirm(event, road.sealed?.statement ?? "")}>
                          {t("roadMoney.asFirm")}
                        </a>
                      </p>
                    ) : null}
                    {step === "record" ? (
                      <p>
                        <a href={`${DOCS_SITE}/pruefen/`}>{t("roadMoney.verifier")}</a>
                      </p>
                    ) : null}
                    {step === "subscribe" && secret ? (
                      <dl className="code">
                        <dt>{t("dev.secret")}</dt>
                        <dd>
                          <pre>{secret}</pre>
                        </dd>
                      </dl>
                    ) : null}
                    {step === "result" ? (
                      <>
                        <p className="row">
                          <Status kind={received.data?.signature_valid === false ? "critical" : "done"}>{t(received.data?.signature_valid === false ? "dev.signatureInvalid" : "dev.signatureValid")}</Status>
                          <Link to="/dev/empfaenger">{t("dev.toSink")}</Link>
                        </p>
                        {resultDocument.data ? (
                          <dl className="code">
                            <dt>{t("dev.resultDocument")}</dt>
                            <dd>
                              <pre className="result" tabIndex={0}>
                                {JSON.stringify(resultDocument.data, null, 2)}
                              </pre>
                            </dd>
                          </dl>
                        ) : null}
                      </>
                    ) : null}
                    <dl className="code">
                      <dt>{t("dev.curl")}</dt>
                      <dd>
                        <pre>{lines[step].curl.join("\n")}</pre>
                      </dd>
                      {lines[step].cli ? (
                        <>
                          <dt>{t("dev.cli")}</dt>
                          <dd>
                            <pre>{lines[step].cli}</pre>
                          </dd>
                        </>
                      ) : null}
                    </dl>
                  </>
                ) : null}
              </div>
            </li>
          );
        })}
      </ol>
    </Page>
  );
}
