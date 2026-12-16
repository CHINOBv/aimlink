// aimlink configuration UI: state, API calls, bindings panel, tuning controls.
import { createGamepad, isWebGLAvailable, PARTS } from './gamepad.js';

/* ------------------------------------------------------------------ */
/* State                                                              */
/* ------------------------------------------------------------------ */

const app = {
  token: '',
  state: null,        // last GET/PUT response from the server
  layer: 'base',
  partId: null,
  gamepad: null,
  hasWebGL: true,
  capture: null,      // active input-capture dialog, see startCapture()
  rowErrors: {},      // action id -> message from a failed binding write
  itemErrors: {},     // tuning id -> message
  saves: 0,           // writes in flight
  saveFailed: '',
  writeQueue: Promise.resolve(),
};

const LAYER_LABELS = { base: 'On foot', vehicle: 'Vehicle' };
const layerLabel = (name) => LAYER_LABELS[name] || name.charAt(0).toUpperCase() + name.slice(1);

/* ------------------------------------------------------------------ */
/* Small helpers                                                      */
/* ------------------------------------------------------------------ */

/** Tiny element builder: h('div', {class: 'x', onclick}, ...children). */
function h(tag, props = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (v == null || v === false) continue;
    if (k === 'class') el.className = v;
    else if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'text') el.textContent = v;
    else if (k in el && !k.includes('-')) el[k] = v;
    else el.setAttribute(k, v === true ? '' : v);
  }
  el.append(...kids.flat().filter((c) => c != null && c !== false));
  return el;
}
const $ = (sel, root = document) => root.querySelector(sel);

class ApiError extends Error {
  constructor(message, status) { super(message); this.status = status; }
}

