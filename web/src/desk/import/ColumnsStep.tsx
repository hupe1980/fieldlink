import { useMutation, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { api, call, type Schemas } from "../../api/client";
import { arrivalQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Select, type Option } from "../../ui/Select";
import { problemText } from "../../ui/states";
import { DoneStep } from "./DoneStep";
import { mappingNotices } from "./sentences";

type Field = Schemas["Field"];
const FIELDS: readonly Field[] = ["reference", "type", "street_and_number", "street", "house_number", "addition", "postcode", "town", "site_ref", "customer", "serial", "install", "registers", "not_before", "due", "asset"];
const UNUSED = "-";

/** One row per column of the file: its header, three values, and the field it becomes. */
export function ColumnsStep({ id }: { id: string }) {
  const t = useT();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { data: view } = useSuspenseQuery(arrivalQuery(id));
  const save = useMutation({
    mutationFn: (body: Schemas["MappingRequest"]) => call(api.PUT("/api/v1/arrivals/{id}/mapping", { params: { path: { id } }, body })),
    onSuccess: (next) => queryClient.setQueryData(arrivalQuery(id).queryKey, next),
  });

  if (view.state === "committed") return <DoneStep id={id} />;

  const options: Option[] = [{ id: UNUSED, label: t("import.unused"), divide: true }, ...FIELDS.map((field) => ({ id: field, label: t(`import.fields.${field}`) }))];
  const notices = mappingNotices(t, view);
  const typeMapped = Object.values(view.mapping).includes("type");

  const choose = (index: number, value: string) => {
    const field = value === UNUSED ? null : (value as Field);
    // A field belongs to one column: choosing it here frees it there.
    const mapping = Object.fromEntries(Object.entries(view.mapping).map(([column, mapped]) => [column, field && mapped === field ? null : mapped]));
    mapping[String(index)] = field;
    save.mutate({ mapping, ...(view.job_type ? { job_type: view.job_type } : {}) });
  };

  const check = () => {
    if (view.missing_required.length > 0) {
      announce(notices.filter((notice) => notice.kind === "missing").map((notice) => notice.text).join(" "));
      return focusOn("mapping-notices");
    }
    void navigate({ to: "/desk/import", search: { arrival: id, step: "check" } });
  };

  return (
    <section>
      <h2 id="import-step" tabIndex={-1} className="m-0">
        {t("import.columnsTitle")}
      </h2>
      <p className="faint mt-1 mb-4">{t("import.fileLine", { file: view.file_name, count: view.rows })}</p>

      <ul className="notices" id="mapping-notices" tabIndex={-1}>
        {notices.length === 0 ? <li className="soft">{t("import.recognised")}</li> : null}
        {notices.map((notice) => (
          <li key={notice.text} className={notice.kind === "missing" ? "notice critical" : notice.kind === "unmapped" ? "notice" : "soft"}>
            {notice.kind === "missing" ? <Icon name="info" className="icon" /> : notice.kind === "unmapped" ? <Icon name="info" className="icon" /> : null}
            {notice.text}
          </li>
        ))}
        {save.error ? (
          <li className="notice critical" role="alert">
            {problemText(t, save.error)}
          </li>
        ) : null}
      </ul>

      <div className="card">
        <table className="table map">
          <thead>
            <tr>
              <th scope="col">{t("import.column")}</th>
              <th scope="col">{t("import.samples")}</th>
              <th scope="col">{t("import.field")}</th>
            </tr>
          </thead>
          <tbody>
            {view.headers.map((column) => {
              const mapped = view.mapping[String(column.index)] ?? null;
              return (
                <tr key={column.index}>
                  <th scope="row">{column.header}</th>
                  <td className="samples">
                    {column.sample.filter(Boolean).map((value, index) => (
                      <span key={index}>{value}</span>
                    ))}
                  </td>
                  <td>
                    <Select
                      label={t("import.fieldFor", { header: column.header })}
                      options={options}
                      value={mapped ?? UNUSED}
                      unset={!mapped}
                      onChange={(value) => choose(column.index, value)}
                    />
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      {!typeMapped && view.job_types.length > 1 ? (
        <div className="field mt-4 max-w-xs">
          <span className="field-label">{t("import.jobType")}</span>
          <Select
            label={t("import.jobType")}
            options={view.job_types.map((type) => ({ id: type.id, label: type.name }))}
            value={view.job_type ?? ""}
            unset={!view.job_type}
            onChange={(job_type) => save.mutate({ mapping: view.mapping, job_type })}
          />
        </div>
      ) : !typeMapped && view.job_types[0] ? (
        <p className="faint mt-3">{`${t("import.jobType")}: ${view.job_types[0].name}`}</p>
      ) : null}

      <div className="actions">
        <Button variant="primary" onPress={check} isPending={save.isPending}>
          {t("import.check")}
        </Button>
        <Link to="/desk/import" className="btn quiet">
          {t("import.other")}
        </Link>
      </div>
    </section>
  );
}
