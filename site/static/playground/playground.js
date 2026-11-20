// The fieldlink playground: one module, no dependencies.
//
// Every string that comes from the catalogue, an input or the WebAssembly
// response reaches the page through `textContent` or a DOM property, never as
// markup. A label that looks like a tag is shown as the text it is.

const JOB_ID = 'zaehlerwechsel';
const JOB_PATH = `jobs/${JOB_ID}.toml`;
const DEBOUNCE_MS = 150;

// The sample: the files of `catalog/example-msb`, as they are.
const CATALOG_TOML = `[catalogue]
name = "Beispielkatalog Messstellenbetrieb"

[nachweis.handwerksrolle]
subject = "firm"                                   # firm | person
label   = "Eintrag in der Handwerksrolle"
scopes  = ["elektrotechniker", "installateur-heizungsbauer"]   # optional
rule    = "DE-HwO-1-1"                             # optional; resolves to the citation index

[nachweis.installateurverzeichnis]
subject = "firm"
label   = "Eintrag im Installateurverzeichnis"
rule    = "DE-NAV-13-2"

[nachweis.elektrofachkraft]
subject = "person"
label   = "Elektrofachkraft (Erklärung des Arbeitgebers)"
scopes  = ["niederspannung"]
rule    = "DE-DGUV-V3-3"

# The least measure a photo needs to pass the check \`sharp\` (1–100000, default 100).
# The value is provisional: it separates the sample photos, and no set of real meter
# photos has been measured yet. Every stored photo keeps its measure, so the value
# can be set from the first photos taken in the field.
[check.sharp]
threshold = 100
`;

const JOB_TOML = `name      = "Zählerwechsel Strom"
result    = "device-change.v1"             # the shape of the result; the only one in this release
attempts  = 2                              # optional, 1–9, default 1: the failed visit that ends the job
prices    = ["done", "wasted-trip"]
retention = "messgeraet-5"                 # messgeraet-5 | werk-2 | bauwerk-5

[price_for]
accepted     = "done"                      # the item an accepted job earns
failed-visit = "wasted-trip"               # optional: the item a paid failed visit earns

[[requires.firm]]
nachweis = "handwerksrolle"
scope    = "elektrotechniker"

[[requires.firm]]
nachweis = "installateurverzeichnis"

[[requires.person]]
nachweis = "elektrofachkraft"
scope    = "niederspannung"

[[step]]
id    = "old-meter"
label = "Alten Zähler ablesen"

  [[step.capture]]
  id     = "old-serial"
  kind   = "scan"
  label  = "Zählernummer scannen"
  expect = "device.serial"                 # optional; the only fact in this release
  fills  = "old.serial"                    # the field of the result this capture fills

  [[step.capture]]
  id    = "old-reading"
  kind  = "reading"
  label = "Zählerstand"
  per   = "register"
  fills = "old.readings"

  [[step.capture]]
  id     = "old-photo"
  kind   = "photo"
  label  = "Foto des alten Zählers"
  checks = ["sharp"]                       # optional; vocabulary: sharp
  fills  = "old.photo"

[[step]]
id    = "new-meter"
label = "Neuen Zähler einbauen"

  [[step.capture]]
  id    = "new-serial"
  kind  = "scan"
  label = "Zählernummer scannen"
  fills = "new.serial"

  [[step.capture]]
  id    = "new-reading"
  kind  = "reading"
  label = "Zählerstand"
  per   = "register"
  fills = "new.readings"

  [[step.capture]]
  id     = "new-photo"
  kind   = "photo"
  label  = "Foto des neuen Zählers"
  checks = ["sharp"]
  fills  = "new.photo"

  [[step.capture]]
  id      = "marks"
  kind    = "choice"
  label   = "Eichmarken und Plomben"
  fills   = "seals"
  options = [
    { id = "intact",  label = "unversehrt" },
    { id = "damaged", label = "beschädigt" },
  ]

# The registers of a job that names none; a job's own registers win.
[[register]]
code = "1.8.0"
unit = "kWh"
`;