async function api(method, path, body) {
  let res;
  try {
    res = await fetch(path, {
      method,
      headers: { 'X-Aimlink-Token': app.token, ...(body ? { 'Content-Type': 'application/json' } : {}) },
      body: body ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new ApiError('Cannot reach aimlink. Is `aimlink --ui` still running?', 0);
  }
  let data = null;
  try { data = await res.json(); } catch { /* non-JSON error body */ }
  if (!res.ok) {
    const fallback = res.status === 401 || res.status === 403
      ? 'aimlink rejected the access token.' : `Request failed (${res.status}).`;
    throw new ApiError(data?.error || fallback, res.status);
  }
  return data;
}

/* ------------------------------------------------------------------ */
/* Input names                                                        */
/* ------------------------------------------------------------------ */

const SPECIAL_LABELS = {
  LEFTSHIFT: 'Left Shift', RIGHTSHIFT: 'Right Shift', LEFTCTRL: 'Left Ctrl', RIGHTCTRL: 'Right Ctrl',
  LEFTALT: 'Left Alt', RIGHTALT: 'Right Alt', LEFTMETA: 'Left Super', RIGHTMETA: 'Right Super',
  SPACE: 'Space', ENTER: 'Enter', ESC: 'Esc', TAB: 'Tab', CAPSLOCK: 'Caps Lock', BACKSPACE: 'Backspace',
  PAGEUP: 'Page Up', PAGEDOWN: 'Page Down', SYSRQ: 'Print Screen', SCROLLLOCK: 'Scroll Lock',
  NUMLOCK: 'Num Lock', LEFTBRACE: '[', RIGHTBRACE: ']', SEMICOLON: ';', APOSTROPHE: "'", GRAVE: '`',
  BACKSLASH: '\\', COMMA: ',', DOT: '.', SLASH: '/', MINUS: '-', EQUAL: '=', '102ND': '<',
  KPPLUS: 'Numpad +', KPMINUS: 'Numpad −', KPASTERISK: 'Numpad *', KPSLASH: 'Numpad /',
  KPDOT: 'Numpad .', KPENTER: 'Numpad Enter', COMPOSE: 'Menu',
  UP: 'Up', DOWN: 'Down', LEFT: 'Left', RIGHT: 'Right',
};
const BUTTON_LABELS = {
  BTN_LEFT: 'Left click', BTN_RIGHT: 'Right click', BTN_MIDDLE: 'Middle click',
  BTN_SIDE: 'Mouse 4', BTN_EXTRA: 'Mouse 5', WHEEL_UP: 'Wheel up', WHEEL_DOWN: 'Wheel down',
};
// Compact forms for the badges floating over the 3D pad.
const SHORT_LABELS = {
  'Left Shift': 'LShift', 'Right Shift': 'RShift', 'Left Ctrl': 'LCtrl', 'Right Ctrl': 'RCtrl',
  'Left Alt': 'LAlt', 'Right Alt': 'RAlt', 'Caps Lock': 'Caps', Backspace: 'Bksp',
  'Left click': 'LMB', 'Right click': 'RMB', 'Middle click': 'MMB', 'Mouse 4': 'M4', 'Mouse 5': 'M5',
  'Wheel up': 'Wheel ↑', 'Wheel down': 'Wheel ↓', 'Page Up': 'PgUp', 'Page Down': 'PgDn',
};

function prettyInput(name) {
  if (BUTTON_LABELS[name]) return BUTTON_LABELS[name];
  const key = name.replace(/^KEY_/, '');
  if (SPECIAL_LABELS[key]) return SPECIAL_LABELS[key];
  const kp = /^KP(\d)$/.exec(key);
  if (kp) return 'Numpad ' + kp[1];
  return key; // A, 1, F5, HOME, ...
}
const shortInput = (name) => {
  const p = prettyInput(name);
  return SHORT_LABELS[p] || (p.length > 2 ? p.charAt(0) + p.slice(1).toLowerCase() : p);
};

/** KeyboardEvent.code -> Linux input name, or null when unknown. */
function codeToLinux(code) {
  let m;
  if ((m = /^Key([A-Z])$/.exec(code))) return 'KEY_' + m[1];
  if ((m = /^Digit(\d)$/.exec(code))) return 'KEY_' + m[1];
  if ((m = /^(F\d{1,2})$/.exec(code))) return 'KEY_' + m[1];
  if ((m = /^Numpad(\d)$/.exec(code))) return 'KEY_KP' + m[1];
  const table = {
    ShiftLeft: 'LEFTSHIFT', ShiftRight: 'RIGHTSHIFT', ControlLeft: 'LEFTCTRL', ControlRight: 'RIGHTCTRL',
    AltLeft: 'LEFTALT', AltRight: 'RIGHTALT', MetaLeft: 'LEFTMETA', MetaRight: 'RIGHTMETA',
    Space: 'SPACE', Enter: 'ENTER', Escape: 'ESC', Tab: 'TAB', CapsLock: 'CAPSLOCK', Backspace: 'BACKSPACE',
    ArrowUp: 'UP', ArrowDown: 'DOWN', ArrowLeft: 'LEFT', ArrowRight: 'RIGHT',
    Home: 'HOME', End: 'END', PageUp: 'PAGEUP', PageDown: 'PAGEDOWN', Insert: 'INSERT', Delete: 'DELETE',
    Minus: 'MINUS', Equal: 'EQUAL', BracketLeft: 'LEFTBRACE', BracketRight: 'RIGHTBRACE',
    Semicolon: 'SEMICOLON', Quote: 'APOSTROPHE', Backquote: 'GRAVE', Backslash: 'BACKSLASH',
    Comma: 'COMMA', Period: 'DOT', Slash: 'SLASH', IntlBackslash: '102ND',
    NumpadAdd: 'KPPLUS', NumpadSubtract: 'KPMINUS', NumpadMultiply: 'KPASTERISK', NumpadDivide: 'KPSLASH',
    NumpadDecimal: 'KPDOT', NumpadEnter: 'KPENTER', NumLock: 'NUMLOCK', ScrollLock: 'SCROLLLOCK',
    Pause: 'PAUSE', PrintScreen: 'SYSRQ', ContextMenu: 'COMPOSE',
  };
  return table[code] ? 'KEY_' + table[code] : null;
}
const MOUSE_BUTTONS = ['BTN_LEFT', 'BTN_MIDDLE', 'BTN_RIGHT', 'BTN_SIDE', 'BTN_EXTRA'];

/* ------------------------------------------------------------------ */
/* Actions                                                            */
/* ------------------------------------------------------------------ */

const ACTION_LABELS = {};
for (const p of PARTS) {
  const multi = p.actions.length > 1;
  for (const a of p.actions) ACTION_LABELS[a.id] = multi ? `${p.label} · ${a.label.toLowerCase()}` : a.label;
}

function actionLabel(id) {
  if (ACTION_LABELS[id]) return ACTION_LABELS[id];
  let m;
  if ((m = /^(left|right)_stick_scale:(.+)$/.exec(id))) {
    return `${m[1] === 'left' ? 'Walk modifier' : 'Right stick scale'} (${m[1]} stick ×${m[2]})`;
  }
  if ((m = /^toggle_layer:(.+)$/.exec(id))) return `Toggle layer: ${layerLabel(m[1])}`;
  return id;
}

const layerBindings = (layer = app.layer) => app.state?.bindings?.[layer] || {};
const inputsFor = (action, layer = app.layer) =>
  Object.entries(layerBindings(layer)).filter(([, acts]) => acts.includes(action)).map(([i]) => i);

/* ------------------------------------------------------------------ */
/* Save feedback                                                      */
/* ------------------------------------------------------------------ */

let savedTimer = 0;
function renderSavePill() {
  const pill = $('#save-pill');
  let st = 'idle', text = 'All changes saved';
  if (app.saves > 0) { st = 'saving'; text = 'Saving…'; }
  else if (app.saveFailed) { st = 'error'; text = 'Not saved'; }
  else if (pill.dataset.state === 'saved') { st = 'saved'; text = 'Saved'; }
  pill.dataset.state = st;
  pill.title = app.saveFailed || '';
  $('#save-text').textContent = text;
}

/** Wraps a write so the header pill tracks it. Returns the response or rethrows. */
async function tracked(fn) {
  app.saves++;
  clearTimeout(savedTimer);
  renderSavePill();
  try {
    const res = await fn();
    app.saveFailed = '';
    app.saves--;
    $('#save-pill').dataset.state = 'saved';
    renderSavePill();
    savedTimer = setTimeout(() => { $('#save-pill').dataset.state = 'idle'; renderSavePill(); }, 2200);
    return res;
  } catch (err) {
    app.saves--;
    app.saveFailed = err.message;
    renderSavePill();
    throw err;
  }
}

/* ------------------------------------------------------------------ */
/* Binding writes                                                     */
/* ------------------------------------------------------------------ */

/**
 * Edits one input's action list. `edit(current)` gets the actions the server
 * had at the time the job runs (writes are serialised) and returns the new list.
 */
function editBinding(layer, input, edit, errorKey) {
  const job = async () => {
    const current = layerBindings(layer)[input] || [];
    const actions = [...new Set(edit(current))];
    try {
      app.state = await tracked(() => api('PUT', '/api/binding', { layer, input, actions }));
      delete app.rowErrors[errorKey];
    } catch (err) {
      app.rowErrors[errorKey] = err.message;
      if (err.status === 401 || err.status === 403) showBanner(err.message);
    }
    refreshBindings();
  };
  app.writeQueue = app.writeQueue.then(job, job);
  return app.writeQueue;
}

const addInput = (layer, input, action, replace) =>
  editBinding(layer, input, (cur) => (replace ? [action] : [...cur, action]), action);
const removeInput = (layer, input, action) =>
  editBinding(layer, input, (cur) => cur.filter((a) => a !== action), action);

/* ------------------------------------------------------------------ */
/* Bindings view                                                      */
/* ------------------------------------------------------------------ */

const partById = (id) => PARTS.find((p) => p.id === id);

function partKeys(part) {
  return part.actions.flatMap((a) => inputsFor(a.id));
}

function buildBadges() {
  const map = {};
  for (const p of PARTS) {
    const keys = [...new Set(partKeys(p))];
    if (keys.length) map[p.id] = keys.map(shortInput);
  }
  return map;
}

function selectPart(id) {
  app.partId = id && partById(id) ? id : null;
  app.gamepad?.select(app.partId);
  renderPartsNav();
  renderPanel();
}

function buildBindingsSection() {
  const mount = h('div', { class: 'gp-mount', id: 'gp-mount' });
  return h('section', { class: 'bindings', id: 'bindings', 'aria-labelledby': 'bindings-title' },
    h('div', { class: 'stage' },
      h('div', { class: 'stage-bar' },
        h('h2', { class: 'section-title', id: 'bindings-title' }, 'Bindings'),
        h('div', { class: 'seg', id: 'layer-seg', role: 'group', 'aria-label': 'Layer' }),
        h('span', { class: 'stage-hint', id: 'stage-hint' }, 'Drag to rotate · scroll to zoom · double-click to reset'),
      ),
      mount,
      h('div', { class: 'parts-nav', id: 'parts-nav', role: 'group', 'aria-label': 'Controller parts' }),
    ),
    h('aside', { class: 'panel', id: 'panel', 'aria-live': 'polite' }),
  );
}

function renderLayerSwitch() {
  const seg = $('#layer-seg');
  seg.replaceChildren(...app.state.layers.map((name) =>
    h('button', {
      type: 'button', class: 'seg-btn', 'aria-pressed': String(name === app.layer),
      onclick: () => { app.layer = name; renderLayerSwitch(); refreshBindings(); },
    }, layerLabel(name))));
}

function renderPartsNav() {
  const nav = $('#parts-nav');
  const groups = [...new Set(PARTS.map((p) => p.group))];
  nav.replaceChildren(...groups.map((g) =>
    h('div', { class: 'parts-group' },
      h('span', { class: 'parts-group-name' }, g),
      h('div', { class: 'parts-items' }, PARTS.filter((p) => p.group === g).map((p) => {
        const keys = [...new Set(partKeys(p))];
        return h('button', {
          type: 'button', class: 'part-btn', 'aria-pressed': String(p.id === app.partId),
          'data-part': p.id, onclick: () => selectPart(p.id),
        },
        h('span', { class: 'part-name' }, p.label),
        h('span', { class: 'part-keys' }, keys.length ? keys.map(shortInput).slice(0, 4).join(' ') : p.note ? 'n/a' : '–'));
      })))));
}

/** One action: its bound inputs (removable) and an "Add input" button. */
function actionRow(action, label, { showName = true, hint = '' } = {}) {
  const inputs = inputsFor(action);
  const err = app.rowErrors[action];
  const others = (i) => (layerBindings()[i] || []).filter((a) => a !== action).map(actionLabel);
  return h('div', { class: 'action-row' },
    h('div', { class: 'action-head' },
      showName ? h('span', { class: 'action-name' }, label) : h('span', { class: 'action-name muted' }, 'Bound inputs'),
      h('button', {
        type: 'button', class: 'btn btn-small', onclick: (e) => startCapture(action, label, e.currentTarget),
      }, h('span', { 'aria-hidden': 'true' }, '+'), ' Add input'),
    ),
    inputs.length
      ? h('ul', { class: 'chips' }, inputs.map((i) => {
        const shared = others(i);
        return h('li', { class: 'chip' },
          h('kbd', { title: i }, prettyInput(i)),
          shared.length ? h('span', { class: 'chip-also', title: `Also bound to: ${shared.join(', ')}` }, `also ${shared[0]}${shared.length > 1 ? ' +' + (shared.length - 1) : ''}`) : null,
          h('button', {
            type: 'button', class: 'chip-x', 'aria-label': `Remove ${prettyInput(i)} from ${label}`,
            onclick: () => removeInput(app.layer, i, action),
          }, '×'));
      }))
      : h('p', { class: 'empty' }, 'Nothing bound yet'),
    hint ? h('p', { class: 'hint' }, hint) : null,
    err ? h('p', { class: 'row-error', role: 'alert' }, err) : null,
  );
}

/** Rows for actions that have no spot on the 3D pad. */
function extrasRows() {
  const acts = new Set();
  for (const actions of Object.values(layerBindings())) {
    for (const a of actions) if (/_stick_scale:|^toggle_layer:/.test(a)) acts.add(a);
  }
  for (const name of app.state.layers) if (name !== 'base') acts.add('toggle_layer:' + name);
  if (![...acts].some((a) => a.startsWith('left_stick_scale:'))) acts.add('left_stick_scale:0.45');
  const order = (a) => (a.startsWith('toggle_layer:') ? 1 : 0);
  return [...acts].sort((a, b) => order(a) - order(b) || a.localeCompare(b)).map((a) => actionRow(a, actionLabel(a), {
    hint: a.includes('_scale:') ? 'Hold to scale the stick (walk slowly). Edit the factor in the config file.' : '',
  }));
}

function renderPanel() {
  const panel = $('#panel');
  const part = app.partId && partById(app.partId);
  const head = part
    ? h('header', { class: 'panel-head' },
      h('p', { class: 'eyebrow' }, `${part.group} · ${layerLabel(app.layer)}`),
      h('h3', { class: 'panel-title' }, part.label))
    : h('header', { class: 'panel-head' },
      h('p', { class: 'eyebrow' }, layerLabel(app.layer)),
      h('h3', { class: 'panel-title' }, 'Select a control'),
      h('p', { class: 'panel-sub' }, 'Click a part of the controller, or pick one from the list below it, to see and change what it is bound to.'));

  let body = null;
  if (part?.note) {
    body = h('p', { class: 'note' }, part.note);
  } else if (part) {
    const single = part.actions.length === 1;
    body = h('div', { class: 'rows' }, part.actions.map((a) => actionRow(a.id, a.label, { showName: !single })));
  }

  const count = Object.keys(layerBindings()).length;
  panel.replaceChildren(
    head,
    ...(body ? [body] : []),
    h('section', { class: 'extras', 'aria-labelledby': 'extras-title' },
      h('h4', { class: 'extras-title', id: 'extras-title' }, 'Extras'),
      h('p', { class: 'panel-sub' }, `Modifiers and layer switches. ${count} input${count === 1 ? '' : 's'} bound in this layer.`),
      h('div', { class: 'rows' }, extrasRows())),
  );
}

function refreshBindings() {
  renderPartsNav();
  renderPanel();
  app.gamepad?.setBadges(buildBadges());
}

function mountGamepad() {
  const mount = $('#gp-mount');
  app.hasWebGL = isWebGLAvailable();
  if (app.hasWebGL) {
    try {
      app.gamepad = createGamepad(mount, {
        onSelect: (id) => selectPart(id),
        onHover: (id) => mount.classList.toggle('is-hovering', !!id),
      });
    } catch (err) {
      console.error('3D scene failed', err);
      app.hasWebGL = false;
    }
  }
  const bindings = $('#bindings');
  bindings.classList.toggle('no-3d', !app.hasWebGL);
  if (!app.hasWebGL) {
    $('#stage-hint').hidden = true;
    mount.replaceChildren(h('div', { class: 'fallback' },
      h('strong', {}, '3D preview unavailable'),
      h('p', {}, 'WebGL is disabled or unsupported in this browser. You can still edit every binding from the list of controls.')));
  }
}

/* ------------------------------------------------------------------ */
/* Input capture dialog                                               */
/* ------------------------------------------------------------------ */

function startCapture(action, label, opener) {
  app.capture = { action, label, opener, layer: app.layer, stage: 'listen', error: '', input: null };
  renderCapture();
}

function closeCapture() {
  const { opener } = app.capture || {};
  app.capture = null;
  $('#overlay-root').replaceChildren();
  opener?.isConnected && opener.focus();
}

/** A raw input arrived while listening: validate it, then bind or ask about a conflict. */
function captured(input) {
  const c = app.capture;
  if (!c || c.stage !== 'listen') return;
  if (!app.state.inputs.includes(input)) {
    c.error = `${prettyInput(input)} can't be used as an input.`;
    return renderCapture();
  }
  const existing = layerBindings(c.layer)[input] || [];
  if (existing.includes(c.action)) {
    c.error = `${prettyInput(input)} is already bound to ${c.label}. Try another.`;
    return renderCapture();
  }
  if (existing.length) {
    Object.assign(c, { stage: 'conflict', input, error: '' });
    return renderCapture();
  }
  commitCapture(input, false);
}

function commitCapture(input, replace) {
  const { layer, action } = app.capture;
  closeCapture();
  addInput(layer, input, action, replace);
}

function renderCapture() {
  const c = app.capture;
  const root = $('#overlay-root');
  const dlg = h('div', {
    class: 'dialog', role: 'dialog', 'aria-modal': 'true', 'aria-labelledby': 'cap-title', tabIndex: -1,
  });
  if (c.stage === 'listen') {
    dlg.append(
      h('p', { class: 'eyebrow' }, `${c.label} · ${layerLabel(c.layer)}`),
      h('h3', { id: 'cap-title', class: 'dialog-title' }, 'Press a key, click a mouse button or scroll'),
      h('div', { class: 'listen-ring', 'aria-hidden': 'true' }, h('span', {})),
      c.error ? h('p', { class: 'row-error', role: 'alert' }, c.error) : h('p', { class: 'panel-sub' }, 'Esc cancels. Modifier keys like Shift and Ctrl work too.'),
      h('div', { class: 'dialog-actions' },
        h('button', { type: 'button', class: 'btn', onclick: () => captured('KEY_ESC') }, 'Bind Esc instead'),
        h('button', { type: 'button', class: 'btn btn-ghost', onclick: closeCapture }, 'Cancel')),
    );
  } else {
    const names = (layerBindings(c.layer)[c.input] || []).map(actionLabel).join(', ');
    dlg.append(
      h('p', { class: 'eyebrow' }, `${c.label} · ${layerLabel(c.layer)}`),
      h('h3', { id: 'cap-title', class: 'dialog-title' }, h('kbd', {}, prettyInput(c.input)), ' is already in use'),
      h('p', { class: 'panel-sub' }, `In ${layerLabel(c.layer)} it is bound to ${names}. Keep both and the input triggers both actions, or replace the old binding.`),
      h('div', { class: 'dialog-actions' },
        h('button', { type: 'button', class: 'btn btn-primary', id: 'cap-keep', onclick: () => commitCapture(c.input, false) }, 'Keep both'),
        h('button', { type: 'button', class: 'btn', onclick: () => commitCapture(c.input, true) }, 'Replace'),
        h('button', { type: 'button', class: 'btn btn-ghost', onclick: () => { Object.assign(c, { stage: 'listen', input: null }); renderCapture(); } }, 'Try another'),
        h('button', { type: 'button', class: 'btn btn-ghost', onclick: closeCapture }, 'Cancel')),
    );
  }
  root.replaceChildren(h('div', { class: 'scrim' }, dlg));
  (c.stage === 'conflict' ? $('#cap-keep') : dlg).focus();
}

// Global listeners; they only act while the dialog is listening.
function onCaptureKey(e) {
  const c = app.capture;
  if (!c) return;
  if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); return closeCapture(); }
  if (c.stage !== 'listen') return; // let Tab / Enter work on the dialog buttons
  e.preventDefault();
  e.stopPropagation();
  if (e.repeat) return;
  const name = codeToLinux(e.code);
  if (name) captured(name);
  else { c.error = `Unsupported key (${e.code || e.key}).`; renderCapture(); }
}
function onCaptureMouse(e) {
  const c = app.capture;
  if (!c || c.stage !== 'listen' || e.target.closest('button')) return;
  e.preventDefault();
  e.stopPropagation();
  const name = MOUSE_BUTTONS[e.button];
  if (name) captured(name);
}
function onCaptureWheel(e) {
  const c = app.capture;
  if (!c || c.stage !== 'listen' || !e.deltaY) return;
  e.preventDefault();
  captured(e.deltaY < 0 ? 'WHEEL_UP' : 'WHEEL_DOWN');
}
function installCaptureListeners() {
  window.addEventListener('keydown', onCaptureKey, true);
  window.addEventListener('mousedown', onCaptureMouse, true);
  window.addEventListener('wheel', onCaptureWheel, { capture: true, passive: false });
  window.addEventListener('contextmenu', (e) => { if (app.capture) e.preventDefault(); }, true);
}

