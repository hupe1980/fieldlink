import { FieldError, Input, Label, Text, TextArea, TextField, type TextFieldProps } from "react-aria-components";

type Props = Omit<TextFieldProps, "children" | "className"> & {
  label: string;
  hint?: string;
  /** The sentence shown when the field is invalid. */
  error?: string | undefined;
  multiline?: boolean;
  /** Code, such as JSON: monospaced, and no spelling check. */
  code?: boolean;
  placeholder?: string;
};

/** A labelled text field. Its text is 16 px, so a phone does not zoom in. */
export function Field({ label, hint, error, multiline = false, code = false, placeholder, ...props }: Props) {
  const input = { className: code ? "input font-mono" : "input", ...(code ? { spellCheck: false } : {}), ...(placeholder ? { placeholder } : {}) };
  return (
    <TextField {...props} className="field" isInvalid={Boolean(error)}>
      <Label>{label}</Label>
      {multiline ? <TextArea {...input} rows={code ? 8 : undefined} /> : <Input {...input} />}
      {hint ? (
        <Text slot="description" className="field-hint">
          {hint}
        </Text>
      ) : null}
      <FieldError className="field-error">{error}</FieldError>
    </TextField>
  );
}