const REVIEW = { by: 'j.schmidt', on: '2026-11-02' };

const FIRM = {
  name: 'Elektro Meier GmbH',
  nachweise: [
    {
      kind: 'handwerksrolle',
      issuer: 'HWK Münster',
      number: '0815',
      valid_from: '2019-03-01',
      scopes: ['elektrotechniker'],
      review: REVIEW,
    },
    {
      kind: 'installateurverzeichnis',
      issuer: 'Stadtwerke Musterstadt Netz',
      valid_from: '2024-01-01',
      valid_until: '2027-12-31',
      review: REVIEW,
    },
  ],
};

const PERSON = {
  name: 'Kemal Aydın',
  nachweise: [
    {
      kind: 'elektrofachkraft',
      issuer: 'Elektro Meier GmbH',
      valid_from: '2025-06-01',
      scopes: ['niederspannung'],
      review: REVIEW,
    },
  ],
};

const DEVICE_SERIAL = '1ESY1160123456';
const REGISTERS = [
  { code: '1.8.1', unit: 'kWh' },
  { code: '1.8.2', unit: 'kWh' },
];
const NOBODY_PRESENT = 'nobody-present';

// The playground takes no real photo and no real signature; the digests stand
// in for the files a phone would have stored.
const PHOTO_DIGEST = `sha256:${'5a'.repeat(32)}`;
const SIGNATURE_DIGEST = `sha256:${'c3'.repeat(32)}`;

const SAMPLE_SERIAL = '1ESY1160777001';
const SAMPLE_READINGS = ['45210.5', '1200'];

const CHECK_LABELS = new Map([['sharp', 'scharf']]);

const SVG_NS = 'http://www.w3.org/2000/svg';
const ICONS = new Set(['yes', 'no', 'open', 'mark']);

const $ = (id) => document.getElementById(id);

const dom = {
  notice: $('notice'),
  source: $('source'),
  version: $('version'),
  reset: $('reset'),
  errors: $('errors'),
  jobName: $('job-name'),
  jobFacts: $('job-facts'),
  stepper: $('stepper'),
  step: $('step'),
  prev: $('prev'),
  next: $('next'),
  nobodyPresent: $('nobody-present'),
  nobodyPresentRow: $('nobody-present-row'),
  fill: $('fill'),
  clear: $('clear'),
  eligible: $('eligible'),
  complete: $('complete'),
  on: $('on'),
  withPerson: $('with-person'),
  has: new Map(
    ['handwerksrolle', 'installateurverzeichnis', 'elektrofachkraft'].map((kind) => [kind, $(`has-${kind}`)]),
  ),
  sumEligible: $('sum-eligible'),
  sumComplete: $('sum-complete'),
};

/** What the visitor has entered, by capture id. It outlives edits to the job type. */
const visit = {
  scan: new Map(),
  reading: new Map(),
  photo: new Map(),
  choice: new Map(),
  signature: new Map(),
};

const state = {
  wasm: null,
  compiledText: null,
  /** The last text that compiled, its job type and the catalogue version. */
  valid: null,
  step: 0,
  stepButtons: [],
  /** Focus targets of the step on screen: capture id (+ register or check) to element. */
  controls: new Map(),
  hints: new Map(),
  completeness: null,
  shown: { eligible: null, complete: null },
  timer: 0,
  nextId: 0,
};

// ── WebAssembly ──────────────────────────────────────────────────────────────

async function loadWasm() {
  const url = new URL('fieldlink.wasm', import.meta.url);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`fieldlink.wasm: HTTP ${response.status}`);
  let instance;
  try {
    ({ instance } = await WebAssembly.instantiateStreaming(response.clone(), {}));
  } catch {
    // A server that sends the wrong MIME type cannot stream; the bytes are still good.
    ({ instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {}));
  }
  return instance.exports;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8');

