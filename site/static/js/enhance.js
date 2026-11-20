// Progressive enhancement for pages with prose: a copy button on each code
// block, tables and code that scroll inside a focusable container, and the
// current section marked in "On this page". Every page reads without it.
(() => {
  "use strict";

  // What a reader pastes from a block that shows `$ command` and its output:
  // the commands alone, without the prompt and the note on the exit status.
  const commands = (text) => {
    const lines = text.split("\n");
    if (!lines[0].startsWith("$ ")) return text.replace(/\n$/, "");
    const out = [];
    let continued = false;
    for (const line of lines) {
      if (line.startsWith("$ ") || continued) {
        const command = (continued ? line : line.slice(2)).replace(/\s+# exit \d+$/, "");
        out.push(command);
        continued = command.endsWith("\\");
      }
    }
    return out.join("\n");
  };

  for (const pre of document.querySelectorAll("main pre")) {
    const code = pre.querySelector("code") ?? pre;
    const frame = document.createElement("div");
    frame.className = "codeframe";
    pre.replaceWith(frame);
    frame.append(pre);

    // A block that scrolls sideways must be reachable without a pointer.
    pre.tabIndex = 0;
    pre.setAttribute("role", "group");
    pre.setAttribute("aria-label", "Code");

    if (!navigator.clipboard) continue;
    const button = document.createElement("button");
    button.type = "button";
    button.className = "copy";
    button.textContent = "Copy";
    button.setAttribute("aria-label", "Copy the code");
    const said = document.createElement("span");
    said.className = "sr-only";
    said.setAttribute("role", "status");
    let reset = 0;
    button.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(commands(code.textContent));
        button.textContent = "Copied";
        said.textContent = "Copied to the clipboard";
      } catch {
        button.textContent = "Not copied";
        said.textContent = "The browser refused to copy";
      }
      clearTimeout(reset);
      reset = setTimeout(() => {
        button.textContent = "Copy";
        said.textContent = "";
      }, 2000);
    });
    frame.append(button, said);
  }

  for (const table of document.querySelectorAll(".prose table")) {
    const frame = document.createElement("div");
    frame.className = "tableframe";
    frame.tabIndex = 0;
    frame.setAttribute("role", "group");
    frame.setAttribute("aria-label", "Table");
    table.replaceWith(frame);
    frame.append(table);
  }

  const toc = document.querySelector(".toc");
  if (toc && "IntersectionObserver" in window) {
    const links = new Map();
    for (const link of toc.querySelectorAll("a[href*='#']")) {
      const heading = document.getElementById(decodeURIComponent(link.hash.slice(1)));
      if (heading) links.set(heading, link);
    }
    const visible = new Set();
    const mark = () => {
      let current = null;
      for (const heading of links.keys()) {
        if (visible.has(heading)) {
          current = heading;
          break;
        }
      }
      // Between two headings the section above stays the current one.
      if (!current) {
        for (const heading of links.keys()) {
          if (heading.getBoundingClientRect().top < 120) current = heading;
        }
      }
      for (const [heading, link] of links) {
        if (heading === current) link.setAttribute("aria-current", "location");
        else link.removeAttribute("aria-current");
      }
    };
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) visible.add(entry.target);
          else visible.delete(entry.target);
        }
        mark();
      },
      { rootMargin: "-72px 0px -60% 0px" },
    );
    for (const heading of links.keys()) observer.observe(heading);
  }
})();
