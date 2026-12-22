# fieldlink-web

The fieldlink screens. They are German first; `src/i18n/en.ts` is a complete
translation of `de.ts`, file for file under `src/i18n/de` and `src/i18n/en`.

The screens reach the service only through its documented HTTP interface.
`src/api/schema.d.ts` is generated from
[`services/fieldlinkd/openapi.json`](../services/fieldlinkd/openapi.json), so a
path or field the document lacks does not type-check.

`fieldlinkd` serves the build in `dist` and picks the document by path:
`just dev` builds it and runs the service on <http://127.0.0.1:8080>.
The build writes a Brotli and a gzip copy next to every text file and the module,
and the service sends the one the browser takes. What is under `assets/` is named
by its content and cached for a year; everything else, the documents and
`fieldlink.wasm` among them, is revalidated by its digest and costs a `304` when
unchanged. react-aria's own strings are kept in German and English only.

## Four entries

One build, four documents. The three light entries are opened on phones over
mobile networks: they use React, the generated client and plain elements
(`src/lite`), and import neither the router nor the component library.

| Entry | Document | Paths | What it is |
|---|---|---|---|
| main | `index.html` | `/desk…`, `/f…`, `/dev…` | the coordinator's Desk (with Abnahme, Abrechnung, each job's record and the disputes of failed visits), the firm's workspace (with its statements and records), the development pages |
| offer | `offer.html` | `/a/<key>` | the firm's offer page |
| field | `einsatz.html` | `/einsatz…` | the Monteur's field app (`src/field`, „Einsatz" on screen): the day, a job, one capture per screen, „Geht nicht" |
| household | `termin.html` | `/t/<key>` | the household's appointment page (`src/termin`): the day, the calendar entry, a wish for other days |

`npm run budget` measures the gzipped script each entry loads before its first
screen (the entry and its static imports) and fails above the budget: **120 kB**
for the offer page and the household page, **150 kB** for the field app, **250 kB** for the main entry, whose
screens add their own chunks on demand. What is imported on demand
is not counted: the English words, the offer's confirmations, the development
line, and the field app's development helpers.

Route chunks of the main entry are measured by what each adds beyond the main
entry and its frame (the Desk's shell, the firm's workspace): **60 kB** each for
`abnahme` (`/desk/abnahme`), `record` (`/desk/auftraege/<id>/akte`, `/f/akte/<id>`)
and `firm-abrechnung` (`/f/abrechnung`, `/f/abrechnung/<id>`), **70 kB** for
`abrechnung` (`/desk/abrechnung`, `/desk/abrechnung/<id>`), which loads the shared
table and select.

The budgets are guards against growth nobody noticed, not targets. What users
feel is held by the web vitals of the throttled profile (`e2e/perf.spec.ts`). The
offer page and the field app stay lean by design, so
that a phone paints them quickly; the Desk and the firm's workspace use the
shared components wherever they serve the reader better.

## The stack's design

The screens look and behave like the Open Utility Stack's other platforms. Its
generated `stack.css` and `Icon.tsx` are copied whole into `src/ui/`; `just design`
compares them with the stack's checkout beside fieldlink, and `npm run guards` holds
the rest:

- `src/ui/tokens.css` adds only what the stack has no token for (spacing, touch
  sizes, a control border at 3:1, the accent tint, a scrim, the roles of type) and
  redefines no stack token. No other style writes a raw colour, duration or font
  size, a weight other than 400 and 600, or letter-spacing.
- The Desk reads at the stack's ramp. The light entries mark `<html data-entry="lite">`
  and read at the page sizes of `tokens.css`, as phones are read outdoors.
- A status is its word, the stack's icon and its tint (`Status`, `Band`):
  `critical`, `soon`, `done`, `info`, or grey text in an outline.
- A reversible action happens at once and offers „Rückgängig" for ten seconds
  (`src/ui/undo.tsx`); one without an inverse route holds its request until the
  window closes or the page hides. Only what leaves the house, takes access away or
  destroys the only copy of evidence asks first, and the question names what goes out.
- ⌘K or Ctrl K opens the palette of areas and commands; `?` lists the keys and holds
  the language and the scheme (system, light, dark). An `aria-label` always comes
  from the catalogue.
- `/dev/gallery` shows every component in every state (`?theme=light|dark`);
  `e2e/gallery.spec.ts` reads it with axe in light, dark and more contrast, and every
  screen of the end-to-end roads is read in those three too.

A firm's office and a Monteur come in by a link whose key is in the address's
fragment (`/f#flf_…`, `/einsatz#flm_…`). `src/api/link.ts` stores it, takes it out
of the address and sends it as a bearer token; a `401` forgets it.

## The field app and the domain module

