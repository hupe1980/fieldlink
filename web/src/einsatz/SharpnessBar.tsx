import { useEffect, useRef } from "react";
import { announce } from "../ui/announce";
import { shapes } from "../ui/shapes";
import type { Measure } from "./domain";
import { useT } from "./i18n";

type Props = { measure: Measure | null; threshold: number; darkBelow: number };
type Verdict = "sharp" | "blurred" | "dark";

/** The bar spans three powers of ten: one below what the job asks for, two above. */
const BELOW = 1;
const SPAN = 3;
/** Where the threshold stands on the bar. */
const MARK = BELOW / SPAN;

/**
 * Where a measure stands on the bar, from 0 to 1. The scale is logarithmic, since a
 * sharp picture measures many times the threshold and a blurred one a fraction of it:
 * every doubling moves the bar by the same step, and the mark is where the threshold is.
 */
export const placeOf = (sharpness: number, threshold: number): number =>
  sharpness <= 0 || threshold <= 0 ? 0 : Math.min(1, Math.max(0, (Math.log10(sharpness / threshold) + BELOW) / SPAN));

/** Which hint a measure gets: too dark first, since a dark picture's sharpness says little. */
export const verdictOf = (measure: Measure, threshold: number, darkBelow: number): Verdict =>
  measure.brightness < darkBelow ? "dark" : measure.sharpness >= threshold ? "sharp" : "blurred";

/**
 * The sharpness of the picture right now against what the job asks for: the words
 * first, the number beside them, and a bar whose mark is the threshold, with the
 * room to its right meaning "sharp". It is advice: the service measures the photo
 * that is sent.
 */
export function SharpnessBar({ measure, threshold, darkBelow }: Props) {
  const t = useT();
  const verdict = measure ? verdictOf(measure, threshold, darkBelow) : null;
  const said = useRef<{ verdict: Verdict; at: number } | null>(null);
  // A changed hint is said, but not four times a second.
  useEffect(() => {
    if (!verdict || said.current?.verdict === verdict) return;
    const now = Date.now();
    if (said.current && now - said.current.at < 2000) return;
    said.current = { verdict, at: now };
    announce(t(`einsatz.capture.photo.${verdict}`));
  }, [verdict, t]);

  if (!measure || !verdict) return <div className="e-sharp" data-verdict="none" aria-hidden="true" />;
  const most = threshold * 10 ** (SPAN - BELOW);
  const Icon = verdict === "sharp" ? shapes.yes : shapes.mark;
  return (
    <div className="e-sharp" data-verdict={verdict}>
      <div className="e-sharp-head">
        <p className="e-hint">
          <Icon />
          {t(`einsatz.capture.photo.${verdict}`)}
        </p>
        <span className="num" aria-hidden="true">
          {t("einsatz.capture.photo.meter", { measure: measure.sharpness, threshold })}
        </span>
      </div>
      <div
        className="e-meter"
        role="meter"
        aria-label={t("einsatz.capture.photo.sharpness")}
        aria-valuemin={0}
        aria-valuemax={most}
        aria-valuenow={Math.min(measure.sharpness, most)}
        aria-valuetext={t("einsatz.capture.photo.meter", { measure: measure.sharpness, threshold })}
      >
        <span className="e-meter-enough" style={{ insetInlineStart: `${MARK * 100}%` }} />
        <span className="e-meter-fill" style={{ inlineSize: `${Math.max(2, Math.round(placeOf(measure.sharpness, threshold) * 100))}%` }} />
        <span className="e-meter-mark" style={{ insetInlineStart: `${MARK * 100}%` }} />
      </div>
    </div>
  );
}