/** One request, one JSON response. */
function call(request) {
  const { memory, fl_alloc, fl_free, fl_call } = state.wasm;
  const input = encoder.encode(JSON.stringify(request));
  const ptr = fl_alloc(input.length) >>> 0;
  // The buffer is looked up after each call into the module: growing memory replaces it.
  new Uint8Array(memory.buffer, ptr, input.length).set(input);
  const packed = BigInt.asUintN(64, fl_call(ptr, input.length));
  const outPtr = Number(packed >> 32n);
  const outLen = Number(packed & 0xffff_ffffn);
  const text = decoder.decode(new Uint8Array(memory.buffer, outPtr, outLen).slice());
  fl_free(ptr, input.length);
  fl_free(outPtr, outLen);
  return JSON.parse(text);
}

// ── DOM helpers ──────────────────────────────────────────────────────────────

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function icon(name) {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('class', 'icon');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('focusable', 'false');
  const use = document.createElementNS(SVG_NS, 'use');
  use.setAttribute('href', `#i-${ICONS.has(name) ? name : 'open'}`);
  svg.append(use);
  return svg;
}

function freshId() {
  state.nextId += 1;
  return `f${state.nextId}`;
}

/** `2027-12-31` as `31.12.2027`. */
function germanDate(iso) {
  const parts = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(iso));
  return parts ? `${parts[3]}.${parts[2]}.${parts[1]}` : String(iso);
}

function text(value) {
  return typeof value === 'string' ? value : '';
}

// ── The compiled job type ────────────────────────────────────────────────────

/** A capture as the module sends it: flat, with the fields of its kind beside `kind`. */
function shapeCapture(raw) {
  const options = Array.isArray(raw.options) ? raw.options : [];
  const checks = Array.isArray(raw.checks) ? raw.checks : [];
  return {
    id: text(raw.id),
    label: text(raw.label),
    kind: text(raw.kind),
    checks: checks.map(text),
    options: options.map((option) => ({ id: text(option.id), label: text(option.label) })),
    expect: text(raw.expect),
    unless: text(raw.unless),
  };
}

function shapeJob(raw) {
  const steps = Array.isArray(raw.steps) ? raw.steps : [];
  return {
    id: text(raw.id),
    name: text(raw.name),
    steps: steps.map((step) => ({
      id: text(step.id),
      label: text(step.label),
      captures: (Array.isArray(step.captures) ? step.captures : []).map(shapeCapture),
    })),
  };
}

function files(jobText) {
  return [
    { path: 'catalog.toml', text: CATALOG_TOML },
    { path: JOB_PATH, text: jobText },
  ];
}

function compile() {
  const source = dom.source.value;
  if (source === state.compiledText) return;
  state.compiledText = source;

  const response = call({ op: 'compile', files: files(source) });
  const ok = response.ok;
  const job = ok && Array.isArray(ok.jobs) ? (ok.jobs.find((j) => j.id === JOB_ID) ?? ok.jobs[0]) : null;
  if (!job) {
    const errors = Array.isArray(response.errors) ? response.errors : [];
    showErrors(errors.length ? errors : [{ file: JOB_PATH, sentence: text(response.refused?.sentence) }]);
    return;
  }

  showErrors([]);
  const shaped = shapeJob(job);
  const changed = !state.valid || JSON.stringify(state.valid.job) !== JSON.stringify(shaped);
  state.valid = { text: source, job: shaped };
  // The fact is offered only where a signature of the job type names it.
  const waivable = shaped.steps.some((step) =>
    step.captures.some((capture) => capture.kind === 'signature' && capture.unless === NOBODY_PRESENT),
  );
  dom.nobodyPresentRow.hidden = !waivable;
  if (!waivable) dom.nobodyPresent.checked = false;
  dom.version.textContent = text(ok.version).replace(/^sha256:/, '').slice(0, 12) || '–';
  if (changed) {
    state.step = Math.min(state.step, Math.max(shaped.steps.length - 1, 0));
    renderPhone();
  }
}