The field worker can open a job from the assigned list or by its reference.
The pinned catalogue provides step labels, capture kinds and allowed endings.
Short text and choice controls serve ordinary observations. Commissioning accepts
a signed record file and shows a summary. The Desk can fetch the immutable result
by visit. The mixed sample deployment also supports a site without a street or
customer name.

Run `FIELDLINK_PROFILE_E2E=1 just e2e` against a fresh `just dev` instance to
require repair, commissioning and inspection coverage in Chromium.

The field app opens jobs by assigned reference and offers scanning for assigned meters.
Each job’s catalogue supplies the steps, labels and capture types. The browser
uses the service’s WebAssembly functions for completeness, photo measurement
and validation of a selected commissioning record. `just wasm` builds the
module to `public/fieldlink.wasm` (not committed); `src/field/domain.ts`
fetches `/fieldlink.wasm` once the day is on the screen, never before the first
screen. The policy allows this with `script-src 'self' 'wasm-unsafe-eval'`.
Without the module the tests that need it are skipped and say so; the field app itself
then shows no sharpness bar and offers „Erneut versuchen" where „Fertig" would be
decided. The service decides again in every case.

A visit’s draft lives in `sessionStorage` under its visit ID so the technician
can resume after opening the phone camera. The draft holds the typed values,
photo digests and a validated device envelope. Ending the visit clears it. The
service requires connectivity to start and submit a visit.

## Scripts

Install once with `just web-install` (`npm ci`; packages run no install script).

| Script | What it does |
|---|---|
| `npm run dev` | Vite on port 5173, with `/api` proxied to a service on `http://127.0.0.1:8080` (`FIELDLINK_API` overrides it). |
| `npm run dev:mock` | The same without a service: a mock answers in the browser (see below). |
| `npm run check` | Types, lint, unit tests, the scripts' own tests, the guards, the generated client, the build and the budget. `just web-check` runs it after `npm audit`. |
| `npm run budget` | Each entry's script against its budget, from the build in `dist`. |
| `npm run guards` | No markup or code from a string, no other origin, no request for the device's location, the script policy, and no router or component library behind a light entry. Each rule is first seen to fail on a fixture. |
| `npm run e2e` | Playwright against a running service in development mode: `just dev`, then `just e2e`. `E2E_BASE_URL` overrides the address. The run empties that service's data. Chromium gets a camera that needs nobody; it shows the sample photo of the old meter. `e2e/perf.spec.ts` loads Abnahme, the record, a statement, the firm's statements and the field app's day three times each on a slowed phone (CPU ×4, „Slow 4G", no cache) and prints each median web vital beside its budget. |
| `npm run gen:api` | Writes `src/api/schema.d.ts` from the OpenAPI document; `check:api` fails when the file differs. |

`FIELDLINK_PROFILE_E2E=1 npm run e2e -- profiles` exercises the mixed catalogue
on a 360-pixel phone and requires every profile fixture. It checks the firm’s
site assignment, the technician’s capture screens, immutable receiver results
and the separation of internal evidence from the signed archive.

`SCREENSHOTS=1 npm run e2e -- screenshots` rewrites the screenshots in
`site/static/screenshots`.

## The mock

`src/mocks` answers every route of the interface in the browser (`dev:mock`) and
in the unit tests, typed from the generated client. It decides as the service
does where a screen depends on it: completeness of a submission, outcomes and
attempts, a person's eligibility, the address rule of a subscription, the retry
schedule. A photo is measured by the name its file carries: `…unscharf…` gives
31, `…dunkel…` gives 240 at brightness 22, anything else 412, against the
threshold 100; keeping is allowed from the third upload of a capture.

`localStorage["fieldlink.mock.scenario"]` bends the world:

| Scenario | Effect |
|---|---|
| `not-eligible` | the firm's register entry ends before the package's last due day |
| `production` | no development mode: the token must be entered, the development routes answer `404` |
| `revoked-link` | every link key is refused, as after the office revoked it |
| `offline` | every request fails as a lost connection does |
| `money` | an empty world starts with four weeks of statements: one paid, one sealed with 500 lines and two line objections, one in review, one open, a second firm, and a statement the pass could not seal |

An address with `fail` in it answers a delivery with `500`, one with `gone` with
`410`. `src/mocks/seed.ts` walks the road to a taken package, an assigned street, a
started, submitted or failed visit, for tests and for looking at a screen.

Acceptance and statements follow the clock: a submission gets its notice and
its date (ten working days in Nordrhein-Westfalen), the clock's pass accepts it
the day after, and seals each week four working days after its Sunday. A job
whose reference leaves 18 when divided by 20 (`PM-4718`) is the sample. Bundles
are small ZIPs of stored entries; a third at once is refused with `503`.
`POST /api/v1/dev/play` walks the road by the mock's own functions.
