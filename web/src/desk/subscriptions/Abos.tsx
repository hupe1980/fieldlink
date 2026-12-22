import { useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { useState, type FormEvent } from "react";
import { Checkbox, CheckboxGroup, FieldError, Label } from "react-aria-components";
import { api, call, type Schemas } from "../../api/client";
import { ApiProblem } from "../../api/problem";
import { subscriptionsQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { formatDateTime } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Field } from "../../ui/Field";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { EmptyState, problemText } from "../../ui/states";
import { Status } from "../../ui/Status";
import { useHidden } from "../../ui/undo";
import { hostOf } from "../format";
import { AREAS, areaLabel, filtersLabel, filtersOf, type Area, type Filter } from "./filters";
import { Rows, type RowColumn } from "./Rows";
import { SecretDialog } from "./SecretDialog";

const route = getRouteApi("/desk/abos/");
type Subscription = Schemas["Subscription"];

export function SubscriptionState({ subscription }: { subscription: Pick<Subscription, "state"> }) {
  const t = useT();
  return <Status kind={subscription.state === "active" ? "done" : "info"}>{t(`abos.state.${subscription.state}`)}</Status>;
}

type Faults = { name?: string | undefined; url?: string | undefined; filters?: string | undefined; other?: string | undefined };

/** The custom list as typed: filters, or `null` when it is no JSON list of objects. */
function typed(text: string): Filter[] | null {
  try {
    const value: unknown = JSON.parse(text);
    return Array.isArray(value) && value.every((item) => typeof item === "object" && item !== null && !Array.isArray(item)) ? (value as Filter[]) : null;
  } catch {
    return null;
  }
}

/** The sheet that creates a subscription. Each refusal is said at the field it is about. */
function Create({ isOpen, onClose, onCreated }: { isOpen: boolean; onClose: () => void; onCreated: (made: Schemas["SubscriptionSecret"]) => void }) {
  const t = useT();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [areas, setAreas] = useState<Area[]>([]);
  const [custom, setCustom] = useState(false);
  const [text, setText] = useState("");
  const [faults, setFaults] = useState<Faults>({});
  const [pending, setPending] = useState(false);

  // Plain state, no mutation: the answer holds the secret and must not rest in any cache.
  async function submit(event: FormEvent) {
    event.preventDefault();
    const filters = custom ? typed(text) : filtersOf(areas);
    if (!filters) {
      setFaults({ filters: t("abos.customInvalid") });
      return;
    }
    setPending(true);
    setFaults({});
    try {
      const made = await call(api.POST("/api/v1/subscriptions", { body: { name: name.trim(), url: url.trim(), filters } }));
      setName("");
      setUrl("");
      setAreas([]);
      setText("");
      onCreated(made);
    } catch (error) {
      const faultsOf = error instanceof ApiProblem ? error.faults : [];
      const at = (field: string) => faultsOf.find((fault) => fault.field === field)?.sentence;
      // A filter's own fault names its place in the list.
      const filter = faultsOf.find((fault) => fault.field.startsWith("/filters"));
      const place = filter?.field.match(/^\/filters\/(\d+)$/)?.[1];
      const filterSentence = !filter ? undefined : place !== undefined && custom ? t("abos.filterAt", { n: Number(place) + 1, sentence: filter.sentence }) : !custom && filter.code === "missing" ? t("abos.areasNeeded") : filter.sentence;
      const found: Faults = { name: at("/name"), url: at("/url"), filters: filterSentence };
      setFaults(found.name || found.url || found.filters ? found : { other: problemText(t, error) });
    } finally {
      setPending(false);
    }
  }

  return (
    <Sheet title={t("abos.create")} isOpen={isOpen} onOpenChange={(open) => !open && onClose()}>
      <form onSubmit={(event) => void submit(event)} noValidate className="grid gap-4">
        <Field label={t("abos.name")} value={name} onChange={setName} maxLength={100} autoFocus error={faults.name} />
        <Field label={t("abos.url")} value={url} onChange={setUrl} type="url" inputMode="url" maxLength={2000} error={faults.url} />
        <CheckboxGroup className="field" value={areas} onChange={(chosen) => setAreas(chosen as Area[])} isDisabled={custom} isInvalid={Boolean(faults.filters) && !custom}>
          <Label className="field-label">{t("abos.filters")}</Label>
          <div className="checks">
            {AREAS.map((area) => (
              <Checkbox key={area || "all"} value={area} className="check">
                <span className="box" aria-hidden="true" />
                {areaLabel(t, area)}
              </Checkbox>
            ))}
          </div>
          <FieldError className="field-error">{custom ? undefined : faults.filters}</FieldError>
        </CheckboxGroup>
        <Checkbox
          isSelected={custom}
          onChange={(on) => {
            setCustom(on);
            setFaults({});
            if (on && !text) setText(JSON.stringify(filtersOf(areas.length ? areas : [""]), null, 2));
          }}
          className="check"
        >
          <span className="box" aria-hidden="true" />
          {t("abos.custom")}
        </Checkbox>
        {custom ? <Field label={t("abos.customLabel")} hint={t("abos.customHint")} value={text} onChange={setText} multiline code error={faults.filters} /> : null}
        {faults.other ? (
          <p className="field-error" role="alert">
            {faults.other}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button type="submit" variant="primary" isPending={pending}>
            {t("abos.submit")}
          </Button>
          <Button variant="quiet" onPress={onClose}>
            {t("app.back")}
          </Button>
        </div>
      </form>
    </Sheet>
  );
}

/** Every subscription: where events go, and how delivery stands. */
export function Abos() {
  const t = useT();
  const { neu } = route.useSearch();
  const navigate = useNavigate({ from: "/desk/abos/" });
  const queryClient = useQueryClient();
  const { data } = useSuspenseQuery(subscriptionsQuery);
  const hidden = useHidden();
  const rows = data.items.filter((item) => !hidden.has(item.id));
  const [secret, setSecret] = useState<string | null>(null);
  const [made, setMade] = useState<string>();
  const open = (on: boolean) => void navigate({ search: on ? { neu: 1 as const } : {}, replace: !on });

  const columns: RowColumn<Subscription>[] = [
    { id: "name", header: t("abos.columns.name"), cell: (row) => <span className="ref">{row.name}</span> },
    { id: "url", header: t("abos.columns.url"), cell: (row) => <span title={row.url}>{hostOf(row.url)}</span> },
    { id: "filters", header: t("abos.columns.filters"), cell: (row) => filtersLabel(t, row.filters) },
    { id: "state", header: t("abos.columns.state"), cell: (row) => <SubscriptionState subscription={row} /> },
    { id: "pending", header: t("abos.columns.pending"), cell: (row) => row.pending },
    { id: "failed", header: t("abos.columns.failed"), cell: (row) => row.failed },
    { id: "last", header: t("abos.columns.last"), cell: (row) => (row.last_delivered_at ? formatDateTime(row.last_delivered_at) : t("abos.never")) },
  ];

  return (
    <Page
      title={t("abos.title")}
      lead={t("abos.lead")}
      actions={
        <Button variant="primary" onPress={() => open(true)}>
          {t("abos.create")}
        </Button>
      }
    >
      {made ? (
        <p className="notice mb-4" id="abos-result" tabIndex={-1}>
          {made}
        </p>
      ) : null}
      {rows.length === 0 ? (
        <EmptyState title={t("abos.empty")} />
      ) : (
        <div className="card table-wrap">
          <Rows label={t("abos.table")} columns={columns} rows={rows} rowId={(row) => row.id} href={(row) => `/desk/abos/${row.id}`} />
        </div>
      )}
      <Create
        isOpen={neu === 1}
        onClose={() => open(false)}
        onCreated={(answer) => {
          void queryClient.invalidateQueries({ queryKey: subscriptionsQuery.queryKey });
          open(false);
          setMade(t("abos.created", { name: answer.subscription.name }));
          setSecret(answer.secret);
        }}
      />
      <SecretDialog
        secret={secret}
        onDone={() => {
          setSecret(null);
          if (made) announce(made);
          focusOn("abos-result");
        }}
      />
    </Page>
  );
}
