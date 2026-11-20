/**
 * Keeps `--visible-height` at the height an on-screen keyboard leaves, for the
 * browsers whose `dvh` does not follow it, and keeps the field being typed in on
 * the screen. A zoomed page is left alone: there the whole height stays.
 */
export function trackVisibleHeight(): void {
  const view = window.visualViewport;
  if (!view) return;
  const root = document.documentElement;
  const update = () => {
    if (Math.abs(view.scale - 1) > 0.01) {
      root.style.removeProperty("--visible-height");
      return;
    }
    root.style.setProperty("--visible-height", `${view.height}px`);
    const focused = document.activeElement;
    if (focused instanceof HTMLElement && focused.matches("input, textarea, select")) focused.scrollIntoView({ block: "nearest" });
  };
  view.addEventListener("resize", update);
  update();
}
