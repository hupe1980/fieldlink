import { useInfiniteQuery, useMutation, useQuery, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { api, call, type Schemas } from "../../api/client";
import { deliveriesQuery, deliveryQuery, inboxQuery, subscriptionQuery, subscriptionsQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { formatDate, formatDateTime } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import type { StatusKind } from "../../ui/Status";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { EmptyState, ErrorState, problemLine } from "../../ui/states";
import { Status } from "../../ui/Status";
import { offerUndo } from "../../ui/undo";
import { SubscriptionState } from "./Abos";
import { areasOf, filtersLabel } from "./filters";
import { Rows, type RowColumn } from "./Rows";
import { SecretDialog } from "./SecretDialog";

const route = getRouteApi("/desk/abos/$id");
type Delivery = Schemas["Delivery"];
type State = Schemas["DeliveryState"];
const STATES: readonly State[] = ["delivered", "pending", "failed"];
const KIND: Record<State, StatusKind> = { delivered: "done", pending: "info", failed: "critical" };

/** What a receiver last said: its status, or why there was none. */
const answerOf = (status: number | null, error: Schemas["Label"] | null): string => error?.label ?? (status === null ? "" : String(status));

/** One delivery's tries, and the two ways to send again. */
function Tries({ id, delivery, onClose, onSent }: { id: string; delivery: string; onClose: () => void; onSent: (sentence: string) => void }) {
  const t = useT();
  const detail = useQuery(deliveryQuery(id, delivery));
  const [confirming, setConfirming] = useState(false);
  const redeliver = useMutation({
    mutationFn: () => call(api.POST("/api/v1/subscriptions/{id}/deliveries/{delivery_id}/redeliver", { params: { path: { id, delivery_id: delivery } }, body: {} })),
    onSuccess: () => onSent(t("abos.redelivered")),
  });
  // „Ab hier" includes this delivery's own event: the service sends what lies after the position before it.
  const replay = useMutation({
    mutationFn: (position: number) => call(api.POST("/api/v1/subscriptions/{id}/replay", { params: { path: { id } }, body: { after: position - 1 } })),
    onSuccess: (answer) => onSent(t("abos.replayed", { count: answer.enqueued })),
  });
  const data = detail.data;
  const error = redeliver.error ?? replay.error;
  // A test event is no stored event: there is nothing to send again.
  const again = data && data.kind !== "ping" && data.position !== null;

  return (
    <Sheet
      title={confirming ? t("abos.replayTitle") : data ? t("abos.triesOf", { date: formatDateTime(data.created_at) }) : t("abos.tries")}
      role={confirming ? "alertdialog" : "dialog"}
      isOpen
      onOpenChange={(open) => !open && onClose()}
    >
      {detail.error ? <ErrorState error={detail.error} onRetry={() => void detail.refetch()} /> : null}
      {data && confirming ? (
        <>
          <p>{t("abos.replayConsequence")}</p>
          {error ? (
            <p className="field-error" role="alert">
              {problemLine(t, error)}
            </p>
          ) : null}
          <div className="sheet-actions">
            <Button variant="primary" isPending={replay.isPending} onPress={() => replay.mutate(data.position ?? 1)}>
              {t("abos.redeliver")}
            </Button>
            <Button variant="quiet" onPress={() => setConfirming(false)}>
              {t("app.back")}
            </Button>
          </div>
        </>
      ) : data ? (
        <>
          <p className="soft">
            <span className="font-mono">{data.kind === "ping" ? t("abos.test") : data.type}</span>
            {data.subject ? ` · ${data.subject}` : null}
          </p>
          <div className="table-wrap">
            <table className="table stack" aria-label={t("abos.tries")}>
              <thead>
                <tr>
                  <th scope="col">{t("abos.tryColumns.number")}</th>
                  <th scope="col">{t("abos.tryColumns.time")}</th>
                  <th scope="col">{t("abos.tryColumns.answer")}</th>
                  <th scope="col">{t("abos.tryColumns.duration")}</th>
                  <th scope="col">{t("abos.tryColumns.error")}</th>
                </tr>
              </thead>
              <tbody>
                {data.tries.map((attempt) => (
                  <tr key={attempt.number}>
                    <th scope="row">
                      <span className="only-stacked">{`${t("abos.tryColumns.number")} `}</span>
                      {attempt.number}
                    </th>
                    <td data-label={t("abos.tryColumns.time")}>{formatDateTime(attempt.at)}</td>
                    <td data-label={t("abos.tryColumns.answer")}>{attempt.status ?? "–"}</td>
                    <td data-label={t("abos.tryColumns.duration")}>{t("abos.ms", { ms: attempt.duration_ms })}</td>
                    <td data-label={t("abos.tryColumns.error")}>{attempt.error?.label ?? ""}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {error ? (
            <p className="field-error" role="alert">
              {problemLine(t, error)}
            </p>
          ) : null}
          <div className="sheet-actions">
            {again ? (
              <>
                <Button variant="primary" isPending={redeliver.isPending} onPress={() => redeliver.mutate()}>
                  {t("abos.redeliver")}
                </Button>
                <Button onPress={() => setConfirming(true)}>{t("abos.replay")}</Button>
              </>
            ) : null}
            <Button variant="quiet" onPress={onClose}>
              {t("app.close")}
            </Button>
          </div>
        </>
      ) : !detail.error ? (
        <p className="soft">{t("app.loading")}</p>
      ) : null}
    </Sheet>
  );
}

/** One subscription: where it sends, how it stands, what to do with it, and its delivery log. */
export function Abo() {
  const t = useT();
  const { id } = route.useParams();
  const search = route.useSearch();
  const navigate = useNavigate({ from: "/desk/abos/$id" });
  const queryClient = useQueryClient();
  const { data: subscription } = useSuspenseQuery(subscriptionQuery(id));
  const log = useInfiniteQuery(deliveriesQuery(id, search.state));
  const [result, setResult] = useState<string>();
  const [confirm, setConfirm] = useState<"renew" | null>(null);
  const [secret, setSecret] = useState<string | null>(null);
  const [renewing, setRenewing] = useState(false);
  const [renewError, setRenewError] = useState<unknown>();

  const say = (sentence: string) => {
    setResult(sentence);
    announce(sentence);
    focusOn("abo-result");
  };
  const refresh = () => Promise.all([queryClient.invalidateQueries({ queryKey: ["subscriptions"] }), queryClient.invalidateQueries({ queryKey: inboxQuery.queryKey })]);
  const path = { params: { path: { id } }, body: {} };

  const ping = useMutation({
    mutationFn: () => call(api.POST("/api/v1/subscriptions/{id}/ping", path)),
    onSuccess: (answer) => {
      say(answer.delivered ? t("abos.pingOk", { status: answer.status ?? 0, ms: answer.duration_ms }) : t("abos.pingFailed", { error: answer.error?.label ?? String(answer.status ?? "") }));
      return refresh();
    },
  });
  const setState = (state: "paused" | "active") =>
    call(state === "paused" ? api.POST("/api/v1/subscriptions/{id}/pause", path) : api.POST("/api/v1/subscriptions/{id}/resume", path)).then((next) => {
      queryClient.setQueryData(subscriptionQuery(id).queryKey, next);
      return refresh().then(() => next);
    });
  // Pausing and resuming undo each other: „Rückgängig" calls the other at once.
  const toggle = useMutation({
    mutationFn: () => setState(subscription.state === "active" ? "paused" : "active"),
    onSuccess: (next) => {
      setResult(undefined);
      offerUndo({ text: t(next.state === "paused" ? "abos.paused" : "abos.resumed"), undo: () => void setState(next.state === "paused" ? "active" : "paused") });
    },
  });
  // Removing has no inverse: the subscription leaves the screen at once and the request waits for the undo window.
  const remove = async () => {
    const name = subscription.name;
    offerUndo({
      text: t("abos.removed", { name }),
      hides: id,
      undo: () => undefined,
      commit: (keepalive) =>
        call(api.DELETE("/api/v1/subscriptions/{id}", { params: { path: { id } }, keepalive })).then(() => {
          queryClient.removeQueries({ queryKey: ["subscriptions", id] });
          void queryClient.invalidateQueries({ queryKey: inboxQuery.queryKey });
          // Hidden until the list no longer holds it, so it does not flash back.
          return queryClient.invalidateQueries({ queryKey: subscriptionsQuery.queryKey });
        }),
      failed: (error) => t("undo.failed", { sentence: problemLine(t, error) }),
    });
    await navigate({ to: "/desk/abos" });
  };

  // Plain state, no mutation: the answer holds the secret and must not rest in any cache.
  async function renew() {
    setRenewing(true);
    setRenewError(undefined);
    try {
      const answer = await call(api.POST("/api/v1/subscriptions/{id}/secret", path));
      queryClient.setQueryData(subscriptionQuery(id).queryKey, answer.subscription);
      setConfirm(null);
      setSecret(answer.secret);
    } catch (error) {
      setRenewError(error);
    } finally {
      setRenewing(false);
    }
  }

  const deliveries = log.data?.pages.flatMap((page) => page.items) ?? [];
  const href = (delivery?: string) => {
    const query = new URLSearchParams({ ...(search.state ? { state: search.state } : {}), ...(delivery ? { zustellung: delivery } : {}) }).toString();
    return `/desk/abos/${id}${query ? `?${query}` : ""}`;
  };
  const columns: RowColumn<Delivery>[] = [
    { id: "time", header: t("abos.logColumns.time"), cell: (row) => formatDateTime(row.created_at) },
    { id: "type", header: t("abos.logColumns.type"), names: true, cell: (row) => <span className="mono">{row.kind === "ping" ? t("abos.test") : row.type.replace("de.fieldlink.", "")}</span> },
    { id: "subject", header: t("abos.logColumns.subject"), cell: (row) => row.subject ?? "" },
    { id: "state", header: t("abos.logColumns.state"), names: true, cell: (row) => <Status kind={KIND[row.state]}>{t(`abos.delivery.${row.state}`)}</Status> },
    { id: "attempts", header: t("abos.logColumns.attempts"), cell: (row) => row.attempts },
    { id: "next", header: t("abos.logColumns.next"), cell: (row) => (row.next_attempt_at && row.state === "pending" ? formatDateTime(row.next_attempt_at) : "") },
    { id: "last", header: t("abos.logColumns.last"), cell: (row) => answerOf(row.last_status, row.last_error) },
  ];
  const error = ping.error ?? toggle.error;

  return (
    <Page title={subscription.name}>
      <div className="row mb-5">
        <SubscriptionState subscription={subscription} />
        {subscription.paused ? <span className="soft num">{t("abos.pausedSince", { date: formatDate(subscription.paused.at), reason: subscription.paused.reason.label })}</span> : null}
        <Link to="/desk/abos" className="faint">
          {t("abos.all")}
        </Link>
      </div>

      <div className="two">
        <section className="card pad" aria-label={t("jobs.facts")}>
          <dl className="facts one">
            <div>
              <dt>{t("abos.address")}</dt>
              <dd className="font-mono break-all">{subscription.url}</dd>
            </div>
            <div>
              <dt>{t("abos.filters")}</dt>
              <dd>
                {filtersLabel(t, subscription.filters)}
                {areasOf(subscription.filters) ? null : <pre className="font-mono text-callout mt-2 mb-0 whitespace-pre-wrap break-all">{JSON.stringify(subscription.filters, null, 2)}</pre>}
              </dd>
            </div>
            {subscription.previous_secret_until ? (
              <div>
                <dt>{t("abos.secret")}</dt>
                <dd>{t("abos.previousSecret", { date: formatDateTime(subscription.previous_secret_until) })}</dd>
              </div>
            ) : null}
          </dl>
        </section>
        <section className="stack gap-3 aside" aria-label={t("abos.actions")}>
          <div className="row">
            <Button variant="primary" isPending={ping.isPending} onPress={() => ping.mutate()}>
              {t("abos.ping")}
            </Button>
            <Button isPending={toggle.isPending} onPress={() => toggle.mutate()}>
              {t(subscription.state === "active" ? "abos.pause" : "abos.resume")}
            </Button>
            <Button onPress={() => setConfirm("renew")}>{t("abos.renew")}</Button>
            <Button variant="quiet" onPress={() => void remove()}>
              {t("abos.remove")}
            </Button>
          </div>
          {result ? (
            <p className="notice" id="abo-result" tabIndex={-1}>
              {result}
            </p>
          ) : null}
          {error ? (
            <p className="field-error m-0" role="alert">
              {problemLine(t, error)}
            </p>
          ) : null}
        </section>
      </div>

      <section className="section" aria-labelledby="abo-log">
        <h2 id="abo-log">{t("abos.log")}</h2>
        <ToggleButtonGroup
          aria-label={t("abos.logFilters")}
          className="chips mb-4"
          selectionMode="single"
          selectedKeys={search.state ? [search.state] : []}
          onSelectionChange={(selected) => void navigate({ search: { state: STATES.find((state) => selected.has(state)) }, replace: true })}
        >
          {STATES.map((state) => (
            <ToggleButton key={state} id={state} className="chip">
              {t(`abos.delivery.${state}`)}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
        {log.error ? (
          <ErrorState error={log.error} onRetry={() => void log.refetch()} />
        ) : log.isPending ? (
          <p className="soft">{t("app.loading")}</p>
        ) : deliveries.length === 0 ? (
          <EmptyState title={t(search.state ? "abos.logNone" : "abos.logEmpty")} />
        ) : (
          <>
            <div className="card table-wrap">
              <Rows label={t("abos.log")} columns={columns} rows={deliveries} rowId={(row) => row.id} href={(row) => href(row.id)} />
            </div>
            {log.hasNextPage ? (
              <div className="row justify-end mt-3">
                <Button isPending={log.isFetchingNextPage} onPress={() => void log.fetchNextPage()}>
                  {t("abos.more")}
                </Button>
              </div>
            ) : null}
          </>
        )}
        <p className="faint mt-3 mb-0">{t("abos.keeps")}</p>
      </section>

      {search.zustellung ? (
        <Tries
          key={search.zustellung}
          id={id}
          delivery={search.zustellung}
          onClose={() => void navigate({ search: { state: search.state }, replace: true })}
          onSent={(sentence) => {
            void navigate({ search: { state: search.state }, replace: true });
            void refresh();
            say(sentence);
          }}
        />
      ) : null}

      <Sheet title={t("abos.renewTitle")} role="alertdialog" isOpen={confirm === "renew"} onOpenChange={(open) => !open && setConfirm(null)}>
        <p>{t("abos.renewConsequence")}</p>
        {renewError ? (
          <p className="field-error" role="alert">
            {problemLine(t, renewError)}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button variant="primary" isPending={renewing} onPress={() => void renew()}>
            {t("abos.renewConfirm")}
          </Button>
          <Button variant="quiet" onPress={() => setConfirm(null)}>
            {t("app.back")}
          </Button>
        </div>
      </Sheet>
      <SecretDialog secret={secret} onDone={() => setSecret(null)} />
    </Page>
  );
}