/* ------------------------------------------------------------------ */
/* Tuning view                                                        */
/* ------------------------------------------------------------------ */

const tuningTimers = new Map(); // id -> debounce timer
const tuningDirty = new Set();  // ids with a local value the server has not confirmed

const fmt = (item, v) => (item.kind === 'int' ? String(Math.round(v)) : Number(v).toFixed(item.decimals ?? 2));
const pct = (item, v) => ((v - item.min) / (item.max - item.min)) * 100;

function buildTuningSection() {
  return h('section', { class: 'tuning', id: 'tuning', 'aria-labelledby': 'tuning-title' },
    h('div', { class: 'tuning-head' },
      h('h2', { class: 'section-title', id: 'tuning-title' }, 'Tuning'),
      h('p', { class: 'panel-sub' }, 'Changes save as you go. A running aimlink applies them instantly (live reload); sections marked “restart” need aimlink restarted.')),
    h('div', { class: 'tuning-groups', id: 'tuning-groups' }));
}

function renderTuning() {
  const groups = new Map();
  for (const it of app.state.tuning) {
    if (!groups.has(it.section)) groups.set(it.section, []);
    groups.get(it.section).push(it);
  }
  $('#tuning-groups').replaceChildren(...[...groups].map(([name, items]) =>
    h('section', { class: 'tgroup', 'aria-label': name },
      h('h3', { class: 'tgroup-title' }, name),
      h('div', { class: 'titems' }, items.map(tuningItem)))));
}

