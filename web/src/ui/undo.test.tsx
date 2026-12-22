import { renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushUndo, offerUndo, toasts, UNDO_WINDOW } from "./undo";

// The region resumes the timers of visible toasts once it is shown; the tests stand in for it.
const settle = () => vi.advanceTimersByTimeAsync(0);

describe("undo", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    for (const toast of toasts.visibleToasts) toasts.close(toast.key);
    vi.useRealTimers();
  });

  it("sends the held-back request once the window closes", async () => {
    const commit = vi.fn(() => Promise.resolve());
    offerUndo({ text: "entfernt", undo: vi.fn(), commit });
    toasts.resumeAll();
    await vi.advanceTimersByTimeAsync(UNDO_WINDOW - 1);
    expect(commit).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(commit).toHaveBeenCalledExactlyOnceWith(false);
  });

  it("sends nothing when undo is taken within the window", async () => {
    const commit = vi.fn(() => Promise.resolve());
    const undo = vi.fn();
    offerUndo({ text: "entfernt", undo, commit });
    toasts.visibleToasts[0]?.content.undo?.();
    await vi.advanceTimersByTimeAsync(UNDO_WINDOW * 2);
    expect(undo).toHaveBeenCalledOnce();
    expect(commit).not.toHaveBeenCalled();
  });

  it("sends with keepalive when the page hides, and only once", async () => {
    const commit = vi.fn(() => Promise.resolve());
    offerUndo({ text: "entfernt", undo: vi.fn(), commit });
    flushUndo();
    await vi.advanceTimersByTimeAsync(UNDO_WINDOW);
    expect(commit).toHaveBeenCalledExactlyOnceWith(true);
  });

  it("keeps what was held back hidden on the page a reload brings", async () => {
    offerUndo({ text: "gesehen", undo: vi.fn(), commit: () => new Promise(() => undefined), hides: "flag-1" });
    flushUndo();
    vi.resetModules();
    const next = await import("./undo");
    const { result } = renderHook(() => next.useHidden());
    expect(result.current.has("flag-1")).toBe(true);
    expect(sessionStorage.getItem("fieldlink.held")).toBeNull();
  });

  it("restores the item and says why when the request is refused", async () => {
    const undo = vi.fn();
    offerUndo({ text: "entfernt", undo, commit: () => Promise.reject(new Error("nein")), failed: (error) => `${(error as Error).message}.` });
    toasts.resumeAll();
    await vi.advanceTimersByTimeAsync(UNDO_WINDOW);
    await settle();
    expect(undo).toHaveBeenCalledOnce();
    expect(toasts.visibleToasts.map((toast) => toast.content.text)).toContain("nein.");
  });

  it("calls the inverse at once when there is nothing to hold back", () => {
    const undo = vi.fn();
    offerUndo({ text: "pausiert", undo });
    toasts.visibleToasts[0]?.content.undo?.();
    expect(undo).toHaveBeenCalledOnce();
  });
});
