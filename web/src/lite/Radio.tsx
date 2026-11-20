import { useId } from "react";

export type Choice<V extends string> = { value: V; label: string; hint?: string | undefined };

type Props<V extends string> = {
  legend: string;
  /** Hide the legend where the screen's heading already asks the question. */
  legendHidden?: boolean;
  options: readonly Choice<V>[];
  value: V | null;
  onChange: (value: V) => void;
  error?: string | undefined;
};

/** One of a few, each a row 56 px high that a thumb cannot miss. Arrow keys move the choice. */
export function Radios<V extends string>({ legend, legendHidden = false, options, value, onChange, error }: Props<V>) {
  const name = useId();
  return (
    <fieldset className="choices" aria-invalid={error ? true : undefined} aria-describedby={error ? `${name}-error` : undefined}>
      <legend className={legendHidden ? "sr-only" : undefined}>{legend}</legend>
      {options.map((option) => (
        <label key={option.value} className="choice">
          <input type="radio" name={name} value={option.value} checked={value === option.value} onChange={() => onChange(option.value)} />
          <span>
            {option.label}
            {option.hint ? <small>{option.hint}</small> : null}
          </span>
        </label>
      ))}
      {error ? (
        <span id={`${name}-error`} className="field-error">
          {error}
        </span>
      ) : null}
    </fieldset>
  );
}
