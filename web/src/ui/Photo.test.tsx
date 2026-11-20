import { act, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Photo } from "./Photo";

const made: string[] = [];
const revoked: string[] = [];

beforeEach(() => {
  made.length = 0;
  revoked.length = 0;
  URL.createObjectURL = vi.fn(() => {
    const url = `blob:fieldlink/${made.length + 1}`;
    made.push(url);
    return url;
  });
  URL.revokeObjectURL = vi.fn((url: string) => void revoked.push(url));
});
afterEach(() => vi.restoreAllMocks());

const bytes = () => Promise.resolve(new Blob(["jpeg"], { type: "image/jpeg" }));

describe("a photo", () => {
  it("is fetched by the caller's function and shown from an address of this page", async () => {
    const load = vi.fn(bytes);
    render(<Photo id="sha256:aa" load={load} alt="Foto des alten Zählers" failed="Das Foto lässt sich nicht laden." />);
    await waitFor(() => expect(screen.getByRole("img", { name: "Foto des alten Zählers" })).toHaveAttribute("src", "blob:fieldlink/1"));
    const image = screen.getByRole("img", { name: "Foto des alten Zählers" });
    expect(load).toHaveBeenCalledTimes(1);
    // Nothing leads to the address: the photo is no link and opens no window.
    expect(image.closest("a")).toBeNull();
  });

  it("gives its address up when it leaves the screen, and when another photo takes its place", async () => {
    const view = render(<Photo id="sha256:aa" load={bytes} alt="eins" failed="–" />);
    await waitFor(() => expect(made).toHaveLength(1));
    view.rerender(<Photo id="sha256:bb" load={bytes} alt="zwei" failed="–" />);
    await waitFor(() => expect(made).toHaveLength(2));
    expect(revoked).toEqual(["blob:fieldlink/1"]);
    view.unmount();
    expect(revoked).toEqual(["blob:fieldlink/1", "blob:fieldlink/2"]);
  });

  it("does not fetch again when only the function is new", async () => {
    const load = vi.fn(bytes);
    const view = render(<Photo id="sha256:aa" load={() => load()} alt="eins" failed="–" />);
    await waitFor(() => expect(made).toHaveLength(1));
    view.rerender(<Photo id="sha256:aa" load={() => load()} alt="eins" failed="–" />);
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("says so in words when it cannot be fetched", async () => {
    render(<Photo id="sha256:aa" load={() => Promise.reject(new Error("offline"))} alt="Foto der Tür" failed="Das Foto lässt sich nicht laden." />);
    expect(await screen.findByText("Das Foto lässt sich nicht laden.")).toBeInTheDocument();
    expect(made).toEqual([]);
  });

  it("far below the screen, waits until it comes near", async () => {
    let enter: (() => void) | undefined;
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(report: (entries: { isIntersecting: boolean }[]) => void) {
          enter = () => report([{ isIntersecting: true }]);
        }
        observe() {}
        disconnect() {}
      },
    );
    const load = vi.fn(bytes);
    render(<Photo id="sha256:aa" load={load} alt="eins" failed="–" />);
    expect(load).not.toHaveBeenCalled();
    act(() => enter?.());
    await waitFor(() => expect(made).toHaveLength(1));
    expect(load).toHaveBeenCalledTimes(1);
    vi.unstubAllGlobals();
  });
});
