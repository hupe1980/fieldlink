import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useMemo, useState, type FormEvent } from "react";
import { api, call, idempotencyKey } from "../../api/client";
import type { LineObjection, Statement } from "../../api/contract";
import { statementLinesQuery, statementQuery } from "../../api/money";
import { ApiProblem } from "../../api/problem";
import { sessionQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { save, fileName } from "../../ui/record/Download";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Field } from "../../ui/Field";
import { Icon } from "../../ui/Icon";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { EmptyState, ErrorState, problemText, Skeleton } from "../../ui/states";
import { LinesTable, ObjectionList, StatementFacts, WhyPanel } from "../../ui/statement/parts";

const route = getRouteApi("/desk/abrechnung/$id");
const MAX_ANSWER = 500;
const berlinDay = (instant: string) => new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(new Date(instant));

/** „Als bezahlt eintragen": the day the money left, not before the sealing and not after today. */
function PaidSheet({ statement, isOpen, onClose, onDone }: { statement: Statement; isOpen: boolean; onClose: () => void; onDone: (next: Statement) => void }) {
  const t = useT();
  const session = useQuery(sessionQuery);
  const today = berlinDay(session.data?.clock.now ?? new Date().toISOString());
  const sealedDay = statement.sealed_at ? berlinDay(statement.sealed_at) : statement.seal_on;
  const [day, setDay] = useState(today);
  const [fault, setFault] = useState<string>();
  const enter = useMutation({
    mutationFn: () => call(api.POST("/api/v1/statements/{id}/paid", { params: { path: { id: statement.id } }, headers: idempotencyKey(), body: { paid_on: day } })),
    onSuccess: onDone,
    onError: (error) => setFault(error instanceof ApiProblem ? (error.faults[0]?.sentence ?? problemText(t, error)) : problemText(t, error)),
  });
  function submit(event: FormEvent) {
    event.preventDefault();
    const found = !day ? t("statement.noDate") : day > today ? t("statement.future") : day < sealedDay ? t("statement.beforeSeal") : undefined;
    setFault(found);
    if (!found) enter.mutate();
  }
  return (
    <Sheet title={t("statement.paidTitle")} isOpen={isOpen} onOpenChange={(open) => !open && onClose()}>
      <form className="grid gap-4" noValidate onSubmit={submit}>
        <div className="field">
          <label htmlFor="paid-on">{t("statement.paidOn")}</label>
          <input
            id="paid-on"
            className="input"
            type="date"
            value={day}
            min={sealedDay}
            max={today}
            onChange={(event) => setDay(event.target.value)}
            aria-invalid={fault ? true : undefined}
            aria-describedby={fault ? "paid-on-error" : undefined}
          />
          {fault ? (
            <p id="paid-on-error" className="field-error m-0" role="alert">
              {fault}
            </p>
          ) : null}
        </div>
        <div className="sheet-actions">
          <Button type="submit" variant="primary" large isPending={enter.isPending}>
            {t("statement.enter")}
          </Button>
          <Button variant="quiet" large onPress={onClose}>
            {t("app.back")}
          </Button>
        </div>
      </form>
    </Sheet>
  );
}

