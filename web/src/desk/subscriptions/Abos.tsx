import { useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { useState, type FormEvent } from "react";
import { Checkbox, CheckboxGroup, FieldError, Label } from "react-aria-components";
import { api, call, type Schemas } from "../../api/client";
import { ApiProblem } from "../../api/problem";
import { subscriptionsQuery } from "../../api/queries";
import { useT, type MessageKey, type T } from "../../i18n";
import { formatDateTime } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Field } from "../../ui/Field";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { EmptyState, problemText } from "../../ui/states";
import { Status } from "../../ui/Status";
import { hostOf } from "../format";
import { Rows, type RowColumn } from "./Rows";
import { SecretDialog } from "./SecretDialog";

const route = getRouteApi("/desk/abos/");
type Subscription = Schemas["Subscription"];

/** The patterns a subscription can be made with here, widest first. */
export const PATTERNS = ["de.fieldlink.*", "de.fieldlink.job.*", "de.fieldlink.visit.*", "de.fieldlink.package.*", "de.fieldlink.statement.*", "de.fieldlink.erasure.*"] as const;

const PATTERN_WORD: Record<string, MessageKey> = {
  "de.fieldlink.*": "abos.pattern.all",
  "de.fieldlink.job.*": "abos.pattern.job",
  "de.fieldlink.visit.*": "abos.pattern.visit",
  "de.fieldlink.package.*": "abos.pattern.package",
  "de.fieldlink.statement.*": "abos.pattern.statement",
  "de.fieldlink.erasure.*": "abos.pattern.erasure",
};

/** A pattern in words; one the screen has no word for (a single event type) is shown as it is. */
export const patternLabel = (t: T, pattern: string): string => {
  const word = PATTERN_WORD[pattern];
  return word ? t(word) : pattern;
};

export function SubscriptionState({ subscription }: { subscription: Pick<Subscription, "state"> }) {
  const t = useT();
  return <Status kind={subscription.state === "active" ? "yes" : "mark"}>{t(`abos.state.${subscription.state}`)}</Status>;
}

type Faults = { name?: string | undefined; url?: string | undefined; patterns?: string | undefined; other?: string | undefined };

/** The sheet that creates a subscription. Each refusal is said at the field it is about. */
function Create({ isOpen, onClose, onCreated }: { isOpen: boolean; onClose: () => void; onCreated: (made: Schemas["SubscriptionSecret"]) => void }) {
  const t = useT();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [patterns, setPatterns] = useState<string[]>([]);
  const [faults, setFaults] = useState<Faults>({});
  const [pending, setPending] = useState(false);

  // Plain state, no mutation: the answer holds the secret and must not rest in any cache.
  async function submit(event: FormEvent) {
    event.preventDefault();
    setPending(true);
    setFaults({});
    try {
      const made = await call(api.POST("/api/v1/subscriptions", { body: { name: name.trim(), url: url.trim(), patterns } }));
      setName("");
      setUrl("");
      setPatterns([]);
      onCreated(made);
    } catch (error) {
      const at = (field: string) => (error instanceof ApiProblem ? error.faults.find((fault) => fault.field === field)?.sentence : undefined);
      const found: Faults = { name: at("/name"), url: at("/url"), patterns: at("/patterns") };
      setFaults(found.name || found.url || found.patterns ? found : { other: problemText(t, error) });
    } finally {
      setPending(false);
    }
  }

  return (
    <Sheet title={t("abos.create")} isOpen={isOpen} onOpenChange={(open) => !open && onClose()}>
      <form onSubmit={(event) => void submit(event)} noValidate className="grid gap-4">
        <Field label={t("abos.name")} value={name} onChange={setName} maxLength={100} autoFocus error={faults.name} />
        <Field label={t("abos.url")} value={url} onChange={setUrl} type="url" inputMode="url" maxLength={2000} error={faults.url} />
        <CheckboxGroup className="field" value={patterns} onChange={setPatterns} isInvalid={Boolean(faults.patterns)}>
          <Label className="field-label">{t("abos.patterns")}</Label>
          <div className="checks">
            {PATTERNS.map((pattern) => (
              <Checkbox key={pattern} value={pattern} className="check">
                <span className="box" aria-hidden="true" />
                {patternLabel(t, pattern)}
              </Checkbox>
            ))}
          </div>
          <FieldError className="field-error">{faults.patterns}</FieldError>
        </CheckboxGroup>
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
  const [secret, setSecret] = useState<string | null>(null);
  const [made, setMade] = useState<string>();
  const open = (on: boolean) => void navigate({ search: on ? { neu: 1 as const } : {}, replace: !on });

  const columns: RowColumn<Subscription>[] = [
    { id: "name", header: t("abos.columns.name"), cell: (row) => <span className="ref">{row.name}</span> },
    { id: "url", header: t("abos.columns.url"), cell: (row) => <span title={row.url}>{hostOf(row.url)}</span> },
    { id: "patterns", header: t("abos.columns.patterns"), cell: (row) => row.patterns.map((pattern) => patternLabel(t, pattern).replace(/ \(.*\)$/, "")).join(", ") },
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
      {data.items.length === 0 ? (
        <EmptyState title={t("abos.empty")} />
      ) : (
        <div className="card table-wrap">
          <Rows label={t("abos.table")} columns={columns} rows={data.items} rowId={(row) => row.id} href={(row) => `/desk/abos/${row.id}`} />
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
