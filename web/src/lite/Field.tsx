import { useId, type InputHTMLAttributes } from "react";
import { cls } from "./Button";

type Props = Omit<InputHTMLAttributes<HTMLInputElement>, "onChange" | "value" | "className" | "id"> & {
  label: string;
  value: string;
  onChange: (value: string) => void;
  hint?: string | undefined;
  /** The sentence shown when the field is invalid. */
  error?: string | undefined;
  /** Several lines. */
  multiline?: boolean;
  /** Digits a gloved thumb can check: 28 px. */
  big?: boolean;
};

/** A labelled field. Its text is at least 16 px, so a phone does not zoom in. */
export function Field({ label, value, onChange, hint, error, multiline = false, big = false, ...props }: Props) {
  const id = useId();
  const described = cls(hint && `${id}-hint`, error && `${id}-error`) || undefined;
  const shared = {
    id,
    value,
    className: cls("input", big && "big"),
    autoComplete: "off",
    "aria-invalid": error ? (true as const) : undefined,
    "aria-describedby": described,
  };
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {multiline ? (
        <textarea {...shared} maxLength={props.maxLength} required={props.required} onChange={(event) => onChange(event.target.value)} />
      ) : (
        <input {...props} {...shared} onChange={(event) => onChange(event.target.value)} />
      )}
      {hint ? (
        <span id={`${id}-hint`} className="field-hint">
          {hint}
        </span>
      ) : null}
      {error ? (
        <span id={`${id}-error`} className="field-error">
          {error}
        </span>
      ) : null}
    </div>
  );
}