// ── Compile errors ───────────────────────────────────────────────────────────

function showErrors(errors) {
  const list = el('ul');
  for (const error of errors) {
    const item = el('li');
    const line = Number.isInteger(error.line) ? error.line : null;
    const file = text(error.file);
    const place = [file, line].filter((part) => part !== null && part !== '').join(':');
    const where =
      file === JOB_PATH && line !== null ? el('button', 'place num', place) : el('span', 'place num', place);
    if (where.tagName === 'BUTTON') {
      where.type = 'button';
      where.title = 'Show this line';
      where.addEventListener('click', () => selectLine(line));
    }
    item.append(icon('no'), where, el('span', 'sentence', text(error.sentence)));
    list.append(item);
  }
  dom.errors.replaceChildren(...(errors.length ? [list] : []));
  dom.source.setAttribute('aria-invalid', errors.length ? 'true' : 'false');
}

function selectLine(line) {
  const value = dom.source.value;
  let start = 0;
  for (let n = 1; n < line; n += 1) {
    const end = value.indexOf('\n', start);
    if (end === -1) break;
    start = end + 1;
  }
  const end = value.indexOf('\n', start);
  dom.source.focus();
  dom.source.setSelectionRange(start, end === -1 ? value.length : end);
  const lineHeight = Number.parseFloat(getComputedStyle(dom.source).lineHeight);
  if (Number.isFinite(lineHeight)) dom.source.scrollTop = Math.max(0, (line - 4) * lineHeight);
}

// ── The phone ────────────────────────────────────────────────────────────────

function renderPhone() {
  const { job } = state.valid;
  dom.jobName.textContent = job.name;
  dom.jobFacts.textContent = `Zähler ${DEVICE_SERIAL}`;

  state.stepButtons = job.steps.map((step, index) => {
    const button = el('button', 'dot num');
    button.type = 'button';
    button.addEventListener('click', () => goToStep(index, true));
    const item = el('li');
    item.append(button);
    return { step, button, item };
  });
  dom.stepper.replaceChildren(...state.stepButtons.map((entry) => entry.item));
  renderStep();
}

function renderStep() {
  const { job } = state.valid;
  const step = job.steps[state.step];
  state.controls = new Map();
  state.hints = new Map();

  const nodes = [];
  if (step) {
    nodes.push(el('p', 'step-count num', `Schritt ${state.step + 1} von ${job.steps.length}`));
    const heading = el('h3', 'step-label', step.label);
    heading.tabIndex = -1;
    nodes.push(heading);
    for (const capture of step.captures) nodes.push(renderCapture(capture));
  }
  dom.step.replaceChildren(...nodes);
  dom.prev.disabled = state.step <= 0;
  dom.next.disabled = state.step >= job.steps.length - 1;
  paintProgress();
}

function goToStep(index, focusHeading) {
  if (!state.valid) return;
  const last = state.valid.job.steps.length - 1;
  state.step = Math.min(Math.max(index, 0), Math.max(last, 0));
  renderStep();
  if (focusHeading) dom.step.querySelector('.step-label')?.focus();
}

function hintFor(capture, described) {
  const hint = el('p', 'hint');
  hint.id = freshId();
  hint.hidden = true;
  for (const control of described) control.setAttribute('aria-describedby', hint.id);
  state.hints.set(capture.id, hint);
  return hint;
}

function textField(labelText, value, onInput) {
  const field = el('div', 'field');
  const input = el('input');
  input.type = 'text';
  input.id = freshId();
  input.value = value;
  input.autocomplete = 'off';
  input.spellcheck = false;
  input.setAttribute('autocapitalize', 'off');
  input.addEventListener('input', () => {
    onInput(input.value);
    schedule();
  });
  const label = el('label', '', labelText);
  label.htmlFor = input.id;
  field.append(label, input);
  return { field, input };
}

