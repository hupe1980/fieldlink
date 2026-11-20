// Search over the index Zola builds (config.toml, [search]): one JSON array of
// { url, title, description, body } per page, fetched on the first search.
// The dialog and its controls are in templates/base.html. Nothing here writes
// markup from text: results are built node by node.
(() => {
  "use strict";

  const dialog = document.getElementById("search");
  if (!dialog || typeof dialog.showModal !== "function") return;

  const input = dialog.querySelector("#search-q");
  const list = dialog.querySelector("#search-results");
  const status = dialog.querySelector("#search-status");
  const LIMIT = 8;
  const CONTEXT = 70;

  let pages = null;
  let loading = null;
  let active = -1;

  // Same length as the input, so a match in the folded text is a range in the
  // original: lower case, and a letter without its accent.
  const fold = (text) => {
    let out = "";
    for (const unit of text) {
      const plain = unit.normalize("NFD").charAt(0).toLowerCase();
      out += plain.length === unit.length ? plain : unit;
    }
    return out;
  };

  const load = () => {
    loading ??= fetch(dialog.dataset.index)
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((index) => {
        pages = index
          .filter((page) => page.body || page.description)
          .map((page) => ({
            ...page,
            body: page.body.replace(/\s+/g, " "),
            description: page.description ?? "",
            foldedTitle: fold(page.title),
            foldedDescription: fold(page.description ?? ""),
            foldedBody: fold(page.body.replace(/\s+/g, " ")),
          }));
      })
      .catch(() => {
        loading = null;
        status.textContent = "The search index could not be loaded.";
      });
    return loading;
  };

  const wordChar = /[\p{L}\p{N}_]/u;

  // The range of the first term found in `folded`, widened to whole words.
  const firstHit = (folded, terms) => {
    let best = -1;
    let length = 0;
    for (const term of terms) {
      const at = folded.indexOf(term);
      if (at !== -1 && (best === -1 || at < best)) {
        best = at;
        length = term.length;
      }
    }
    if (best === -1) return null;
    let from = best;
    let to = best + length;
    while (from > 0 && wordChar.test(folded[from - 1])) from -= 1;
    while (to < folded.length && wordChar.test(folded[to])) to += 1;
    return [from, to];
  };

  // `text` as nodes, each occurrence of a term inside a <mark>.
  const marked = (text, terms) => {
    const folded = fold(text);
    const fragment = document.createDocumentFragment();
    let at = 0;
    while (at < text.length) {
      let next = -1;
      let length = 0;
      for (const term of terms) {
        const found = folded.indexOf(term, at);
        if (found !== -1 && (next === -1 || found < next)) {
          next = found;
          length = term.length;
        }
      }
      if (next === -1) break;
      fragment.append(text.slice(at, next));
      const mark = document.createElement("mark");
      mark.textContent = text.slice(next, next + length);
      fragment.append(mark);
      at = next + length;
    }
    fragment.append(text.slice(at));
    return fragment;
  };

  const excerpt = (page, hit) => {
    if (!hit) return page.description;
    let from = Math.max(0, hit[0] - CONTEXT);
    let to = Math.min(page.body.length, hit[1] + CONTEXT);
    while (from > 0 && page.body[from - 1] !== " ") from -= 1;
    while (to < page.body.length && page.body[to] !== " ") to += 1;
    return (from > 0 ? "… " : "") + page.body.slice(from, to).trim() + (to < page.body.length ? " …" : "");
  };

  const search = (query) => {
    const terms = fold(query).split(/\s+/).filter(Boolean);
    if (terms.length === 0) {
      return { terms, hits: pages.map((page) => ({ page, hit: null })) };
    }
    const hits = [];
    for (const page of pages) {
      let score = 0;
      for (const term of terms) {
        const inTitle = page.foldedTitle.includes(term);
        const inDescription = page.foldedDescription.includes(term);
        const inBody = page.foldedBody.split(term).length - 1;
        if (!inTitle && !inDescription && inBody === 0) {
          score = 0;
          break;
        }
        score += (inTitle ? 20 : 0) + (inDescription ? 6 : 0) + Math.min(inBody, 8);
      }
      if (score > 0) hits.push({ page, score, hit: firstHit(page.foldedBody, terms) });
    }
    hits.sort((a, b) => b.score - a.score);
    return { terms, hits: hits.slice(0, LIMIT) };
  };

  // A text fragment makes the browser scroll to the word and highlight it.
  const target = (page, hit) => {
    if (!hit) return page.url;
    const word = encodeURIComponent(page.body.slice(hit[0], hit[1])).replace(/-/g, "%2D");
    return `${page.url}#:~:text=${word}`;
  };

  const options = () => Array.from(list.children);

  const activate = (index) => {
    const all = options();
    active = all.length === 0 ? -1 : (index + all.length) % all.length;
    all.forEach((option, i) => option.setAttribute("aria-selected", String(i === active)));
    if (active === -1) {
      input.removeAttribute("aria-activedescendant");
    } else {
      input.setAttribute("aria-activedescendant", all[active].id);
      all[active].scrollIntoView({ block: "nearest" });
    }
  };

  const render = () => {
    if (!pages) return;
    const query = input.value.trim();
    const { terms, hits } = search(query);
    list.replaceChildren(
      ...hits.map(({ page, hit }, index) => {
        const option = document.createElement("a");
        option.id = `search-result-${index}`;
        option.href = target(page, hit);
        option.setAttribute("role", "option");
        option.setAttribute("aria-selected", "false");
        option.tabIndex = -1;
        const title = document.createElement("span");
        title.className = "search-title";
        title.append(marked(page.title, terms));
        const context = document.createElement("span");
        context.className = "search-context";
        context.append(marked(excerpt(page, hit), terms));
        option.append(title, context);
        option.addEventListener("pointermove", () => {
          if (active !== index) activate(index);
        });
        return option;
      }),
    );
    input.setAttribute("aria-expanded", String(hits.length > 0));
    if (query === "") {
      status.textContent = "Every page. Type to search.";
      activate(-1);
      active = -1;
      options().forEach((option) => option.setAttribute("aria-selected", "false"));
      input.removeAttribute("aria-activedescendant");
    } else if (hits.length === 0) {
      status.textContent = `No page mentions “${query}”.`;
      activate(-1);
    } else {
      status.textContent = hits.length === 1 ? `1 page for “${query}”` : `${hits.length} pages for “${query}”`;
      activate(0);
    }
  };

  const open = (query) => {
    if (dialog.open) return;
    if (typeof query === "string") input.value = query;
    status.textContent = pages ? "" : "Loading the index …";
    dialog.showModal();
    input.select();
    load().then(render);
  };

  input.addEventListener("input", render);

  input.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      activate(active + 1);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      activate(active === -1 ? -1 + options().length : active - 1);
    } else if (event.key === "Enter") {
      // Enter would submit the form, which closes the dialog.
      event.preventDefault();
      const all = options();
      const chosen = all[active] ?? all[0];
      if (chosen && input.value.trim() !== "") chosen.click();
      else if (chosen && active !== -1) chosen.click();
    }
  });

  // The same page with another fragment does not load anew: close the dialog.
  list.addEventListener("click", (event) => {
    if (event.target.closest("a")) dialog.close();
  });

  // A click on the backdrop lands on the dialog itself.
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.close();
  });

  for (const button of document.querySelectorAll("[data-search-open]")) {
    button.hidden = false;
    button.addEventListener("click", () => {
      if (!button.hasAttribute("data-search-from-path")) return open();
      // On the 404 page: the words of the address that was not found.
      const last = location.pathname.split("/").filter(Boolean).pop() ?? "";
      open(decodeURIComponent(last).replace(/\.html?$/, "").replace(/[-_.]+/g, " "));
    });
  }

  const typing = (node) =>
    node instanceof HTMLElement &&
    (node.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(node.tagName));

  document.addEventListener("keydown", (event) => {
    if (event.defaultPrevented || dialog.open || document.querySelector("dialog[open]")) return;
    const slash = event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey && !typing(event.target);
    const palette = event.key.toLowerCase() === "k" && (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;
    if (slash || palette) {
      event.preventDefault();
      open();
    }
  });

  // …/docs/?q=nachweis opens the search with that query.
  const asked = new URLSearchParams(location.search).get("q");
  if (asked) open(asked);
})();
