// What the router shows while a screen loads long, when it fails and when nothing is there.
import { useQueryClient } from "@tanstack/react-query";
import { Link, useRouter, type ErrorComponentProps } from "@tanstack/react-router";
import { useT } from "../i18n";
import { EmptyState, ErrorState, Skeleton } from "../ui/states";

export function Pending() {
  return <Skeleton rows={4} />;
}

export function Failed({ error }: ErrorComponentProps) {
  const router = useRouter();
  const queryClient = useQueryClient();
  return (
    <div className="content">
      <ErrorState
        error={error}
        onRetry={() => {
          void queryClient.resetQueries();
          void router.invalidate();
        }}
      />
    </div>
  );
}

export function NotFound() {
  const t = useT();
  return (
    <div className="content">
      <h1 className="sr-only" tabIndex={-1}>
        {t("error.notFoundTitle")}
      </h1>
      <EmptyState title={t("error.notFoundTitle")}>
        <p>{t("error.notFound")}</p>
        <Link to="/desk" className="btn">
          {t("error.home")}
        </Link>
      </EmptyState>
    </div>
  );
}