function checkRow(labelText, checked, onChange) {
  const label = el('label', 'check');
  const input = el('input');
  input.type = 'checkbox';
  input.checked = checked;
  input.addEventListener('change', () => {
    onChange(input.checked);
    schedule();
  });
  label.append(input, el('span', '', labelText));
  return { label, input };
}

function group(capture) {
  const fieldset = el('fieldset', `capture ${capture.kind}`);
  fieldset.append(el('legend', '', capture.label));
  return fieldset;
}

function renderCapture(capture) {
  switch (capture.kind) {
    case 'scan':
      return renderScan(capture);
    case 'reading':
      return renderReading(capture);
    case 'photo':
      return renderPhoto(capture);
    case 'choice':
      return renderChoice(capture);
    case 'signature':
      return renderSignature(capture);
    default:
      return el('p', 'capture', capture.label);
  }
}

function renderScan(capture) {
  const { field, input } = textField(capture.label, visit.scan.get(capture.id) ?? '', (value) =>
    visit.scan.set(capture.id, value),
  );
  field.classList.add('capture', 'scan');
  input.classList.add('num');
  state.controls.set(capture.id, input);
  field.append(hintFor(capture, [input]));
  return field;
}

function renderReading(capture) {
  const fieldset = group(capture);
  if (!visit.reading.has(capture.id)) visit.reading.set(capture.id, new Map());
  const values = visit.reading.get(capture.id);
  const inputs = REGISTERS.map(({ code: register }, index) => {
    const { field, input } = textField(`Zählwerk ${register}`, values.get(register) ?? '', (value) =>
      values.set(register, value),
    );
    input.inputMode = 'decimal';
    input.classList.add('num');
    if (index === 0) state.controls.set(capture.id, input);
    state.controls.set(`${capture.id}\n${register}`, input);
    fieldset.append(field);
    return input;
  });
  fieldset.append(hintFor(capture, inputs));
  return fieldset;
}

function renderPhoto(capture) {
  const fieldset = group(capture);
  if (!visit.photo.has(capture.id)) visit.photo.set(capture.id, { taken: false, findings: new Map(), kept: '' });
  const photo = visit.photo.get(capture.id);

  const details = el('div', 'details');
  const reason = textField('Trotzdem verwenden, weil …', photo.kept, (value) => {
    photo.kept = value;
  });
  const failed = () => capture.checks.some((check) => photo.findings.get(check) !== true);
  const reveal = () => {
    details.hidden = !photo.taken || capture.checks.length === 0;
    reason.field.hidden = !failed();
  };

  const taken = checkRow('Foto aufgenommen', photo.taken, (checked) => {
    photo.taken = checked;
    reveal();
  });
  state.controls.set(capture.id, taken.input);
  fieldset.append(taken.label);

  const described = [taken.input];
  for (const check of capture.checks) {
    const row = checkRow(CHECK_LABELS.get(check) ?? check, photo.findings.get(check) === true, (checked) => {
      photo.findings.set(check, checked);
      reveal();
    });
    state.controls.set(`${capture.id}\n${check}`, row.input);
    described.push(row.input);
    details.append(row.label);
  }
  details.append(reason.field);
  reveal();
  fieldset.append(details, hintFor(capture, described));
  return fieldset;
}

function renderChoice(capture) {
  const fieldset = group(capture);
  const name = freshId();
  const radios = capture.options.map((option, index) => {
    const label = el('label', 'check');
    const input = el('input');
    input.type = 'radio';
    input.name = name;
    input.value = option.id;
    input.checked = visit.choice.get(capture.id) === option.id;
    input.addEventListener('change', () => {
      if (input.checked) visit.choice.set(capture.id, option.id);
      schedule();
    });
    label.append(input, el('span', '', option.label));
    fieldset.append(label);
    if (index === 0) state.controls.set(capture.id, input);
    return input;
  });
  // A group's focus stop is its checked radio, so that is where a jump lands.
  const chosen = radios.find((radio) => radio.checked);
  if (chosen) state.controls.set(capture.id, chosen);
  fieldset.append(hintFor(capture, radios));
  return fieldset;
}

