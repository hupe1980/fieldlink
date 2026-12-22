import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { api, call, idempotencyKey } from "../../api/client";
import { useT } from "../../i18n";
import { useDevelopment } from "../../shell/development";
import { focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { DropArea } from "../../ui/DropArea";
import { Icon } from "../../ui/Icon";
import { problemText } from "../../ui/states";

/** Send a list to the service; nothing but the file's rows is stored. */
export function useUpload() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (file: File) =>
      call(
        api.POST("/api/v1/arrivals", {
          params: { header: idempotencyKey() },
          // The document types a binary part as a string; the form carries the file itself.
          body: { file: file as unknown as string },
          bodySerializer: () => {
            const form = new FormData();
            form.append("file", file, file.name);
            return form;
          },
        }),
      ),
    onSuccess: (view) => queryClient.setQueryData(["arrivals", view.id], view),
  });
}

/** The sample list of the development service, as a file. */
export async function sampleList(): Promise<File> {
  const blob = await call(api.GET("/api/v1/dev/sample-list", { parseAs: "blob" }));
  return new File([blob as unknown as Blob], "liste.csv", { type: "text/csv" });
}

export function FileStep() {
  const t = useT();
  const navigate = useNavigate();
  const development = useDevelopment();
  const upload = useUpload();
  const [refused, setRefused] = useState(false);

  const send = (file: File) => {
    setRefused(false);
    upload.mutate(file, {
      onSuccess: (view) => {
        void navigate({ to: "/desk/import", search: { arrival: view.id } }).then(() => focusOn("import-step"));
      },
    });
  };
  const failure = refused ? t("import.oneFile") : upload.error ? problemText(t, upload.error) : null;

  return (
    <section aria-busy={upload.isPending}>
      {failure ? (
        <p className="notice critical mb-4" role="alert">
          <Icon name="warn" className="icon" />
          {failure}
        </p>
      ) : null}
      <DropArea
        label={upload.isPending ? t("import.reading") : t("import.drop")}
        hint={t("import.accepts")}
        onFile={send}
        onRefuse={() => setRefused(true)}
        isDisabled={upload.isPending}
      />
      {development ? (
        <p className="mt-3">
          <Button variant="quiet" isDisabled={upload.isPending} onPress={() => void sampleList().then(send, () => setRefused(true))}>
            {t("import.sample")}
          </Button>
        </p>
      ) : null}
    </section>
  );
}
