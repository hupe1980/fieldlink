import { useMutation, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { api, call } from "../../api/client";
import type { InboxItem } from "../../api/contract";
import { inboxQuery } from "../../api/queries";
import { useT, type MessageKey } from "../../i18n";
import { formatDate, lastDay } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { EmptyState, problemLine } from "../../ui/states";
import { Status } from "../../ui/Status";
import { useHidden } from "../../ui/undo";
import { useCallOff } from "../packages/package";

type Item = InboxItem;
type Done = { sentence: string; packageId?: string };

const WORD: Record<Item["kind"], MessageKey> = {
  "package-unplaced": "status.packageOpen",
  "jobs-uncovered": "status.uncovered",
  "photo-kept": "inbox.kinds.photo-kept",
  "job-failed": "inbox.kinds.job-failed",
  "subscription-paused": "inbox.kinds.subscription-paused",
  "firm-link-not-sent": "inbox.kinds.firm-link-not-sent",
  "job-marked": "eingang.kinds.job-marked",
  "job-returned-again": "eingang.kinds.job-returned-again",
  "line-objected": "eingang.kinds.line-objected",
  "statement-refused": "eingang.kinds.statement-refused",
};

/** What tells one row from another, whatever it is about. */
const rowKey = (item: Item) => `${item.kind}-${item.flag_id ?? item.subscription_id ?? item.package_id ?? item.statement_id ?? item.firm ?? item.postcodes?.join("-") ?? item.title}`;

/** A row's one action: something done here, or the place where it is looked at. */
function Action({ item, onDone, onError }: { item: Item; onDone: (done: Done) => void; onError: (error: unknown) => void }) {
  const t = useT();
  const queryClient = useQueryClient();
  const callOff = useCallOff();
  const [asking, setAsking] = useState(false);
  const firmName = item.firm_name ?? item.firm ?? "";
  const sendLink = useMutation({
    mutationFn: (firm: string) => call(api.POST("/api/v1/firms/{firm}/link", { params: { path: { firm } }, body: {} })),
    onSuccess: (sent) => {
      setAsking(false);
      onDone({ sentence: t("inbox.linkSent", { date: formatDate(sent.expires_at) }) });
      return queryClient.invalidateQueries({ queryKey: inboxQuery.queryKey });
    },
    onError: (error) => {
      setAsking(false);
      onError(error);
    },
  });
  const { kind, label } = item.action;
  if (item.statement_id && (item.kind === "line-objected" || item.kind === "statement-refused")) {
    return (
      <Link to="/desk/abrechnung/$id" params={{ id: item.statement_id }} className="btn primary">
        {label}
      </Link>
    );
  }
  if (kind === "call-off" && item.package_id) {
    const packageId = item.package_id;
    return (
      <Button
        variant="primary"
        isPending={callOff.isPending}
        onPress={() =>
          callOff.mutate(packageId, {
            onSuccess: (pkg) => onDone({ packageId, sentence: t("inbox.calledOff", { date: formatDate(lastDay(pkg.answer_due ?? "")) }) }),
            onError,
          })
        }
      >
        {label}
      </Button>
    );
  }
  if (kind === "send-firm-link" && item.firm) {
    const firm = item.firm;
    // A new link ends the old one and every Monteur's: asked first, sent only on „Senden".
    return (
      <>
        <Button variant="primary" isPending={sendLink.isPending} onPress={() => setAsking(true)}>
          {label}
        </Button>
        <Sheet title={t("eingang.resendTitle", { firm: firmName })} role="alertdialog" isOpen={asking} onOpenChange={setAsking}>
          <p>{t("eingang.resendText", { firm: firmName })}</p>
          <div className="sheet-actions">
            <Button variant="primary" large isPending={sendLink.isPending} onPress={() => sendLink.mutate(firm)}>
              {t("eingang.resendConfirm")}
            </Button>
            <Button variant="quiet" large onPress={() => setAsking(false)}>
              {t("app.back")}
            </Button>
          </div>
        </Sheet>
      </>
    );
  }
  if (kind === "show-job" && item.job_id) {
    return (
      <Link to="/desk/auftraege/$id" params={{ id: item.job_id }} className="btn primary">
        {label}
      </Link>
    );
  }
  if (kind === "show-subscription" && item.subscription_id) {
    return (
      <Link to="/desk/abos/$id" params={{ id: item.subscription_id }} className="btn primary">
        {label}
      </Link>
    );
  }
  const only = item.postcodes?.length === 1 ? item.postcodes[0] : undefined;
  return (
    <Link to="/desk/auftraege" search={{ covered: false, ...(only ? { q: only } : {}) }} className="btn primary">
      {label}
    </Link>
  );
}

function Row({ item, onDone }: { item: Item; onDone: (done: Done) => void }) {
  const t = useT();
  const [error, setError] = useState<unknown>();
  return (
    <li className="item">
      <div>
        <Status kind="info">{t(WORD[item.kind])}</Status>
        <h2>{item.title}</h2>
        <p className="soft">{item.reason}</p>
        <p className="faint">{t("inbox.since", { date: formatDate(item.since) })}</p>
        {error ? (
          <p className="field-error" role="alert">
            {problemLine(t, error)}
          </p>
        ) : null}
      </div>
      <Action item={item} onDone={onDone} onError={setError} />
    </li>
  );
}

/** The home: what needs a person, each with its reason and one action. */
export function Inbox() {
  const t = useT();
  const { data } = useSuspenseQuery(inboxQuery);
  const hidden = useHidden();
  // A flag seen or an Abo removed is gone here too while its request is held back.
  const items = data.items.filter((item) => !(item.flag_id && hidden.has(item.flag_id)) && !(item.subscription_id && hidden.has(item.subscription_id)));
  const [done, setDone] = useState<Done>();
  return (
    <Page title={t("inbox.title")} lead={t("inbox.lead")}>
      {done ? (
        <p className="notice mb-4" id="inbox-result" tabIndex={-1}>
          <Icon name="check" className="icon" />
          <span>
            {done.sentence}
            {done.packageId ? (
              <>
                {" "}
                <Link to="/desk/pakete/$id" params={{ id: done.packageId }}>
                  {t("inbox.seePackage")}
                </Link>
              </>
            ) : null}
          </span>
        </p>
      ) : null}
      {items.length === 0 ? (
        <EmptyState calm title={t("inbox.empty")} />
      ) : (
        <ul className="list card">
          {items.map((item) => (
            <Row
              key={rowKey(item)}
              item={item}
              onDone={(result) => {
                setDone(result);
                announce(result.sentence);
                focusOn("inbox-result");
              }}
            />
          ))}
        </ul>
      )}
    </Page>
  );
}