function renderSignature(capture) {
  const fieldset = group(capture);
  const row = checkRow('unterschrieben', visit.signature.get(capture.id) === true, (checked) =>
    visit.signature.set(capture.id, checked),
  );
  state.controls.set(capture.id, row.input);
  fieldset.append(row.label, hintFor(capture, [row.input]));
  return fieldset;
}

/** Step markers and inline hints follow the last completeness answer. */
function paintProgress() {
  const items = Array.isArray(state.completeness?.items) ? state.completeness.items : [];
  const known = state.completeness !== null && 'complete' in state.completeness;

  state.stepButtons.forEach(({ step, button }, index) => {
    const done = known && !items.some((item) => item.step === step.id);
    const current = index === state.step;
    button.replaceChildren(done ? icon('yes') : el('span', '', String(index + 1)));
    button.dataset.state = done ? 'yes' : 'open';
    if (current) button.setAttribute('aria-current', 'step');
    else button.removeAttribute('aria-current');
    button.setAttribute('aria-label', `Schritt ${index + 1}: ${step.label}, ${done ? 'vollständig' : 'offen'}`);
  });

  // A sentence names its step first; beside the control, under the step's heading, it need not.
  const named = `${text(state.valid?.job.steps[state.step]?.label)}: `;
  for (const [captureId, hint] of state.hints) {
    // A capture that is simply missing needs no remark beside its empty control.
    const sentences = items
      .filter((item) => item.capture === captureId && item.code !== 'missing')
      .map((item) => text(item.sentence))
      .map((sentence) => (sentence.startsWith(named) ? sentence.slice(named.length) : sentence));
    hint.textContent = sentences.join(' ');
    hint.hidden = sentences.length === 0;
  }
}

// ── Inputs to the two questions ──────────────────────────────────────────────

function parties() {
  const held = (holder) => ({
    name: holder.name,
    nachweise: holder.nachweise.filter((nachweis) => dom.has.get(nachweis.kind)?.checked),
  });
  return { firm: held(FIRM), person: held(PERSON) };
}

function facts() {
  return {
    device: { serial: DEVICE_SERIAL },
    registers: REGISTERS,
    facts: dom.nobodyPresent.checked ? [NOBODY_PRESENT] : [],
  };
}

function evidence(job) {
  const captures = new Map();
  for (const step of job.steps) {
    for (const capture of step.captures) {
      const captured = captureEvidence(capture);
      if (captured) captures.set(capture.id, captured);
    }
  }
  return { captures: Object.fromEntries(captures) };
}

function captureEvidence(capture) {
  switch (capture.kind) {
    case 'scan': {
      const scan = (visit.scan.get(capture.id) ?? '').trim();
      return scan ? { scan } : null;
    }
    case 'reading': {
      const values = visit.reading.get(capture.id) ?? new Map();
      const reading = REGISTERS.map(({ code }) => [code, (values.get(code) ?? '').trim()]).filter(
        ([, value]) => value !== '',
      );
      return reading.length ? { reading: Object.fromEntries(reading) } : null;
    }
    case 'photo': {
      const photo = visit.photo.get(capture.id);
      if (!photo?.taken) return null;
      const findings = capture.checks.map((check) => [check, photo.findings.get(check) === true]);
      const failed = findings.some(([, passed]) => !passed);
      const kept = failed && photo.kept.trim() !== '' ? photo.kept : null;
      return { photo: { digest: PHOTO_DIGEST, findings: Object.fromEntries(findings), kept } };
    }
    case 'choice': {
      const choice = visit.choice.get(capture.id);
      return choice ? { choice } : null;
    }
    case 'signature':
      return visit.signature.get(capture.id) === true ? { signature: { digest: SIGNATURE_DIGEST } } : null;
    default:
      return null;
  }
}