function tuningItem(it) {
  const readout = h('output', { class: 'readout', 'data-role': 'readout' });
  let control;
  if (it.kind === 'bool') {
    control = h('button', {
      type: 'button', class: 'switch', role: 'switch', 'data-role': 'control', 'aria-label': it.label,
      onclick: (e) => {
        const on = e.currentTarget.getAttribute('aria-checked') !== 'true';
        e.currentTarget.setAttribute('aria-checked', String(on));
        readout.textContent = on ? 'On' : 'Off';
        writeTuning(it.id, on, 0);
      },
    }, h('span', { class: 'switch-knob' }));
  } else {
    control = h('input', {
      type: 'range', class: 'slider', 'data-role': 'control', 'aria-label': it.label,
      min: it.min, max: it.max, step: it.step,
      oninput: (e) => {
        const v = Number(e.target.value);
        readout.textContent = fmt(it, v);
        e.target.style.setProperty('--pct', pct(it, v) + '%');
        writeTuning(it.id, it.kind === 'int' ? Math.round(v) : v, 150);
      },
    });
  }
  const row = h('div', { class: 'titem', 'data-id': it.id },
    h('div', { class: 'titem-text' },
      h('label', { class: 'titem-label' }, h('span', {}, it.label), h('span', { class: 'changed-dot', 'data-role': 'dot', title: 'Changed from the default' })),
      it.help ? h('p', { class: 'hint' }, it.help) : null,
      h('p', { class: 'row-error', role: 'alert', 'data-role': 'err' })),
    h('div', { class: 'titem-control' },
      control, readout,
      h('button', {
        type: 'button', class: 'icon-btn', 'data-role': 'reset', title: 'Reset to default', 'aria-label': `Reset ${it.label} to default`,
        onclick: () => resetTuning(it.id),
      }, '↺')));
  syncItem(row, it);
  return row;
}

