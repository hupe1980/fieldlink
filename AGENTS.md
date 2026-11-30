# AGENTS.md

Instructions for every coding agent (and person) working in this repository.
`README.md` says what fieldlink is. It is not restated here.

## Language

Mandatory.

**English** for everything developers read: identifiers, file names, tables,
columns, API routes, config keys, comments, doc comments, docs, commit
messages, log lines, and test names.

**German** for everything a user can see. That includes labels, headings,
navigation, placeholders, help text, validation and error messages,
notifications, empty states, dialogs, and the customer's appointment pages.
Dates, numbers and money follow German conventions (`31.12.2026`,
`1.234,56 €`).

- **Staff text says „du"**: the Desk, the Monteur's app, refusals, readiness
  blockers, rule findings. A firm is addressed as a firm, in the plural
  („ihr"): the offer page, the offer e-mail, the partner workspace.
- **Customer text follows the Auftraggeber's `anrede`** (`sie`, the default,
  or `du`): letters, messages, the appointment and summary pages. Write both
  forms out; German does not turn one into the other by rule.
- **Statutory texts keep their wording** whatever is chosen: a notice a law
  prescribes protects only verbatim.
- Prefer wording that needs neither form („Bitte … angeben"). `cargo xtask
  check-anrede` refuses a stray „Sie".

- The split is **user-facing vs. internal**, not frontend vs. backend. A
  service's text that reaches a screen unchanged is user-facing: a rule
  finding's message, a refusal's `detail`, a readiness blocker, an appointment
  page. It is German wherever it is produced.
- Machine-readable identifiers stay English: problem `type` URIs, error codes,
  rule ids (`DE-NAV-13-2`), event types, enum wire values.
- German domain terms keep their German names in English prose and in
  identifiers where English has no exact word: `Gutschrift`, `Nachweis`,
  `Abnahme`, `Fehlfahrt`, `Netzbetreiber`, `Messstellenbetreiber`.
- The web apps are German first. Each app's `src/i18n/en.ts` is a complete
  translation of its `de.ts`, never the other way round.
- Do not translate code or docs into German. Translate stray German in code,
  comments or docs into English when you touch it (the exceptions above stay).
- Answer the user in their language; write the artifacts by these rules.

## Comments and docs

Concise. No essays.

- Comment the *why* the code cannot say (a constraint, a statute, a
  workaround), never the *what*.
- Doc comments: one line stating the contract; longer only for a public
  interface whose contract is not obvious.
- Docs and comments state the current truth. No history ("used to"), no
  backlog, TODO lists, "future work" or "next steps". Change is recorded in
  commit messages and PR descriptions.
- Prefer updating an existing Markdown file to creating one.

## Build and test

- `just ci` is the bar for every change; `just db-up` first for the database tests.
- `just dev` runs the service in development mode at <http://127.0.0.1:8080/dev>.
- `just openapi` after a change to a route or an API type; `FIELDLINK_BLESS=1` on
  the event road test after a meant change to an `appointment@1` sample.
- `SCREENSHOTS=1 npm --prefix web run e2e -- screenshots` against `just dev`
  renews the pictures of the README and the site.

## Boundaries

- Never commit a secret, a signing key or a `*_FEEDBACK.md`; never point a tracked
  file into the local planning trees (`.gitignore` names them).
- `schemas/contracts/` is a copy of the Open Utility Stack's contracts: change it
  only by copying the stack's file (`just contracts` compares them).
- Published crates (`fieldlink-core`, `fieldlink`) name no stack contract; the
  mapping onto role contracts lives in the service.
- No MCP tool writes. No event carries a person's words or an address.