// ── The two answers ──────────────────────────────────────────────────────────

function verdict(region, summary, stateName, word, body) {
  const head = el('p', 'verdict-head');
  head.append(icon(stateName), el('span', '', word));
  region.dataset.state = stateName;
  region.replaceChildren(head, ...body);

  const link = summary.parentElement;
  link.dataset.state = stateName;
  link.querySelector('svg')?.remove();
  link.prepend(icon(stateName));
  summary.textContent = word;
}

function sentenceList(sentences) {
  const list = el('ul', 'sentences');
  for (const sentence of sentences) list.append(el('li', '', text(sentence)));
  return list;
}

/** A refusal or an unexpected response, said in the answer's place. */
function unanswered(response) {
  const errors = Array.isArray(response?.errors) ? response.errors : [];
  const sentences = response?.refused ? [response.refused.sentence] : errors.map((error) => error.sentence);
  return sentences.length ? [sentenceList(sentences)] : [];
}

function showEligible(response) {
  const region = dom.eligible;
  if (response === null) {
    verdict(region, dom.sumEligible, 'open', 'Keine Antwort', [sentenceList(['Bitte einen Stichtag angeben.'])]);
  } else if (response.eligible === true) {
    verdict(region, dom.sumEligible, 'yes', 'Ja', []);
  } else if (response.eligible === false) {
    const reasons = Array.isArray(response.reasons) ? response.reasons : [];
    const body = [sentenceList(reasons.map((reason) => reason.sentence))];
    if (response.from) body.push(el('p', 'from num', `Frühestens ab ${germanDate(response.from)}.`));
    verdict(region, dom.sumEligible, 'no', 'Nein', body);
  } else {
    verdict(region, dom.sumEligible, 'open', 'Keine Antwort', unanswered(response));
  }
}

/** The marks of an answer as a list, or nothing: a mark is given whether or not the visit is complete. */
function markList(response) {
  const marks = Array.isArray(response.marks) ? response.marks : [];
  if (marks.length === 0) return [];
  const list = el('ul', 'sentences marks');
  for (const mark of marks) {
    const item = el('li');
    item.append(icon('mark'), el('span', '', text(mark.sentence)));
    list.append(item);
  }
  return [list];
}

function showComplete(response) {
  const region = dom.complete;
  if (response.complete === true) {
    verdict(region, dom.sumComplete, 'yes', 'Fertig', markList(response));
  } else if (response.complete === false) {
    const items = Array.isArray(response.items) ? response.items : [];
    const list = el('ol', 'sentences items');
    for (const item of items) {
      const row = el('li');
      if (findStep(item) === -1) {
        row.textContent = text(item.sentence);
      } else {
        const jump = el('button', 'jump', text(item.sentence));
        jump.type = 'button';
        jump.addEventListener('click', () => focusItem(item));
        row.append(jump);
      }
      list.append(row);
    }
    verdict(region, dom.sumComplete, 'open', 'Noch nicht fertig', [list, ...markList(response)]);
  } else {
    verdict(region, dom.sumComplete, 'open', 'Keine Antwort', unanswered(response));
  }
}

function findStep(item) {
  return state.valid.job.steps.findIndex(
    (step) => step.id === item.step && step.captures.some((capture) => capture.id === item.capture),
  );
}

function focusItem(item) {
  const index = findStep(item);
  if (index === -1) return;
  if (index !== state.step) goToStep(index, false);
  const control =
    state.controls.get(`${item.capture}\n${item.register ?? item.check}`) ?? state.controls.get(item.capture);
  if (!control) return;
  control.focus();
  control.scrollIntoView({ block: 'center' });
}

