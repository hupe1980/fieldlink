/** Where a page of several states stands. Quiet: it informs, it does not navigate. */
export function Stepper({ label, steps, current }: { label: string; steps: readonly string[]; current: number }) {
  return (
    <ol className="stepper" aria-label={label}>
      {steps.map((step, index) => (
        <li key={step} data-state={index < current ? "done" : index === current ? "current" : "ahead"} {...(index === current ? { "aria-current": "step" as const } : {})}>
          <span className="dot" aria-hidden="true" />
          {step}
        </li>
      ))}
    </ol>
  );
}
