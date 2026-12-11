import { Link } from "@tanstack/react-router";
import type { Job } from "../../api/contract";
import { useT } from "../../i18n";

/** The asset register's request the job comes from, and the other devices of the same visit. */
export function WorkOrder({ job }: { job: Job }) {
  const t = useT();
  const order = job.work_order;
  if (!order) return null;
  const facts: [label: string, value: string | null, mono?: boolean][] = [
    [t("jobs.workOrder.reference"), order.reference, true],
    [t("jobs.workOrder.state"), order.state_label],
    [t("jobs.workOrder.cause"), order.cause_label],
    [t("jobs.workOrder.plan"), order.plan, true],
    [t("jobs.workOrder.lot"), order.lot, true],
    [t("jobs.workOrder.site"), order.site, true],
  ];
  return (
    <section className="card pad" aria-labelledby="job-work-order">
      <h2 id="job-work-order" className="mt-0 mb-3">
        {t("jobs.workOrder.title")}
      </h2>
      <dl className="facts">
        {facts.map(([label, value, mono]) =>
          value ? (
            <div key={label}>
              <dt>{label}</dt>
              <dd className={mono ? "font-mono text-ink" : undefined}>{value}</dd>
            </div>
          ) : null,
        )}
      </dl>
      {order.lines.length > 1 ? (
        <>
          <h3 className="mt-4 mb-2">{t("jobs.workOrder.visit", { count: order.lines.length })}</h3>
          <ul className="work-lines">
            {order.lines.map((line) => (
              <li key={line.id}>
                {line.job_id === job.id ? (
                  <strong aria-current="true">{line.kind_label}</strong>
                ) : (
                  <Link to="/desk/auftraege/$id" params={{ id: line.job_id }}>
                    {line.kind_label}
                  </Link>
                )}
                {line.serial ? <span className="font-mono">{` ${line.serial}`}</span> : null}
                <span className="soft">{` · ${line.state_label}`}</span>
              </li>
            ))}
          </ul>
        </>
      ) : null}
    </section>
  );
}
