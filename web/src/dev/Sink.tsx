import { useMutation, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { api, call } from "../api/client";
import { sinkQuery } from "../api/queries";
import { useT } from "../i18n";
import { formatDateTime } from "../i18n/format";
import { announce } from "../ui/announce";
import { Button } from "../ui/Button";
import { Page } from "../ui/Page";
import { EmptyState } from "../ui/states";
import { Status } from "../ui/Status";

/** The built-in test receiver: what a subscriber's system gets, and whether its signature holds. */
export function Sink() {
  const t = useT();
  const queryClient = useQueryClient();
  const { data } = useSuspenseQuery(sinkQuery);
  const clear = useMutation({
    mutationFn: () => call(api.DELETE("/api/v1/dev/sink")),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: sinkQuery.queryKey });
      announce(t("dev.sinkCleared"));
    },
  });
  return (
    <Page
      title={t("dev.sinkTitle")}
      lead={t("dev.sinkLead")}
      actions={
        data.items.length > 0 ? (
          <Button isPending={clear.isPending} onPress={() => clear.mutate()}>
            {t("dev.sinkClear")}
          </Button>
        ) : null
      }
    >
      {data.items.length === 0 ? (
        <EmptyState title={t("dev.sinkEmpty")}>
          <Link to="/dev" className="btn">
            {t("dev.toRoad")}
          </Link>
        </EmptyState>
      ) : (
        <ol className="list card sink">
          {data.items.map((message) => (
            <li key={`${message.webhook_id}-${message.received_at}`}>
              <div className="row justify-between">
                <strong className="mono">{message.type}</strong>
                <Status kind={message.signature_valid ? "done" : "critical"}>{t(message.signature_valid ? "dev.signatureValid" : "dev.signatureInvalid")}</Status>
              </div>
              <p className="faint num">{`${formatDateTime(message.received_at)} · ${message.subject ?? t("dev.sinkNoSubject")}`}</p>
              <pre tabIndex={0}>{JSON.stringify(message.body, null, 2)}</pre>
            </li>
          ))}
        </ol>
      )}
    </Page>
  );
}