/** Brings one tuning row in line with the item data (unless the user is mid-edit). */
function syncItem(row, it) {
  const ctl = $('[data-role=control]', row);
  if (!tuningDirty.has(it.id)) {
    if (it.kind === 'bool') {
      ctl.setAttribute('aria-checked', String(!!it.value));
    } else {
      ctl.value = it.value;
      ctl.style.setProperty('--pct', pct(it, it.value) + '%');
    }
    $('[data-role=readout]', row).textContent = it.kind === 'bool' ? (it.value ? 'On' : 'Off') : fmt(it, it.value);
  }
  row.classList.toggle('is-changed', !!it.changed);
  $('[data-role=reset]', row).disabled = !it.changed;
  const err = app.itemErrors[it.id] || '';
  $('[data-role=err]', row).textContent = err;
  row.classList.toggle('has-error', !!err);
}

function syncTuning() {
  for (const it of app.state.tuning) {
    const row = $(`.titem[data-id="${CSS.escape(it.id)}"]`);
    if (row) syncItem(row, it);
  }
}

function writeTuning(id, value, delay) {
  tuningDirty.add(id);
  clearTimeout(tuningTimers.get(id));
  tuningTimers.set(id, setTimeout(async () => {
    tuningTimers.delete(id);
    try {
      app.state = await tracked(() => api('PUT', '/api/tuning', { id, value }));
      delete app.itemErrors[id];
    } catch (err) {
      app.itemErrors[id] = err.message;
      if (err.status === 401 || err.status === 403) showBanner(err.message);
    }
    // A newer edit may already be queued; keep the user's value until that lands.
    if (!tuningTimers.has(id)) tuningDirty.delete(id);
    syncTuning();
  }, delay));
}