/** „Antworten": one answer to a firm's objection, which the firm then reads. */
function AnswerSheet({ statement, objection, onClose, onDone }: { statement: Statement; objection: LineObjection | undefined; onClose: () => void; onDone: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const [fault, setFault] = useState<string>();
  const send = useMutation({
    mutationFn: (id: string) =>
      call(api.POST("/api/v1/statements/{id}/objections/{objection_id}/answer", { params: { path: { id: statement.id, objection_id: id } }, headers: idempotencyKey(), body: { text: text.trim() } })),
    onSuccess: () => {
      setText("");
      onDone();
    },
    onError: (error) => setFault(error instanceof ApiProblem ? (error.faults[0]?.sentence ?? problemText(t, error)) : problemText(t, error)),
  });
  function submit(event: FormEvent) {
    event.preventDefault();
    if (!objection) return;
    const found = !text.trim() ? t("statement.answerMissing") : text.length > MAX_ANSWER ? t("acceptance.tooLong") : undefined;
    setFault(found);
    if (!found) send.mutate(objection.id);
  }
  return (
    <Sheet title={t("statement.answerTitle")} isOpen={Boolean(objection)} onOpenChange={(open) => !open && onClose()}>
      {objection ? (
        <form className="grid gap-4" noValidate onSubmit={submit}>
          <p className="soft">{t("statement.objectionHead", { reason: objection.reason.label, target: objection.reference ?? t("statement.whole"), date: formatDate(objection.created_at) })}</p>
          {objection.note ? <blockquote className="quote">{objection.note}</blockquote> : null}
          <Field label={t("statement.answerLabel")} multiline value={text} onChange={setText} hint={`${t("statement.answerHint")} ${t("acceptance.noteCount", { count: text.length })}`} error={fault} />
          <div className="sheet-actions">
            <Button type="submit" variant="primary" large isPending={send.isPending}>
              {t("statement.answerSend")}
            </Button>
            <Button variant="quiet" large onPress={onClose}>
              {t("app.back")}
            </Button>
          </div>
        </form>
      ) : null}
    </Sheet>
  );
}

/** One statement: its facts and notice, its lines with „Warum?", the paid day, the CSV, and the firm's objections with the answers. */
export function StatementPage() {
  const t = useT();
  const { id } = route.useParams();
  const search = route.useSearch();
  const navigate = useNavigate({ from: "/desk/abrechnung/$id" });
  const queryClient = useQueryClient();
  const statement = useQuery(statementQuery(id));
  const lines = useInfiniteQuery({ ...statementLinesQuery(id), enabled: statement.isSuccess });
  const [done, setDone] = useState<string>();
  const all = useMemo(() => lines.data?.pages.flatMap((page) => page.items) ?? [], [lines.data]);
  const close = (key: "zeile" | "bezahlt" | "antwort") => void navigate({ search: (prev) => ({ ...prev, [key]: undefined }), replace: true });
  const say = (sentence: string) => {
    setDone(sentence);
    announce(sentence);
    focusOn("statement-result");
  };

  const csv = useMutation({
    mutationFn: async () => {
      const { data, error, response } = await api.GET("/api/v1/statements/{id}/csv", { params: { path: { id } }, parseAs: "blob" });
      if (!response.ok || !data) throw ApiProblem.from(response.status, error);
      return { blob: data, name: fileName(response.headers.get("content-disposition"), `abrechnung-${id}.csv`) };
    },
    onSuccess: ({ blob, name }) => save(blob, name),
  });

  if (!statement.data) {
    const missing = statement.error instanceof ApiProblem && statement.error.status === 404;
    return (
      <Page title={missing ? t("statement.notFound") : t("statement.title")}>
        {missing ? (
          <EmptyState title={t("statement.notFound")}>
            <Link to="/desk/abrechnung" className="btn">
              {t("statement.all")}
            </Link>
          </EmptyState>
        ) : statement.error ? (
          <ErrorState error={statement.error} onRetry={() => void statement.refetch()} />
        ) : (
          <Skeleton rows={6} />
        )}
      </Page>
    );
  }
  const data = statement.data;
  const sealed = data.state === "sealed";

  return (
    <Page
      title={t("statement.one", { week: data.week.label, firm: data.firm_name })}
      lead={data.sentence}
      actions={
        <div className="row">
          {sealed ? (
            <Link to="/desk/abrechnung/$id" params={{ id }} search={(prev) => ({ ...prev, bezahlt: 1 as const })} className="btn primary">
              {t("statement.markPaid")}
            </Link>
          ) : null}
          <Button isPending={csv.isPending} onPress={() => csv.mutate()}>
            {t("statement.csv")}
          </Button>
        </div>
      }
    >
      <p className="-mt-3 mb-4">
        <Link to="/desk/abrechnung" className="faint">
          {t("statement.all")}
        </Link>
      </p>
      {done ? (
        <p className="notice mb-4" id="statement-result" tabIndex={-1}>
          <Icon name="check" className="icon" />
          <span>{done}</span>
        </p>
      ) : null}
      {csv.error ? (
        <p className="field-error mb-4" role="alert">
          {problemText(t, csv.error)}
        </p>
      ) : null}
      <StatementFacts statement={data} />

      <section className="mt-5" aria-labelledby="statement-lines">
        <h2 id="statement-lines">{t("statement.lines")}</h2>
        {lines.error ? (
          <ErrorState error={lines.error} onRetry={() => void lines.refetch()} />
        ) : !lines.data ? (
          <Skeleton rows={5} />
        ) : all.length === 0 ? (
          <p className="soft">{t("statement.noLines")}</p>
        ) : (
          <>
            <div className="card table-wrap">
              <LinesTable
                lines={all}
                jobLink={(line) => (
                  <Link to="/desk/auftraege/$id" params={{ id: line.job_id }} className="ref">
                    {line.reference}
                  </Link>
                )}
                actions={(line) => (
                  <Link to="/desk/abrechnung/$id" params={{ id }} search={(prev) => ({ ...prev, zeile: line.key })} className="btn quiet" aria-label={t("statement.whyNamed", { reference: line.reference, item: line.item_label })}>
                    {t("statement.why")}
                  </Link>
                )}
              />
            </div>
            <div className="row justify-between mt-3">
              <p className="faint m-0 num" role="status">
                {t("statement.shown", { shown: all.length, count: data.line_count })}
              </p>
              {lines.hasNextPage ? (
                <Button isPending={lines.isFetchingNextPage} onPress={() => void lines.fetchNextPage()}>
                  {t("statement.more")}
                </Button>
              ) : null}
            </div>
          </>
        )}
      </section>

      <section className="mt-5" aria-labelledby="statement-objections">
        <h2 id="statement-objections">{t("statement.objections")}</h2>
        {data.objections.length === 0 ? (
          <p className="soft">{t("statement.noObjections")}</p>
        ) : (
          <div className="card pad">
            <ObjectionList
              objections={data.objections}
              answerHead={(date) => t("statement.yourAnswer", { date })}
              action={(objection) => (
                <Link
                  to="/desk/abrechnung/$id"
                  params={{ id }}
                  search={(prev) => ({ ...prev, antwort: objection.id })}
                  className="btn"
                  aria-label={t("statement.answerNamed", { reason: objection.reason.label, target: objection.reference ?? t("statement.whole") })}
                >
                  {t("statement.answer")}
                </Link>
              )}
            />
          </div>
        )}
      </section>

      <WhyPanel line={all.find((line) => line.key === search.zeile)} onClose={() => close("zeile")} />
      <PaidSheet
        statement={data}
        isOpen={search.bezahlt === 1 && sealed}
        onClose={() => close("bezahlt")}
        onDone={(next) => {
          queryClient.setQueryData(statementQuery(id).queryKey, next);
          void queryClient.invalidateQueries({ queryKey: ["statements"], predicate: (query) => query.queryKey[1] !== "one" });
          close("bezahlt");
          say(t("statement.paidDone", { date: formatDate(next.paid_on ?? "") }));
        }}
      />
      <AnswerSheet
        statement={data}
        objection={data.objections.find((objection) => objection.id === search.antwort && !objection.answer)}
        onClose={() => close("antwort")}
        onDone={() => {
          void queryClient.invalidateQueries({ queryKey: statementQuery(id).queryKey });
          void queryClient.invalidateQueries({ queryKey: ["inbox"] });
          close("antwort");
          say(t("statement.answered"));
        }}
      />
    </Page>
  );
}
