import { useMutation, useQuery, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { useState } from "react";
import { call, type Schemas } from "../../api/lite";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Field } from "../../ui/Field";
import type { StatusKind } from "../../ui/Status";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { EmptyState, ErrorState, problemLine, Skeleton } from "../../ui/states";
import { Status } from "../../ui/Status";
import { firmApi, firmHomeQuery, firmPeopleQuery } from "../queries";

type Person = Schemas["FirmPerson"];
type MonteurLink = Schemas["MonteurLink"];
const LINK_KIND: Record<Person["link"]["state"], StatusKind> = { none: "neutral", active: "done", expired: "critical", revoked: "neutral" };

/** A new link, shown this once. It lives in this component and nowhere else: closing the dialog forgets it. */
function LinkDialog({ link, onClose }: { link: MonteurLink | null; onClose: () => void }) {
  const t = useT();
  const [copied, setCopied] = useState<boolean>();
  const canShare = typeof navigator !== "undefined" && typeof navigator.share === "function";
  const close = () => {
    setCopied(undefined);
    onClose();
  };
  async function copy(url: string) {
    let done = false;
    try {
      await navigator.clipboard.writeText(url);
      done = true;
    } catch {
      /* said below */
    }
    setCopied(done);
    announce(t(done ? "firm.people.copied" : "firm.people.notCopied"));
  }
  return (
    <Sheet title={link ? t("firm.people.linkTitle", { name: link.name }) : ""} isOpen={link !== null} onOpenChange={(open) => !open && close()}>
      {link ? (
        <>
          <Field label={t("firm.people.address")} value={link.url} isReadOnly autoComplete="off" />
          <div className="row">
            <Button variant="primary" onPress={() => void copy(link.url)}>
              {t("firm.people.copy")}
            </Button>
            {canShare ? (
              <Button onPress={() => void navigator.share({ title: t("firm.people.shareTitle", { name: link.name }), url: link.url }).catch(() => undefined)}>{t("firm.people.share")}</Button>
            ) : null}
            {copied === undefined ? null : <span className={copied ? "soft" : "field-error"}>{t(copied ? "firm.people.copied" : "firm.people.notCopied")}</span>}
          </div>
          <p>{t("firm.people.once", { name: link.name, date: formatDate(link.expires_at) })}</p>
          <div className="sheet-actions">
            <Button large onPress={close}>
              {t("firm.people.done")}
            </Button>
          </div>
        </>
      ) : null}
    </Sheet>
  );
}

/** The firm's people as the Auftraggeber holds them: whether each may, and the link each opens Einsatz with. */
export function People() {
  const t = useT();
  const queryClient = useQueryClient();
  const { data: home } = useSuspenseQuery(firmHomeQuery);
  const people = useQuery(firmPeopleQuery);
  const [link, setLink] = useState<MonteurLink | null>(null);
  const [revoking, setRevoking] = useState<Person | null>(null);

  const create = useMutation({
    mutationFn: (person: string) => call(firmApi.POST("/api/v1/firm/people/{person}/link", { params: { path: { person } }, body: {} })),
    onSuccess: async (made) => {
      setLink(made);
      await queryClient.invalidateQueries({ queryKey: ["firm", "people"] });
    },
  });
  const revoke = useMutation({
    mutationFn: (person: Person) => call(firmApi.DELETE("/api/v1/firm/people/{person}/link", { params: { path: { person: person.person } } })),
    onSuccess: async (_done, person) => {
      setRevoking(null);
      await queryClient.invalidateQueries({ queryKey: ["firm", "people"] });
      announce(t("firm.people.revoked", { name: person.name }));
      focusOn(`firm-person-${person.person}`);
    },
  });

  return (
    <Page title={t("firm.people.title")}>
      {create.error ? (
        <p className="notice critical mb-4" role="alert">
          {problemLine(t, create.error)}
        </p>
      ) : null}
      {people.error ? (
        <ErrorState error={people.error} onRetry={() => void people.refetch()} />
      ) : !people.data ? (
        <Skeleton rows={4} />
      ) : people.data.items.length === 0 ? (
        <EmptyState title={t("firm.people.empty")} />
      ) : (
        <ul className="list card" aria-label={t("firm.people.list")}>
          {people.data.items.map((person) => {
            const { state, expires_at } = person.link;
            return (
              <li key={person.person} className="item firm-person">
                <div>
                  <h2 id={`firm-person-${person.person}`} tabIndex={-1}>
                    {person.name}
                  </h2>
                  {person.eligibility.map((answer) => (
                    <p key={answer.job_type} className={answer.eligible ? "soft" : undefined}>
                      {answer.eligible
                        ? t("firm.people.may", { type: answer.job_type_name })
                        : t("firm.people.mayNot", { type: answer.job_type_name, sentence: answer.reasons.map((reason) => reason.sentence).join(" ") })}
                      {answer.from ? ` ${t("firm.people.from", { date: formatDate(answer.from) })}` : null}
                    </p>
                  ))}
                  <p>
                    <Status kind={LINK_KIND[state]}>{t(`firm.people.link.${state}`, { date: expires_at ? formatDate(expires_at) : "" })}</Status>
                  </p>
                </div>
                <div className="row">
                  <Button
                    variant={state === "none" ? "primary" : "default"}
                    isPending={create.isPending && create.variables === person.person}
                    aria-label={t(state === "none" ? "firm.people.createNamed" : "firm.people.renewNamed", { name: person.name })}
                    onPress={() => create.mutate(person.person)}
                  >
                    {t(state === "none" ? "firm.people.create" : "firm.people.renew")}
                  </Button>
                  {state === "active" ? (
                    <Button aria-label={t("firm.people.revokeNamed", { name: person.name })} onPress={() => setRevoking(person)}>
                      {t("firm.people.revoke")}
                    </Button>
                  ) : null}
                </div>
              </li>
            );
          })}
        </ul>
      )}
      <p className="soft mt-5">{t("firm.people.missing", { auftraggeber: home.auftraggeber.name })}</p>

      <LinkDialog link={link} onClose={() => setLink(null)} />
      <Sheet
        title={revoking ? t("firm.people.revokeTitle", { name: revoking.name }) : ""}
        role="alertdialog"
        isOpen={revoking !== null}
        onOpenChange={(open) => {
          if (!open) setRevoking(null);
        }}
      >
        <p>{t("firm.people.revokeText")}</p>
        {revoke.error ? (
          <p className="field-error" role="alert">
            {problemLine(t, revoke.error)}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button variant="primary" large isPending={revoke.isPending} onPress={() => revoking && revoke.mutate(revoking)}>
            {t("firm.people.revoke")}
          </Button>
          <Button variant="quiet" large onPress={() => setRevoking(null)}>
            {t("app.back")}
          </Button>
        </div>
      </Sheet>
    </Page>
  );
}