async function resetTuning(id) {
  clearTimeout(tuningTimers.get(id));
  tuningTimers.delete(id);
  tuningDirty.delete(id);
  try {
    app.state = await tracked(() => api('POST', '/api/tuning/reset', { id }));
    delete app.itemErrors[id];
  } catch (err) {
    app.itemErrors[id] = err.message;
  }
  syncTuning();
}

/* ------------------------------------------------------------------ */
/* Page states                                                        */
/* ------------------------------------------------------------------ */

function showBanner(message, retry = false) {
  $('#banner-root').replaceChildren(h('div', { class: 'banner', role: 'alert' },
    h('span', { class: 'banner-icon', 'aria-hidden': 'true' }, '!'),
    h('span', { class: 'banner-text' }, message),
    retry ? h('button', { type: 'button', class: 'btn btn-small', onclick: boot }, 'Retry') : null));
}
const clearBanner = () => $('#banner-root').replaceChildren();

function showMissingToken(rejected = false) {
  $('#main').replaceChildren(h('div', { class: 'gate' },
    h('div', { class: 'gate-card' },
      h('p', { class: 'eyebrow' }, rejected ? 'Access token rejected' : 'Access token missing'),
      h('h1', { class: 'gate-title' }, rejected ? 'This link is out of date' : 'Open this page from the link aimlink prints'),
      h('p', {}, 'The configuration page is protected by a one-time token that only the running tool knows. Start it from a terminal and open the URL it shows, which ends in #token=…'),
      h('pre', { class: 'code' }, h('code', {}, 'aimlink --ui')),
      h('p', { class: 'hint' }, 'The token changes every time aimlink --ui starts, so bookmarks from earlier runs will not work.'))));
}

