import { useMutation } from "@tanstack/react-query";
import { api } from "../../api/client";
import { ApiProblem } from "../../api/problem";
import { useT } from "../../i18n";
import { announce } from "../announce";
import { Button } from "../Button";
import { Icon } from "../Icon";
import { problemText } from "../states";

/** The server's file name from `Content-Disposition`, or the fallback. */
export function fileName(disposition: string | null, fallback: string): string {
  const name = /filename\*?=(?:UTF-8'')?"?([^";]+)"?/i.exec(disposition ?? "")?.[1];
  return name ? decodeURIComponent(name).replace(/[/\\]/g, "-") : fallback;
}

/** Hand a fetched file to the browser to save; the address lives in this page only and is given up at once. */
export function save(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.hidden = true;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

/** „Akte herunterladen (ZIP)": the signed bundle, fetched with the token and saved under the service's name. */
export function Download({ jobId, reference }: { jobId: string; reference: string }) {
  const t = useT();
  const fetchBundle = useMutation({
    mutationFn: async () => {
      const { data, error, response } = await api.GET("/api/v1/jobs/{id}/record/bundle", { params: { path: { id: jobId } }, parseAs: "blob" });
      if (!response.ok || !data) throw ApiProblem.from(response.status, error);
      return { blob: data, name: fileName(response.headers.get("content-disposition"), `akte-${reference}.zip`) };
    },
    onSuccess: ({ blob, name }) => {
      save(blob, name);
      announce(t("record.downloaded", { file: name }));
    },
  });
  return (
    <div className="record-download">
      <Button variant="primary" isPending={fetchBundle.isPending} onPress={() => fetchBundle.mutate()}>
        <Icon name="download" className="icon" />
        {fetchBundle.isPending ? t("record.downloading") : t("record.download")}
      </Button>
      {fetchBundle.isSuccess ? (
        <p className="faint m-0" role="status">
          {t("record.downloaded", { file: fetchBundle.data.name })}
        </p>
      ) : null}
      {fetchBundle.error ? (
        <div className="row" role="alert">
          <p className="field-error m-0">{problemText(t, fetchBundle.error)}</p>
          <Button onPress={() => fetchBundle.mutate()}>{t("record.retry")}</Button>
        </div>
      ) : null}
    </div>
  );
}
