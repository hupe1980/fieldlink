// The Akte verifier: reads a bundle in this tab and hands its bytes to the fieldlink
// module's `fl_verify`. Nothing leaves the page; every value is shown as text.
//
// The same script runs inline in the saved single file, where the module comes from
// the element `#module` (base64) instead of the network.

const MAX_BYTES = 64 * 1024 * 1024;

const $ = (id) => document.getElementById(id);

const words = {
  notAFile: 'Das ist keine Datei.',
  noWasm: 'Dieser Browser kann die Prüfung nicht ausführen (WebAssembly fehlt).',
  tooLarge: 'Die Datei ist größer als 64 MB.',
  noModule: 'Das Prüfmodul ließ sich nicht laden.',
  noMemory: 'Für diese Datei reicht der Speicher der Prüfung nicht. Bitte den Browser neu laden oder fieldlink record verify nutzen.',
  ok: 'stimmt',
  skipped: 'nicht geprüft',
};

/** The module's exports, once loaded. */
let wasm = null;

async function loadModule() {
  if (typeof WebAssembly !== 'object' || typeof WebAssembly.instantiate !== 'function') {
    throw new Error(words.noWasm);
  }
  const inline = document.getElementById('module');
  let bytes;
  if (inline) {
    const text = inline.textContent.replace(/\s+/g, '');
    bytes = Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
  } else {
    const response = await fetch(new URL('../playground/fieldlink.wasm', import.meta.url));
    if (!response.ok) throw new Error(words.noModule);
    bytes = new Uint8Array(await response.arrayBuffer());
  }
  const { instance } = await WebAssembly.instantiate(bytes, {});
  return instance.exports;
}

/** Copies bytes into the module's memory; returns the pointer, 0 when there is none. */
function put(bytes) {
  const ptr = wasm.fl_alloc(bytes.length);
  if (ptr === 0 && bytes.length > 0) return 0;
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  return ptr;
}

/** The verdict of `bundle` (bytes) against the keys text; `null` when the module had no
 * memory for it. */
function verify(bundle, keysText) {
  const keys = new TextEncoder().encode(keysText);
  const bundlePtr = put(bundle);
  if (bundlePtr === 0) return null;
  const keysPtr = put(keys);
  if (keysPtr === 0 && keys.length > 0) {
    wasm.fl_free(bundlePtr, bundle.length);
    return null;
  }
  const packed = wasm.fl_verify(bundlePtr, bundle.length, keysPtr, keys.length);
  wasm.fl_free(bundlePtr, bundle.length);
  wasm.fl_free(keysPtr, keys.length);
  if (packed === 0n) return null;
  const out = Number(packed >> 32n);
  const len = Number(packed & 0xffffffffn);
  const text = new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, out, len));
  wasm.fl_free(out, len);
  return JSON.parse(text);
}

function refuse(sentence) {
  const box = $('refusal');
  box.textContent = sentence;
  box.hidden = false;
}

function clearRefusal() {
  $('refusal').hidden = true;
  $('refusal').textContent = '';
}

function size(bytes) {
  if (bytes === null || bytes === undefined) return '–';
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toLocaleString('de-DE', { maximumFractionDigits: 1 })} kB`;
  return `${(kb / 1024).toLocaleString('de-DE', { maximumFractionDigits: 1 })} MB`;
}

function created(at) {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return at;
  return new Intl.DateTimeFormat('de-DE', {
    timeZone: 'Europe/Berlin',
    day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit',
  }).format(date);
}

function show(verdict) {
  // Only a published key confirms; no key list is a warning, a key not on the list a
  // refusal.
  const state = !verdict.valid || verdict.trust === 'unknown-key'
    ? 'no'
    : verdict.trust === 'trusted' ? 'yes' : 'warn';
  const mark = { yes: '✓', no: '✗', warn: '!' }[state];
  $('verdict').dataset.state = state;
  $('verdict-mark').textContent = mark;
  $('verdict-text').textContent = verdict.sentence;
  const job = verdict.job;
  $('job').textContent = job
    ? `Akte ${job.reference} · ${job.type_label} · erstellt am ${created(verdict.created_at)}`
    : '';
  const answers = verdict.answers;
  $('answers').hidden = !answers;
  for (const key of ['allowed', 'done', 'owed']) {
    $(`a-${key}`).textContent = answers ? answers[key].sentence : '';
  }
  const rows = $('files');
  rows.replaceChildren();
  for (const check of verdict.checks) {
    const tr = document.createElement('tr');
    const name = document.createElement('td');
    const code = document.createElement('code');
    code.textContent = check.subject;
    name.append(code);
    const bytes = document.createElement('td');
    bytes.className = 'num';
    bytes.textContent = size(check.bytes);
    const result = document.createElement('td');
    result.dataset.state = check.ok === true ? 'yes' : check.ok === false ? 'no' : 'none';
    result.textContent = check.ok === true
      ? `✓ ${words.ok}`
      : check.ok === false ? `✗ ${check.sentence}` : `– ${words.skipped}`;
    tr.append(name, bytes, result);
    rows.append(tr);
  }
  $('fingerprint').textContent = verdict.fingerprint ?? '–';
  $('result').hidden = false;
}

async function check(file) {
  clearRefusal();
  if (!(file instanceof Blob) || (file.size === 0 && !file.name)) {
    refuse(words.notAFile);
    return;
  }
  if (file.size > MAX_BYTES) {
    refuse(words.tooLarge);
    return;
  }
  if (!wasm) {
    refuse(words.noWasm);
    return;
  }
  let bytes;
  try {
    bytes = new Uint8Array(await file.arrayBuffer());
  } catch {
    refuse(words.notAFile);
    return;
  }
  const verdict = verify(bytes, $('keys').value);
  if (verdict === null) {
    refuse(words.noMemory);
    return;
  }
  show(verdict);
}

function start() {
  const drop = $('drop');
  const input = $('bundle');
  input.addEventListener('change', () => {
    if (input.files.length > 0) check(input.files[0]);
    input.value = '';
  });
  drop.addEventListener('dragover', (event) => {
    event.preventDefault();
    drop.classList.add('over');
  });
  drop.addEventListener('dragleave', () => drop.classList.remove('over'));
  drop.addEventListener('drop', (event) => {
    event.preventDefault();
    drop.classList.remove('over');
    const item = event.dataTransfer?.items?.[0];
    const entry = item?.webkitGetAsEntry?.();
    const file = event.dataTransfer?.files?.[0];
    if (!file || (entry && entry.isDirectory)) {
      clearRefusal();
      refuse(words.notAFile);
      return;
    }
    check(file);
  });
  $('keys-file').addEventListener('change', async (event) => {
    const file = event.target.files[0];
    if (file) $('keys').value = await file.text();
    event.target.value = '';
  });
  $('again').addEventListener('click', () => {
    $('result').hidden = true;
    clearRefusal();
    input.focus();
  });
}

start();
loadModule().then(
  (exports) => { wasm = exports; },
  (error) => {
    wasm = null;
    refuse(error.message === words.noWasm ? words.noWasm : words.noModule);
  },
);