function showSkeleton() {
  const bar = (w) => h('span', { class: 'sk', style: `width:${w}` });
  $('#main').replaceChildren(h('div', { class: 'skeleton', 'aria-busy': 'true', 'aria-label': 'Loading configuration' },
    h('div', { class: 'sk-stage sk' }),
    h('div', { class: 'sk-panel' }, bar('40%'), bar('70%'), bar('55%'), bar('80%'), bar('60%')),
  ));
}

function renderApp() {
  $('#config-path').textContent = app.state.path;
  $('#config-path').title = app.state.path;
  $('#config-path').hidden = false;
  $('#topnav').hidden = false;
  $('#save-pill').hidden = false;

  app.gamepad?.dispose();
  app.gamepad = null;
  $('#main').replaceChildren(buildBindingsSection(), buildTuningSection());
  if (!app.state.layers.includes(app.layer)) app.layer = 'base';
  renderLayerSwitch();
  mountGamepad();
  renderTuning();
  renderSavePill();
  selectPart(app.partId);
  refreshBindings();
}

async function boot() {
  clearBanner();
  const hash = new URLSearchParams(location.hash.replace(/^#/, ''));
  app.token = hash.get('token') || sessionStorage.getItem('aimlink-token') || '';
  if (hash.has('token')) {
    // Keep the token out of the address bar and history; the tab remembers it.
    sessionStorage.setItem('aimlink-token', app.token);
    history.replaceState(null, '', location.pathname + location.search);
  }
  if (!app.token) return showMissingToken();
  showSkeleton();
  try {
    app.state = await api('GET', '/api/state');
  } catch (err) {
    $('#main').replaceChildren();
    if (err.status === 401 || err.status === 403) {
      return showMissingToken(true);
    }
    return showBanner(err.message, true);
  }
  // Optional deep links, handy for screenshots: ?select=cross&layer=vehicle
  const q = new URLSearchParams(location.search);
  if (q.get('layer')) app.layer = q.get('layer');
  if (q.get('select') && !app.partId) app.partId = q.get('select');
  renderApp();
  if (q.get('scroll')) document.getElementById(q.get('scroll'))?.scrollIntoView();
}

function installNav() {
  $('#topnav').addEventListener('click', (e) => {
    const t = e.target.closest('[data-target]');
    if (!t) return;
    const smooth = !matchMedia('(prefers-reduced-motion: reduce)').matches;
    document.getElementById(t.dataset.target)?.scrollIntoView({ behavior: smooth ? 'smooth' : 'auto', block: 'start' });
  });
}

installCaptureListeners();
installNav();
boot();
