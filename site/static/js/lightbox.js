// Screenshots (templates/macros/shots.html) link to their full-size PNG. This
// opens that picture in a <dialog> instead, with its caption. The dialog itself
// keeps the focus inside, closes on Escape and returns the focus to the link.
(() => {
  "use strict";

  const links = document.querySelectorAll("a[data-lightbox]");
  if (links.length === 0 || typeof HTMLDialogElement !== "function") return;

  const dialog = document.createElement("dialog");
  dialog.className = "lightbox";
  dialog.setAttribute("aria-label", "Screenshot, full size");

  const close = document.createElement("button");
  close.type = "button";
  close.className = "lightbox-close";
  close.textContent = "Close";

  const figure = document.createElement("figure");
  const frame = document.createElement("div");
  frame.className = "lightbox-frame";
  frame.tabIndex = 0;
  frame.setAttribute("role", "group");
  const caption = document.createElement("figcaption");
  figure.append(frame, caption);
  dialog.append(close, figure);
  document.body.append(dialog);

  close.addEventListener("click", () => dialog.close());
  // A click beside the picture lands on the dialog or on its empty frame.
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog || event.target === figure) dialog.close();
  });
  dialog.addEventListener("close", () => frame.replaceChildren());

  for (const link of links) {
    link.addEventListener("click", (event) => {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || event.button !== 0) return;
      event.preventDefault();
      const shown = link.querySelector("img");
      const picture = document.createElement("picture");
      if (link.dataset.dark) {
        const dark = document.createElement("source");
        dark.media = "(prefers-color-scheme: dark)";
        dark.srcset = link.dataset.dark;
        picture.append(dark);
      }
      const image = document.createElement("img");
      image.src = link.href;
      image.alt = shown ? shown.alt : "";
      if (link.dataset.width) image.width = Number(link.dataset.width);
      if (link.dataset.height) image.height = Number(link.dataset.height);
      picture.append(image);
      frame.replaceChildren(picture);
      frame.setAttribute("aria-label", "Screenshot. Scroll to see all of it.");

      const told = link.closest("figure")?.querySelector("figcaption");
      caption.replaceChildren(...(told ? Array.from(told.childNodes, (node) => node.cloneNode(true)) : []));
      caption.hidden = !told;
      dialog.showModal();
      close.focus();
    });
  }
})();
