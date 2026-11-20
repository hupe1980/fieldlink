import { Link } from "@tanstack/react-router";
import type { Job } from "../../api/contract";
import { useT } from "../../i18n";
import { MoneyLines } from "../../ui/MoneyLines";

/** What the job earns or earned, line by line, each with the way to its statement. */
export function Money({ job }: { job: Job }) {
  const t = useT();
  if (!job.notice && job.money.lines.length === 0) return null;
  return (
    <section className="card pad" aria-labelledby="job-money">
      <h2 id="job-money" className="mt-0 mb-3">
        {t("money.title")}
      </h2>
      <MoneyLines
        lines={job.money.lines}
        empty={t("money.none")}
        statementLink={(id) => (
          <Link to="/desk/abrechnung/$id" params={{ id }}>
            {t("money.toStatement")}
          </Link>
        )}
      />
    </section>
  );
}
