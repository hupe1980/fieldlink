import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { useEffect, useState, type FormEvent } from "react";
import { api, call, setToken } from "../api/client";
import { ApiProblem } from "../api/problem";
import { sessionQuery } from "../api/queries";
import { useT } from "../i18n";
import { Button } from "../ui/Button";
import { Field } from "../ui/Field";
import { Brand } from "../ui/icons";
import { problemText } from "../ui/states";

/** One page, one question: the coordinator token. It is kept for this tab only. */
export function SignIn() {
  const t = useT();
  const router = useRouter();
  const queryClient = useQueryClient();
  const [value, setValue] = useState("");
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);

  useEffect(() => {
    document.title = `${t("signIn.title")} · ${t("app.name")}`;
  }, [t]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const entered = value.trim();
    if (!entered) return setError(t("signIn.empty"));
    setPending(true);
    setToken(entered);
    try {
      const me = await call(api.GET("/api/v1/me"));
      queryClient.setQueryData(sessionQuery.queryKey, me);
      await router.invalidate();
    } catch (problem) {
      setToken(null);
      setError(problem instanceof ApiProblem && problem.status === 401 ? t("signIn.refused") : problemText(t, problem));
      setPending(false);
    }
  }

  return (
    <main id="content" className="signin" tabIndex={-1}>
      <div>
        <span className="brand">
          <Brand />
          {t("app.name")}
        </span>
        <h1 tabIndex={-1}>{t("signIn.title")}</h1>
        <p className="lead">{t("signIn.lead")}</p>
      </div>
      <form onSubmit={(event) => void submit(event)} noValidate>
        <Field
          label={t("signIn.token")}
          type="password"
          name="token"
          autoComplete="off"
          autoFocus
          value={value}
          onChange={(next) => {
            setValue(next);
            setError(undefined);
          }}
          error={error}
        />
        <Button type="submit" variant="primary" isPending={pending}>
          {t("signIn.submit")}
        </Button>
      </form>
    </main>
  );
}
