import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterAll, afterEach, beforeAll } from "vitest";
import { reset } from "../mocks/db";
import { server } from "../mocks/node";
import { moduleHandler } from "./module";

// jsdom lacks these; React Aria reads them.
if (!window.matchMedia) {
  window.matchMedia = (query: string) =>
    ({ matches: false, media: query, onchange: null, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false }) as MediaQueryList;
}
if (!("ResizeObserver" in window)) {
  (window as unknown as { ResizeObserver: unknown }).ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
}
// jsdom knows <dialog> but cannot open one.
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.setAttribute("open", "");
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  this.removeAttribute("open");
  this.dispatchEvent(new Event("close"));
};
Element.prototype.scrollIntoView ??= function () {};
window.scrollTo = () => {};

beforeAll(() => {
  server.listen({ onUnhandledFrame: "error" });
  server.use(moduleHandler);
});
afterEach(() => {
  cleanup();
  server.resetHandlers();
  server.use(moduleHandler);
  reset();
  sessionStorage.clear();
  localStorage.clear();
});
afterAll(() => server.close());