function decide() {
  if (!state.valid) return;
  const { job } = state.valid;
  const catalogue = files(state.valid.text);

  const on = dom.on.value;
  const eligible = on
    ? call({ op: 'eligible', files: catalogue, job: job.id, parties: parties(), on, person: dom.withPerson.checked })
    : null;
  const eligibleKey = JSON.stringify(eligible);
  // A live region speaks whenever it changes, so an unchanged answer is left alone.
  if (eligibleKey !== state.shown.eligible) {
    state.shown.eligible = eligibleKey;
    showEligible(eligible);
  }

  const complete = call({ op: 'complete', files: catalogue, job: job.id, facts: facts(), evidence: evidence(job) });
  const completeKey = JSON.stringify(complete);
  state.completeness = complete;
  if (completeKey !== state.shown.complete) {
    state.shown.complete = completeKey;
    showComplete(complete);
  }
  paintProgress();
}

function refresh() {
  window.clearTimeout(state.timer);
  if (!state.wasm) return;
  try {
    compile();
    decide();
  } catch (error) {
    notice(['The playground stopped: ', String(error?.message ?? error)]);
  }
}

function schedule() {
  window.clearTimeout(state.timer);
  state.timer = window.setTimeout(refresh, DEBOUNCE_MS);
}

// ── Sample visit ─────────────────────────────────────────────────────────────

function clearVisit() {
  for (const values of Object.values(visit)) values.clear();
}

function fillVisit() {
  clearVisit();
  for (const step of state.valid.job.steps) {
    for (const capture of step.captures) {
      if (capture.kind === 'scan') {
        visit.scan.set(capture.id, capture.expect ? DEVICE_SERIAL : SAMPLE_SERIAL);
      } else if (capture.kind === 'reading') {
        visit.reading.set(capture.id, new Map(REGISTERS.map((r, i) => [r.code, SAMPLE_READINGS[i] ?? '0'])));
      } else if (capture.kind === 'photo') {
        visit.photo.set(capture.id, {
          taken: true,
          findings: new Map(capture.checks.map((check) => [check, true])),
          kept: '',
        });
      } else if (capture.kind === 'choice' && capture.options.length) {
        visit.choice.set(capture.id, capture.options[0].id);
      } else if (capture.kind === 'signature') {
        visit.signature.set(capture.id, true);
      }
    }
  }
}

// ── Start ────────────────────────────────────────────────────────────────────

/** Parts alternate between prose and code: `['Run ', 'just wasm', '.']`. */
function notice(parts) {
  dom.notice.replaceChildren(...parts.map((part, index) => (index % 2 ? el('code', '', part) : part)));
  dom.notice.hidden = false;
}

function start() {
  dom.source.value = JOB_TOML;
  dom.withPerson.addEventListener('change', () => {
    dom.has.get('elektrofachkraft').disabled = !dom.withPerson.checked;
  });

  dom.source.addEventListener('input', schedule);
  for (const control of [dom.on, dom.withPerson, dom.nobodyPresent, ...dom.has.values()]) {
    control.addEventListener('input', schedule);
  }
  dom.prev.addEventListener('click', () => goToStep(state.step - 1, true));
  dom.next.addEventListener('click', () => goToStep(state.step + 1, true));
  dom.reset.addEventListener('click', () => {
    dom.source.value = JOB_TOML;
    refresh();
  });
  dom.fill.addEventListener('click', () => {
    if (!state.valid) return;
    fillVisit();
    renderStep();
    refresh();
  });
  dom.clear.addEventListener('click', () => {
    if (!state.valid) return;
    clearVisit();
    dom.nobodyPresent.checked = false;
    renderStep();
    refresh();
  });

  loadWasm().then(
    (exports) => {
      state.wasm = exports;
      refresh();
    },
    () => notice(['The playground needs fieldlink.wasm. Run ', 'just wasm', '.']),
  );
}

start();
