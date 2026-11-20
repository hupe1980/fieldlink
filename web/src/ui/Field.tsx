import { FieldError, Input, Label, Text, TextArea, TextField, type TextFieldProps } from "react-aria-components";

type Props = Omit<TextFieldProps, "children" | "className"> & {
  label: string;
  hint?: string;
  /** The sentence shown when the field is invalid. */
  error?: string | undefined;
  multiline?: boolean;
  placeholder?: string;
};

/** A labelled text field. Its text is 16 px, so a phone does not zoom in. */
export function Field({ label, hint, error, multiline = false, placeholder, ...props }: Props) {
  return (
    <TextField {...props} className="field" isInvalid={Boolean(error)}>
      <Label>{label}</Label>
      {multiline ? <TextArea className="input" {...(placeholder ? { placeholder } : {})} /> : <Input className="input" {...(placeholder ? { placeholder } : {})} />}
      {hint ? (
        <Text slot="description" className="field-hint">
          {hint}
        </Text>
      ) : null}
      <FieldError className="field-error">{error}</FieldError>
    </TextField>
  );
}
