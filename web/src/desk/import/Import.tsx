import { getRouteApi } from "@tanstack/react-router";
import { useT } from "../../i18n";
import { Page } from "../../ui/Page";
import { Stepper } from "../../ui/Stepper";
import { CheckStep } from "./CheckStep";
import { ColumnsStep } from "./ColumnsStep";
import { DoneStep } from "./DoneStep";
import { FileStep } from "./FileStep";

const route = getRouteApi("/desk/import");

/** One page in four states; the arrival and the step live in the URL. */
export function Import() {
  const t = useT();
  const { arrival, step } = route.useSearch();
  const current = !arrival ? 0 : step === "check" ? 2 : step === "done" ? 3 : 1;
  return (
    <Page title={t("import.title")} lead={t("import.quiet")}>
      <Stepper
        label={t("import.stepsLabel")}
        steps={[t("import.steps.file"), t("import.steps.columns"), t("import.steps.check"), t("import.steps.done")]}
        current={current}
      />
      {!arrival ? <FileStep /> : current === 1 ? <ColumnsStep id={arrival} /> : current === 2 ? <CheckStep id={arrival} /> : <DoneStep id={arrival} />}
    </Page>
  );
}
