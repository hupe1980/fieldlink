import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useState, type FormEvent } from "react";
import type { LineObjectionReason, Statement, StatementLine } from "../../api/contract";
import { call } from "../../api/lite";
import { ApiProblem } from "../../api/problem";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { FieldError, Label, Radio, RadioGroup } from "react-aria-components";
import { Field } from "../../ui/Field";
import { Sheet } from "../../ui/Sheet";
import { Icon } from "../../ui/Icon";
import { Page } from "../../ui/Page";
import { EmptyState, ErrorState, problemText, Skeleton } from "../../ui/states";
import { LinesTable, ObjectionList, StatementFacts, WhyPanel } from "../../ui/statement/parts";
import { firmStatementLinesQuery, firmStatementQuery } from "../money";
import { firmApi, firmHomeQuery } from "../queries";

const route = getRouteApi("/f/abrechnung/$id");
const MISSING = "fehlt";
const MAX_NOTE = 500;
const LINE_REASONS: readonly LineObjectionReason[] = ["price-wrong", "party-wrong", "other"];
type Faults = { reason?: string | undefined; note?: string | undefined; other?: string | undefined };

/** „Widerspruch": to a line, or that a job is missing. The statement is sealed at its date all the same. */
function ObjectionSheet({ statement, line, missing, onClose, onDone }: { statement: Statement; line: StatementLine | undefined; missing: boolean; onClose: () => void; onDone: () => void }) {
  const t = useT();
  const home = useQuery(firmHomeQuery);
  const [reason, setReason] = useState<LineObjectionReason | "">(missing ? "missing-line" : "");
  const [note, setNote] = useState("");
  const [faults, setFaults] = useState<Faults>({});
  const isOpen = missing || Boolean(line);
  const chosen: LineObjectionReason | "" = missing ? "missing-line" : reason;
  const send = useMutation({
    mutationFn: () =>
      call(firmApi.POST("/api/v1/firm/statements/{id}/objections", { params: { path: { id: statement.id } }, body: { line_key: missing ? null : (line?.key ?? null), reason: chosen, note: note.trim() || null } })),
    onSuccess: () => {
      setReason("");
      setNote("");
      onDone();
    },
    onError: (error) => {
      const at = (field: string) => (error instanceof ApiProblem ? error.faults.find((fault) => fault.field === field)?.sentence : undefined);
      const found = { reason: at("/reason"), note: at("/note") };
      setFaults(found.reason || found.note ? found : { other: problemText(t, error) });
    },
  });
  function submit(event: FormEvent) {
    event.preventDefault();
    const needsNote = chosen === "other" || chosen === "missing-line";
    const found: Faults = {
      reason: chosen ? undefined : t("firmMoney.noReason"),
      note: note.length > MAX_NOTE ? t("acceptance.tooLong") : needsNote && !note.trim() ? t("firmMoney.noNote") : undefined,
    };
    setFaults(found);
    if (!found.reason && !found.note) send.mutate();
  }
  const close = () => {
    setFaults({});
    send.reset();
    onClose();
  };
  const sealed = statement.state === "sealed" || statement.state === "paid";
  return (
    <Sheet title={missing ? t("firmMoney.missing") : t("firmMoney.sheetTitle", { reference: line?.reference ?? "" })} isOpen={isOpen} onOpenChange={(open) => !open && close()}>
      <form className="grid gap-4" noValidate onSubmit={submit}>
        {line ? <p className="soft">{`${line.item_label} · ${line.amount.text} · ${line.cause.sentence}`}</p> : null}
        {missing ? null : (
          <RadioGroup className="field" value={reason} onChange={(value) => setReason(value as LineObjectionReason)} isInvalid={Boolean(faults.reason)}>
            <Label className="field-label">{t("firmMoney.why")}</Label>
            {LINE_REASONS.map((code) => (
              <Radio key={code} value={code} className="radio">
                {t(`firmMoney.reasons.${code}`)}
              </Radio>
            ))}
            <FieldError className="field-error">{faults.reason}</FieldError>
          </RadioGroup>
        )}
        <Field label={t("firmMoney.note")} multiline value={note} onChange={setNote} hint={`${t("firmMoney.noteHint")} ${t("acceptance.noteCount", { count: note.length })}`} error={faults.note} />
        <p className="soft">{sealed ? t("firmMoney.goesToSealed") : t("firmMoney.goesTo", { auftraggeber: home.data?.auftraggeber.name ?? "", date: formatDate(statement.seal_on) })}</p>
        {faults.other ? (
          <p className="field-error" role="alert">
            {faults.other}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button type="submit" variant="primary" large isPending={send.isPending}>
            {t("firmMoney.send")}
          </Button>
          <Button variant="quiet" large onPress={close}>
            {t("app.back")}
          </Button>
        </div>
      </form>
    </Sheet>
  );
}

const LINES_PER_PAGE = 50;

function FirmLines({ id, lines }: { id: string; lines: readonly StatementLine[] }) {
  const t = useT();
  const [visible, setVisible] = useState(LINES_PER_PAGE);
  return (
    <>
      <div className="card table-wrap">
        <LinesTable
          lines={lines.slice(0, visible)}
          jobLink={(line) => <span className="ref">{line.reference}</span>}
          actions={(line) => (
            <>
              <Link to="/f/abrechnung/$id" params={{ id }} search={(prev) => ({ ...prev, zeile: line.key })} className="btn quiet" aria-label={t("statement.whyNamed", { reference: line.reference, item: line.item_label })}>
                {t("statement.why")}
              </Link>
              <Link to="/f/abrechnung/$id" params={{ id }} search={(prev) => ({ ...prev, widerspruch: line.key })} className="btn" aria-label={t("firmMoney.objectNamed", { reference: line.reference, item: line.item_label })}>
                {t("firmMoney.object")}
              </Link>
            </>
          )}
        />
      </div>
      {lines.length > LINES_PER_PAGE ? (
        <div className="row justify-between mt-3">
          <p className="faint m-0 num" role="status">
            {t("statement.shown", { shown: Math.min(visible, lines.length), count: lines.length })}
          </p>
          {visible < lines.length ? (
            <Button onPress={() => setVisible((count) => count + LINES_PER_PAGE)}>{t("statement.more")}</Button>
          ) : null}
        </div>
      ) : null}
    </>
  );
}

/** The firm's statement: as the Desk's, without the paid day and the CSV, and with „Widersprechen" on every line. */
export function FirmStatement() {
  const t = useT();
  const { id } = route.useParams();
  const search = route.useSearch();
  const navigate = useNavigate({ from: "/f/abrechnung/$id" });
  const queryClient = useQueryClient();
  const statement = useQuery(firmStatementQuery(id));
  const lines = useQuery({ ...firmStatementLinesQuery(id), enabled: statement.isSuccess });
  const [done, setDone] = useState<string>();
  const close = (key: "zeile" | "widerspruch") => void navigate({ search: (prev) => ({ ...prev, [key]: undefined }), replace: true });

  if (!statement.data) {
    const missing = statement.error instanceof ApiProblem && statement.error.status === 404;
    return (
      <Page title={missing ? t("statement.notFound") : t("firmMoney.title")}>
        {missing ? (
          <EmptyState title={t("statement.notFound")}>
            <Link to="/f/abrechnung" className="btn">
              {t("firmMoney.all")}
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
  const all = lines.data ?? [];

  return (
    <Page title={t("firmMoney.one", { week: data.week.label })} lead={data.sentence}>
      <p className="-mt-3 mb-4">
        <Link to="/f/abrechnung" className="faint">
          {t("firmMoney.all")}
        </Link>
      </p>
      {done ? (
        <p className="notice mb-4" id="firm-statement-result" tabIndex={-1}>
          <Icon name="check" className="icon" />
          <span>{done}</span>
        </p>
      ) : null}
      <StatementFacts statement={data} firm />

      <section className="mt-5" aria-labelledby="firm-statement-lines">
        <div className="row justify-between mb-3">
          <h2 id="firm-statement-lines" className="m-0">
            {t("statement.lines")}
          </h2>
          <Link to="/f/abrechnung/$id" params={{ id }} search={(prev) => ({ ...prev, widerspruch: MISSING })} className="btn">
            {t("firmMoney.missing")}
          </Link>
        </div>
        {lines.error ? (
          <ErrorState error={lines.error} onRetry={() => void lines.refetch()} />
        ) : !lines.data ? (
          <Skeleton rows={5} />
        ) : all.length === 0 ? (
          <p className="soft">{t("statement.noLines")}</p>
        ) : (
          <FirmLines key={id} id={id} lines={all} />
        )}
      </section>

      <section className="mt-5" aria-labelledby="firm-statement-objections">
        <h2 id="firm-statement-objections">{t("firmMoney.yours")}</h2>
        {data.objections.length === 0 ? (
          <p className="soft">{t("firmMoney.noObjections")}</p>
        ) : (
          <div className="card pad">
            <ObjectionList objections={data.objections} answerHead={(date) => t("firmMoney.answer", { date })} action={() => <p className="faint m-0">{t("firmMoney.noAnswer")}</p>} />
          </div>
        )}
      </section>

      <WhyPanel line={all.find((line) => line.key === search.zeile)} onClose={() => close("zeile")} />
      <ObjectionSheet
        statement={data}
        line={search.widerspruch && search.widerspruch !== MISSING ? all.find((line) => line.key === search.widerspruch) : undefined}
        missing={search.widerspruch === MISSING}
        onClose={() => close("widerspruch")}
        onDone={() => {
          void queryClient.invalidateQueries({ queryKey: ["firm", "statements"] });
          close("widerspruch");
          setDone(t("firmMoney.sent"));
          announce(t("firmMoney.sent"));
          focusOn("firm-statement-result");
        }}
      />
    </Page>
  );
}
