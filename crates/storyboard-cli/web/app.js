// nb-storyboard workbench. One ES module, no build step, nothing fetched from the network.
// Interaction design: wiki/product-spec/plans/workbench-ux.md. HTTP contract: workbench-api.md.
// Sections: constants and helpers, state, api and writes, document model, layout, graph rendering,
// graph interaction, inspector, stickies, switcher and menus, live updates, keyboard, boot.

// ======================================================================== constants and helpers

const NODE_W = 176;
const NODE_TEXT_H = 46;
const SLOT = NODE_W + 40;
const FRAME_PAD = 16;
const FRAME_HEADER = 28;
const ROW_GAP = 64;
const GHOST = 40;
const STICKY_W = 200;
const PILL_W = 140;
const PILL_H = 36;
const HIT_PX = 16;
const ZOOM_MIN = 0.1;
const ZOOM_MAX = 4;
const OFFLINE_AFTER_MS = 10000;
const STATUSES = ['draft', 'review', 'approved', 'changes'];
const STATUS_LABEL = { draft: 'Draft', review: 'Review', approved: 'Approved', changes: 'Changes' };
const KINDS = ['note', 'todo', 'question'];
const KIND_GLYPH = { note: '¶', todo: '[ ]', question: '?' };
const KIND_LABEL = { note: 'Note', todo: 'To do', question: 'Question' };
const SVG_NS = 'http://www.w3.org/2000/svg';
const STORE_PREFIX = 'nb-workbench:';

const $ = (selector, root = document) => root.querySelector(selector);
const enc = encodeURIComponent;
const clamp = (value, lo, hi) => Math.min(hi, Math.max(lo, value));

/** Small element builder: h('div', {class: 'x', onclick: fn}, child, 'text'). */
function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  if (attrs) {
    for (const [key, value] of Object.entries(attrs)) {
      if (value === undefined || value === null || value === false) continue;
      if (key === 'class') el.className = value;
      else if (key === 'style' && typeof value === 'object') Object.assign(el.style, value);
      else if (key === 'dataset') Object.assign(el.dataset, value);
      else if (key.startsWith('on') && typeof value === 'function') el.addEventListener(key.slice(2), value);
      else if (key === 'text') el.textContent = value;
      else if (key === 'html') el.innerHTML = value;
      else if (value === true) el.setAttribute(key, '');
      else el.setAttribute(key, String(value));
    }
  }
  append(el, children);
  return el;
}
function append(el, children) {
  for (const child of children) {
    if (child === null || child === undefined || child === false) continue;
    if (Array.isArray(child)) append(el, child);
    else el.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
}
function svg(tag, attrs) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [key, value] of Object.entries(attrs || {})) el.setAttribute(key, String(value));
  return el;
}
const ICON_PLUS = '<svg viewBox="0 0 14 14" aria-hidden="true"><path d="M7 2v10M2 7h10" stroke="currentColor" stroke-width="1.5"/></svg>';
const ICON_CLOSE = '<svg viewBox="0 0 12 12" aria-hidden="true"><path d="M3 3l6 6M9 3l-6 6" stroke="currentColor" stroke-width="1.5"/></svg>';
const ICON_COPY = '<svg viewBox="0 0 12 12" aria-hidden="true"><rect x="4" y="4" width="6.5" height="6.5" rx="1" fill="none" stroke="currentColor" stroke-width="1.2"/><path d="M8 2.5V2a.5.5 0 0 0-.5-.5h-5A.5.5 0 0 0 2 2v5.5a.5.5 0 0 0 .5.5H3" fill="none" stroke="currentColor" stroke-width="1.2"/></svg>';
const ICON_EYE_OFF = '<svg viewBox="0 0 14 14" aria-hidden="true"><path d="M1.5 7s2-3.5 5.5-3.5S12.5 7 12.5 7 10.5 10.5 7 10.5 1.5 7 1.5 7z" fill="none" stroke="currentColor" stroke-width="1.1"/><path d="M2 12L12 2" stroke="currentColor" stroke-width="1.2"/></svg>';
function iconButton(label, iconHtml, onclick, extraClass = '') {
  return h('button', { class: `icon-button ${extraClass}`, type: 'button', 'aria-label': label, title: label, html: iconHtml, onclick });
}

function fmtSeconds(seconds) {
  const value = Number(seconds) || 0;
  return `${Math.round(value * 100) / 100}s`;
}
function fmtDuration(frames, fps) {
  const seconds = frames / (fps || 24);
  if (seconds < 60) return `${Math.round(seconds * 10) / 10} s`;
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(Math.round(seconds % 60)).padStart(2, '0')}`;
}
function relTime(iso) {
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return '';
  const seconds = Math.max(0, Math.round((Date.now() - then) / 1000));
  if (seconds < 5) return 'just now';
  if (seconds < 60) return `${seconds}s ago`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  return new Date(then).toLocaleDateString();
}
/** RFC 3339 UTC, without milliseconds. */
const nowIso = () => new Date().toISOString().replace(/\.\d{3}Z$/, 'Z');

/** A stored sticky author: "human" or {agent: {name}}. */
function stickyAuthor(author) {
  if (author && typeof author === 'object' && author.agent) return { kind: 'agent', name: author.agent.name || 'agent' };
  return { kind: 'human', name: 'You' };
}
/** An event or history author: "human", "agent:NAME", {agent:{name}} or null (a hand edit). */
function eventAuthor(author) {
  if (author && typeof author === 'object') return stickyAuthor(author);
  if (typeof author === 'string' && author.startsWith('agent:')) return { kind: 'agent', name: author.slice(6) };
  if (author === 'human') return { kind: 'human', name: 'You' };
  return { kind: 'agent', name: 'File edit' };
}

function fnv(text) {
  let hash = 0x811c9dc5;
  for (let index = 0; index < text.length; index++) {
    hash ^= text.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0).toString(36);
}

const store = {
  get(key) {
    try { const raw = localStorage.getItem(STORE_PREFIX + key); return raw === null ? null : JSON.parse(raw); } catch { return null; }
  },
  set(key, value) {
    try { localStorage.setItem(STORE_PREFIX + key, JSON.stringify(value)); } catch { /* storage unavailable: nothing to keep */ }
  },
};

function debounce(fn, ms) {
  let timer = 0;
  const wrapped = (...args) => { clearTimeout(timer); timer = setTimeout(() => fn(...args), ms); };
  wrapped.flush = (...args) => { clearTimeout(timer); fn(...args); };
  wrapped.cancel = () => clearTimeout(timer);
  return wrapped;
}

function isTextTarget(target) {
  if (!target || !(target instanceof Element)) return false;
  return target.closest('input, textarea, select, [contenteditable="true"]') !== null;
}

// ======================================================================== state

const state = {
  workspace: null,          // /api/workspace result
  project: null,            // open project folder name
  version: null,
  doc: null,                // document currently drawn (may be optimistic)
  confirmed: null,          // last document the server returned
  sequence: null,
  viewCut: null,            // cut id being viewed, or null for story order
  model: null,              // indexes over doc (see buildModel)
  layout: null,             // positions (see computeLayout)
  view: { x: 40, y: 40, z: 1 },
  sel: { shots: new Set(), stickies: new Set(), scene: null },
  primary: null,            // {type: 'shot'|'sticky'|'scene', id}
  shotUi: new Map(),        // shot id -> {take: viewed take id, panel: selected panel id}
  conn: 'connecting',
  offline: false,
  space: false,
  drag: null,
  deferred: null,           // remote document that arrived during a drag
  lastChange: null,         // {who, summary, at, ids}
  myCommits: [],            // summaries of my commits, newest last, for naming undo
  sourceEpoch: 0,
  showResolved: false,
  removedBy: null,          // name of whoever removed the selected shot
  loading: false,
  applyEpoch: 0,
  pointer: null,            // last pointer position over the graph, client coords
};

const els = {
  app: $('#app'), graph: $('#graph'), world: $('#world'), framesLayer: $('#frames-layer'), nodesLayer: $('#nodes-layer'),
  stickiesLayer: $('#stickies-layer'), wires: $('#wires'), storyWires: $('#story-wires'), cutWires: $('#cut-wires'),
  dropMarker: $('#drop-marker'), dropGap: $('#drop-gap'), dropCapA: $('#drop-cap-a'), dropCapB: $('#drop-cap-b'),
  marquee: $('#marquee'), chip: $('#drag-chip'), graphEmpty: $('#graph-empty'), review: $('#review'),
  reviewImg: $('#review-img'), reviewCaption: $('#review-caption'), inspector: $('#inspector'), resizer: $('#inspector-resizer'),
  projectButton: $('#project-button'), projectTitle: $('#project-title'), spinner: $('#project-spinner'),
  pathButton: $('#path-button'), pathName: $('#path-name'), addShot: $('#add-shot-button'), addNote: $('#add-note-button'),
  conn: $('#conn-pill'), banner: $('#offline-banner'), statusLeft: $('#status-left'), statusHint: $('#status-hint'),
  zoom: $('#status-zoom'), keysButton: $('#keys-button'), toasts: $('#toasts'), popRoot: $('#popover-root'),
};
// the drag chip follows the cursor over both the graph and the inspector
document.body.append(els.chip);
els.chip.style.position = 'fixed';

// ======================================================================== api and writes

class ApiFailure extends Error {
  constructor(status, error) {
    super(error?.message || `request failed (${status})`);
    this.status = status;
    this.kind = error?.kind || 'http';
    this.hint = error?.hint || '';
    this.valid = Array.isArray(error?.valid) ? error.valid : [];
    this.issues = Array.isArray(error?.issues) ? error.issues : [];
  }
  get intervening() { return this.issues[0]?.intervening || []; }
  get currentVersion() { return this.issues[0]?.current_version || null; }
}

async function api(path, options) {
  let response;
  try {
    response = await fetch(path, options);
  } catch (error) {
    throw new ApiFailure(0, { kind: 'network', message: 'Could not reach storyboard.', hint: 'Check that storyboard serve is still running.' });
  }
  let body = null;
  try { body = await response.json(); } catch { body = null; }
  if (!response.ok || !body || body.error) {
    throw new ApiFailure(response.status, body?.error || { kind: 'http', message: `${response.status} ${response.statusText}` });
  }
  return body;
}
const getWorkspace = () => api('/api/workspace');
const getProject = (project, cut) => api(`/api/project?project=${enc(project)}${cut ? `&cut=${enc(cut)}` : ''}`);
const postJson = (path, body) => api(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });

let writeChain = Promise.resolve();

/**
 * Commits ops through the server, one at a time and in order. `base` is the version the person's
 * edit started from (focus or drag start); a 409 caused only by my own earlier commits re-applies
 * silently, any other 409 goes to `onConflict` or the conflict bar.
 */
function commit(ops, options = {}) {
  if (!ops.length) return Promise.resolve(null);
  if (state.offline) {
    setStatus({ text: 'Offline: edits are paused until storyboard is back.', error: true });
    options.onOffline?.();
    return Promise.resolve(null);
  }
  const project = state.project;
  const body = ops.length === 1 ? ops : [{ batch: { ops } }];
  const run = async () => {
    if (state.project !== project) return null;
    let base = options.base || state.version;
    for (let attempt = 0; attempt < 2; attempt++) {
      try {
        const result = await postJson('/api/commit', { project, base_version: base, ops: body });
        if (state.project !== project) return null;
        state.myCommits.push(result.summary);
        if (state.myCommits.length > 100) state.myCommits.shift();
        applyServer(result.document, result.version, { self: true });
        if (!options.quiet) setStatus({ who: eventAuthor('human'), text: options.label || result.summary, at: nowIso(), ids: result.ids });
        options.onDone?.(result);
        return result;
      } catch (error) {
        if (!(error instanceof ApiFailure)) throw error;
        if (error.kind === 'conflict') {
          const fromOthers = error.intervening.filter((record) => eventAuthor(record.author).kind !== 'human');
          if (fromOthers.length === 0 && attempt === 0 && error.intervening.length > 0) {
            base = error.currentVersion || state.version;
            continue;
          }
          await refreshProject();
          if (options.onConflict) options.onConflict(error, fromOthers);
          else showConflict(error, fromOthers, ops, options);
        } else {
          if (options.onError) options.onError(error);
          showError(error, options.what);
        }
        options.onFail?.(error);
        return null;
      }
    }
    return null;
  };
  const promise = writeChain.then(run, run);
  writeChain = promise.catch(() => null);
  return promise;
}

/** Commits with an immediate local preview of move ops; the server's document replaces it either way. */
function optimisticCommit(ops, options = {}) {
  const draft = structuredClone(state.doc);
  let applied = true;
  for (const op of ops) applied = applyLocal(draft, op) && applied;
  if (applied) { state.doc = draft; rebuild(); }
  return commit(ops, {
    ...options,
    onFail: (error) => {
      state.doc = state.confirmed;
      rebuild();
      options.onFail?.(error);
    },
  });
}

/** Local preview of the few ops the page applies optimistically. Returns false if it cannot. */
function applyLocal(doc, op) {
  const [name, args] = Object.entries(op)[0];
  const positions = doc.layout.positions;
  const findShot = (id) => {
    for (const scene of doc.scenes) {
      const index = scene.shots.findIndex((shot) => shot.id === id);
      if (index >= 0) return { scene, index };
    }
    return null;
  };
  if (name === 'move_node') {
    if (args.position) positions[args.node] = { x: args.position.x, y: args.position.y };
    else delete positions[args.node];
    return true;
  }
  if (name === 'move_shot' || name === 'move_shot_between_scenes') {
    const found = findShot(args.shot);
    if (!found) return false;
    const [shot] = found.scene.shots.splice(found.index, 1);
    const target = name === 'move_shot' ? found.scene : doc.scenes.find((scene) => scene.id === args.scene);
    if (!target) return false;
    target.shots.splice(clamp(args.index, 0, target.shots.length), 0, shot);
    return true;
  }
  if (name === 'batch') return args.ops.every((inner) => applyLocal(doc, inner));
  return false;
}

async function undo() {
  if (!state.project) return;
  if (state.offline) { setStatus({ text: 'Offline: undo is paused.', error: true }); return; }
  const project = state.project;
  const run = async () => {
    try {
      const result = await postJson('/api/undo', { project, base_version: state.version });
      if (state.project !== project) return;
      const named = state.myCommits.pop();
      applyServer(result.document, result.version, { self: true });
      setStatus({ who: eventAuthor('human'), text: named ? `undid ${named}` : result.summary, at: nowIso() });
    } catch (error) {
      if (!(error instanceof ApiFailure)) throw error;
      if (error.kind === 'not_found') setStatus({ text: 'Nothing of yours to undo.' });
      else if (error.kind === 'conflict') {
        await refreshProject();
        showConflict(error, error.intervening.filter((r) => eventAuthor(r.author).kind !== 'human'), null, {});
      } else showError(error, 'Undo');
    }
  };
  const promise = writeChain.then(run, run);
  writeChain = promise.catch(() => null);
}

let refreshInFlight = null;
let refreshAgain = false;
/** Refetches the open project (and the viewed cut's sequence). Stale answers are dropped. */
async function refreshProject(meta = null) {
  if (!state.project) return;
  if (meta) state.pendingMeta = meta;
  if (refreshInFlight) { refreshAgain = true; return refreshInFlight; }
  const project = state.project;
  const epoch = state.applyEpoch;
  refreshInFlight = (async () => {
    try {
      const result = await getProject(project, state.viewCut);
      if (state.project !== project) return;
      if (state.applyEpoch !== epoch) {
        if (result.version !== state.version) refreshAgain = true;
        return;
      }
      state.sequence = result.sequence;
      const pending = state.pendingMeta;
      state.pendingMeta = null;
      applyServer(result.document, result.version, { self: false, meta: pending });
    } catch (error) {
      if (error instanceof ApiFailure && error.kind !== 'network') {
        if (state.viewCut && /cut/i.test(error.message)) { state.viewCut = null; refreshAgain = true; }
        else showError(error, 'Loading the project');
      }
    } finally {
      refreshInFlight = null;
      if (refreshAgain) { refreshAgain = false; refreshProject(); }
    }
  })();
  return refreshInFlight;
}

// ======================================================================== document model

/** Fills the optional fields the server omits when empty, so the rest of the page can rely on them. */
function normalize(doc) {
  doc.scenes ||= [];
  for (const scene of doc.scenes) {
    scene.shots ||= [];
    for (const shot of scene.shots) {
      shot.takes ||= [];
      for (const take of shot.takes) {
        take.panels ||= [];
        for (const panel of take.panels) panel.layers ||= [];
      }
    }
  }
  doc.cuts ||= [];
  for (const cut of doc.cuts) cut.clips ||= [];
  doc.stickies ||= [];
  doc.layout ||= {};
  doc.layout.positions ||= {};
  doc.format ||= { width: 1920, height: 1080 };
  doc.fps ||= 24;
  return doc;
}

/** Indexes over the drawn document: lookups, story order, pinned sticky counts, per-shot signatures. */
function buildModel(doc) {
  const shots = new Map();
  const scenes = new Map();
  const order = [];
  doc.scenes.forEach((scene, sceneIndex) => {
    scenes.set(scene.id, { scene, index: sceneIndex });
    scene.shots.forEach((shot, index) => {
      shots.set(shot.id, { shot, scene, sceneIndex, index, seq: `${sceneIndex + 1}.${index + 1}` });
      order.push(shot.id);
    });
  });
  const stickies = new Map();
  const replies = new Map();
  for (const sticky of doc.stickies) {
    stickies.set(sticky.id, sticky);
    if (sticky.reply_to) {
      if (!replies.has(sticky.reply_to)) replies.set(sticky.reply_to, []);
      replies.get(sticky.reply_to).push(sticky);
    }
  }
  const pinnedToShot = new Map();
  const pinnedToScene = new Map();
  for (const sticky of doc.stickies) {
    if (sticky.reply_to) continue;
    const target = pinTarget(sticky.pin);
    if (target.shot) {
      if (!pinnedToShot.has(target.shot)) pinnedToShot.set(target.shot, []);
      pinnedToShot.get(target.shot).push(sticky);
    } else if (target.scene) {
      if (!pinnedToScene.has(target.scene)) pinnedToScene.set(target.scene, []);
      pinnedToScene.get(target.scene).push(sticky);
    }
  }
  const signatures = new Map();
  for (const [id, entry] of shots) {
    signatures.set(id, JSON.stringify([entry.shot, entry.scene.id, entry.index, doc.layout.positions[`shot:${id}`] || null]));
  }
  return { shots, scenes, order, stickies, replies, pinnedToShot, pinnedToScene, signatures };
}

/** "shot:H", "take:H/T", "panel:H/T/P", "layer:H/T/P/L", "scene:S", "clip:C/K", "none". */
function pinTarget(pin) {
  if (typeof pin !== 'string' || pin === 'none' || !pin) return {};
  const colon = pin.indexOf(':');
  const kind = pin.slice(0, colon);
  const parts = pin.slice(colon + 1).split('/');
  if (kind === 'scene') return { kind, scene: parts[0] };
  if (kind === 'shot' || kind === 'take' || kind === 'panel' || kind === 'layer') {
    return { kind, shot: parts[0], take: parts[1], panel: parts[2], layer: parts[3] };
  }
  return { kind };
}

const shotEntry = (id) => state.model?.shots.get(id) || null;
const shotStatus = (shot) => (STATUSES.includes(shot.status) ? shot.status : 'draft');
const takeOf = (shot, takeId) => shot.takes.find((take) => take.id === takeId) || null;

/** The take and panel the inspector shows for a shot: preview take (UI only) and selected panel. */
function shotView(shot) {
  let ui = state.shotUi.get(shot.id);
  if (!ui) { ui = { take: null, panel: null }; state.shotUi.set(shot.id, ui); }
  if (!ui.take || !takeOf(shot, ui.take)) ui.take = shot.selected_take;
  const take = takeOf(shot, ui.take) || shot.takes[0] || null;
  if (take) ui.take = take.id;
  let panel = take?.panels.find((candidate) => candidate.id === ui.panel) || take?.panels[0] || null;
  ui.panel = panel?.id || null;
  return { take, panel, ui };
}

function panelUrl(shotId, takeId, panel, width, mode = 'stage') {
  const doc = state.doc;
  const key = fnv(JSON.stringify(panel) + JSON.stringify(doc.format) + state.sourceEpoch);
  return `/api/panel.png?project=${enc(state.project)}&shot=${enc(shotId)}&take=${enc(takeId)}&panel=${enc(panel.id)}&width=${Math.round(width)}&mode=${mode}&k=${key}`;
}

function nextId(prefix, existing) {
  let max = 0;
  for (const id of existing) {
    const match = new RegExp(`^${prefix}-(\\d+)$`).exec(id);
    if (match) max = Math.max(max, Number(match[1]));
  }
  return `${prefix}-${max + 1}`;
}

// ======================================================================== layout

let NODE_THUMB_H = 99;
let NODE_H = NODE_THUMB_H + NODE_TEXT_H + 2;

function setFormat(format) {
  const ratio = format && format.width > 0 ? format.height / format.width : 9 / 16;
  NODE_THUMB_H = Math.round(NODE_W * ratio);
  NODE_H = NODE_THUMB_H + NODE_TEXT_H + 2;
}

/**
 * Auto-layout (UX 2.6): scenes are rows in story order, shots run left to right; a stored position
 * wins for its own shot only. Frames are derived from their shots, never stored.
 */
function computeLayout(doc, model) {
  const positions = doc.layout.positions;
  const shots = new Map();
  const frames = new Map();
  let rowY = 0;
  let widest = 0;
  const rowHeight = FRAME_HEADER + FRAME_PAD + NODE_H + FRAME_PAD;
  for (const scene of doc.scenes) {
    const autoY = rowY + FRAME_HEADER + FRAME_PAD;
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    scene.shots.forEach((shot, index) => {
      const stored = positions[`shot:${shot.id}`];
      const x = stored ? stored.x : FRAME_PAD + index * SLOT;
      const y = stored ? stored.y : autoY;
      shots.set(shot.id, { x, y, stored: !!stored });
      minX = Math.min(minX, x); minY = Math.min(minY, y);
      maxX = Math.max(maxX, x + NODE_W); maxY = Math.max(maxY, y + NODE_H);
    });
    let ghost;
    if (scene.shots.length) {
      const last = shots.get(scene.shots[scene.shots.length - 1].id);
      ghost = { x: last.x + NODE_W + 16, y: last.y + NODE_H / 2 - GHOST / 2 };
      maxX = Math.max(maxX, ghost.x + GHOST);
    } else {
      minX = FRAME_PAD; minY = autoY; maxX = FRAME_PAD + 220; maxY = autoY + 56;
      ghost = { x: FRAME_PAD, y: autoY + 8 };
    }
    const frame = {
      x: minX - FRAME_PAD, y: minY - FRAME_PAD - FRAME_HEADER,
      w: maxX - minX + FRAME_PAD * 2, h: maxY - minY + FRAME_PAD * 2 + FRAME_HEADER, ghost, empty: !scene.shots.length,
    };
    frames.set(scene.id, frame);
    widest = Math.max(widest, frame.x + frame.w);
    rowY += (scene.shots.length ? rowHeight : FRAME_HEADER + FRAME_PAD * 2 + 56) + ROW_GAP;
  }
  // free stickies: stored position, or a column 80 px right of the widest row
  const stickies = new Map();
  let stackY = 0;
  for (const sticky of doc.stickies) {
    if (sticky.reply_to || sticky.resolved || pinTarget(sticky.pin).kind) continue;
    const stored = positions[`sticky:${sticky.id}`];
    if (stored) stickies.set(sticky.id, { x: stored.x, y: stored.y, stored: true });
    else { stickies.set(sticky.id, { x: widest + 80, y: stackY, stored: false }); stackY += 132; }
  }
  return { shots, frames, stickies, widest, height: rowY };
}

/** Bounding box of everything drawn, in world coordinates. */
function worldBounds(ids) {
  const layout = state.layout;
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  const add = (x, y, w, hgt) => { minX = Math.min(minX, x); minY = Math.min(minY, y); maxX = Math.max(maxX, x + w); maxY = Math.max(maxY, y + hgt); };
  if (ids) {
    for (const id of ids) {
      const p = layout.shots.get(id);
      if (p) add(p.x, p.y, NODE_W, NODE_H);
      const s = layout.stickies.get(id);
      if (s) add(s.x, s.y, STICKY_W, 110);
    }
  } else {
    for (const frame of layout.frames.values()) add(frame.x, frame.y, frame.w, frame.h);
    for (const s of layout.stickies.values()) add(s.x, s.y, STICKY_W, 110);
  }
  return minX === Infinity ? null : { x: minX, y: minY, w: maxX - minX, h: maxY - minY };
}

// ---------------------------------------------------------------- wires

const portOut = (p, w = NODE_W, hgt = NODE_H) => ({ x: p.x + w, y: p.y + hgt / 2 });
const portIn = (p, hgt = NODE_H) => ({ x: p.x, y: p.y + hgt / 2 });

/** Story-line geometry from a to b: an S-curve forward, or a row-return route back to the left. */
function wireSegments(a, b) {
  if (b.x >= a.x + 24) {
    const dx = Math.max(30, (b.x - a.x) / 2);
    return [{ c: [a, { x: a.x + dx, y: a.y }, { x: b.x - dx, y: b.y }, b] }];
  }
  const r = 48;
  let ym;
  if (Math.abs(b.y - a.y) > NODE_H + 40) ym = (a.y + b.y) / 2;
  else ym = Math.max(a.y, b.y) + NODE_H / 2 + 40;
  return [
    { c: [a, { x: a.x + r, y: a.y }, { x: a.x + r, y: ym }, { x: a.x + 8, y: ym }] },
    { l: [{ x: a.x + 8, y: ym }, { x: b.x - 8, y: ym }] },
    { c: [{ x: b.x - 8, y: ym }, { x: b.x - r, y: ym }, { x: b.x - r, y: b.y }, b] },
  ];
}
function segmentsPath(segments) {
  let d = '';
  segments.forEach((segment, index) => {
    if (segment.c) {
      const [p0, p1, p2, p3] = segment.c;
      d += `${index === 0 ? `M${p0.x} ${p0.y}` : ''}C${p1.x} ${p1.y} ${p2.x} ${p2.y} ${p3.x} ${p3.y}`;
    } else {
      const [p0, p1] = segment.l;
      d += `${index === 0 ? `M${p0.x} ${p0.y}` : ''}L${p1.x} ${p1.y}`;
    }
  });
  return d;
}
function sampleSegments(segments) {
  const points = [];
  for (const segment of segments) {
    if (segment.c) {
      const [p0, p1, p2, p3] = segment.c;
      for (let step = points.length ? 1 : 0; step <= 14; step++) {
        const t = step / 14, u = 1 - t;
        points.push({
          x: u * u * u * p0.x + 3 * u * u * t * p1.x + 3 * u * t * t * p2.x + t * t * t * p3.x,
          y: u * u * u * p0.y + 3 * u * u * t * p1.y + 3 * u * t * t * p2.y + t * t * t * p3.y,
        });
      }
    } else {
      const [p0, p1] = segment.l;
      for (let step = points.length ? 1 : 0; step <= 8; step++) {
        points.push({ x: p0.x + (p1.x - p0.x) * step / 8, y: p0.y + (p1.y - p0.y) * step / 8 });
      }
    }
  }
  const lengths = [0];
  for (let index = 1; index < points.length; index++) {
    lengths.push(lengths[index - 1] + Math.hypot(points[index].x - points[index - 1].x, points[index].y - points[index - 1].y));
  }
  return { points, lengths };
}
/** Nearest point on a sampled polyline: distance, the point, its tangent and its fraction of the length. */
function nearestOnPolyline(sample, p) {
  const { points, lengths } = sample;
  let best = { d: Infinity };
  for (let index = 1; index < points.length; index++) {
    const a = points[index - 1], b = points[index];
    const vx = b.x - a.x, vy = b.y - a.y;
    const len2 = vx * vx + vy * vy || 1;
    const t = clamp(((p.x - a.x) * vx + (p.y - a.y) * vy) / len2, 0, 1);
    const x = a.x + vx * t, y = a.y + vy * t;
    const d = Math.hypot(p.x - x, p.y - y);
    if (d < best.d) {
      const len = Math.sqrt(len2);
      best = { d, x, y, tx: vx / len, ty: vy / len, at: (lengths[index - 1] + len * t) / (lengths[lengths.length - 1] || 1) };
    }
  }
  return best;
}

// ======================================================================== graph rendering

const nodeEls = new Map();    // shot id -> record
const frameEls = new Map();   // scene id -> record
const stickyEls = new Map();  // sticky id -> record
const pillEls = new Map();    // clip key -> element
let storyWires = [];          // [{from, to, segments, sample, el}]
const wiresByShot = new Map();
let draftSticky = null;       // a free sticky being written, not yet committed

/** Recomputes indexes and layout from state.doc and patches every view. */
function rebuild() {
  if (!state.doc) return;
  setFormat(state.doc.format);
  state.model = buildModel(state.doc);
  state.layout = computeLayout(state.doc, state.model);
  pruneSelection();
  renderGraph();
  renderInspector();
  renderToolbar();
}

function pruneSelection() {
  const model = state.model;
  for (const id of [...state.sel.shots]) if (!model.shots.has(id)) state.sel.shots.delete(id);
  for (const id of [...state.sel.stickies]) if (!model.stickies.has(id)) state.sel.stickies.delete(id);
  if (state.sel.scene && !model.scenes.has(state.sel.scene)) state.sel.scene = null;
  const primary = state.primary;
  if (primary) {
    const alive = primary.type === 'shot' ? model.shots.has(primary.id)
      : primary.type === 'sticky' ? model.stickies.has(primary.id) : model.scenes.has(primary.id);
    if (!alive) state.primary = null;
  }
}

function renderGraph() {
  const doc = state.doc;
  const viewingCut = !!state.viewCut;
  els.graph.classList.toggle('viewing-cut', viewingCut);
  renderGraphEmpty();
  renderFrames();
  renderNodes(viewingCut);
  renderStickies();
  renderStoryWires();
  renderCutPath();
  applyView();
  if (doc.scenes.length === 0) els.graph.classList.add('is-empty'); else els.graph.classList.remove('is-empty');
}

function renderGraphEmpty() {
  const box = els.graphEmpty;
  box.replaceChildren();
  if (!state.project) {
    const root = state.workspace?.root || 'this folder';
    const line = `storyboard new my-film --title "My Film"`;
    box.append(
      h('h2', { text: `No projects in ${root}.` }),
      h('p', { text: `Create one from a terminal in that folder, then it appears here.` }),
      cliLine(line),
    );
    box.hidden = !state.workspace;
    return;
  }
  if (state.doc && state.doc.scenes.length === 0) {
    const line = `storyboard add-scene ${state.project} --base-version ${state.version} --title "Opening"`;
    box.append(
      h('h2', { text: 'No scenes yet.' }),
      h('button', { class: 'btn primary', type: 'button', text: 'Add scene', onclick: () => addScene() }),
      h('p', { text: 'Or ask the agent to add one:' }),
      cliLine(line),
    );
    box.hidden = false;
    return;
  }
  box.hidden = true;
}
function cliLine(text) {
  const code = h('code', { text });
  const copy = iconButton('Copy command', ICON_COPY, async () => {
    try { await navigator.clipboard.writeText(text); setStatus({ text: 'Command copied.' }); }
    catch { setStatus({ text: 'Copy failed: select the command and copy it by hand.', error: true }); }
  });
  return h('div', { class: 'cli-line' }, code, copy);
}

// ---------------------------------------------------------------- frames

function renderFrames() {
  const { doc, layout, model } = state;
  const seen = new Set();
  doc.scenes.forEach((scene, index) => {
    seen.add(scene.id);
    let rec = frameEls.get(scene.id);
    if (!rec) {
      const num = h('span', { class: 'frame-num' });
      const title = h('span', { class: 'frame-title' });
      const chip = h('span', { class: 'frame-chip', hidden: true });
      const header = h('div', { class: 'frame-header', dataset: { scene: scene.id } }, num, title, chip);
      const ghost = h('button', { class: 'ghost-slot', type: 'button', html: ICON_PLUS, dataset: { ghost: scene.id } });
      const empty = h('div', { class: 'frame-empty', text: 'Empty scene' });
      const el = h('div', { class: 'frame', dataset: { scene: scene.id } }, header, empty, ghost);
      rec = { el, header, num, title, chip, ghost, empty, sig: '' };
      frameEls.set(scene.id, rec);
      els.framesLayer.append(el);
    }
    const frame = layout.frames.get(scene.id);
    const pinned = (model.pinnedToScene.get(scene.id) || []).filter((s) => !s.resolved).length;
    const sig = JSON.stringify([index, scene.title, pinned, frame.empty]);
    if (rec.sig !== sig) {
      rec.sig = sig;
      rec.num.textContent = String(index + 1);
      if (!rec.renaming) {
        rec.title.textContent = scene.title || 'Untitled scene';
        rec.title.classList.toggle('untitled', !scene.title);
      }
      rec.chip.hidden = pinned === 0;
      rec.chip.textContent = `${pinned} note${pinned === 1 ? '' : 's'}`;
      rec.empty.hidden = !frame.empty;
      rec.el.classList.toggle('empty', frame.empty);
      rec.ghost.setAttribute('aria-label', `Add shot at the end of scene ${index + 1} ${scene.title || ''}`.trim());
      rec.ghost.title = 'Add shot at the end of this scene';
    }
    placeFrame(rec, frame);
    rec.el.classList.toggle('selected', state.sel.scene === scene.id);
  });
  for (const [id, rec] of frameEls) if (!seen.has(id)) { rec.el.remove(); frameEls.delete(id); }
}
function placeFrame(rec, frame, dx = 0, dy = 0) {
  rec.el.style.transform = `translate(${frame.x + dx}px, ${frame.y + dy}px)`;
  rec.el.style.width = `${frame.w}px`;
  rec.el.style.height = `${frame.h}px`;
  rec.ghost.style.transform = `translate(${frame.ghost.x - frame.x}px, ${frame.ghost.y - frame.y}px)`;
  rec.empty.style.top = `${frame.ghost.y - frame.y + 10}px`;
  rec.empty.style.left = `${frame.ghost.x - frame.x + GHOST + 12}px`;
}

// ---------------------------------------------------------------- shot nodes

function renderNodes(viewingCut) {
  const { doc, layout, model } = state;
  const beads = new Map();
  const inCut = new Set();
  if (viewingCut) {
    const cut = doc.cuts.find((candidate) => candidate.id === state.viewCut);
    cut?.clips.forEach((clip, index) => {
      const shotId = clip.source?.shot?.shot;
      if (!shotId) return;
      inCut.add(shotId);
      if (!beads.has(shotId)) beads.set(shotId, []);
      beads.get(shotId).push(index + 1);
    });
  }
  const seen = new Set();
  for (const id of model.order) {
    seen.add(id);
    const entry = model.shots.get(id);
    let rec = nodeEls.get(id);
    if (!rec) {
      rec = createNode(id);
      nodeEls.set(id, rec);
      els.nodesLayer.append(rec.el);
    }
    patchNode(rec, entry, beads.get(id) || []);
    const p = layout.shots.get(id);
    rec.el.style.transform = `translate(${p.x}px, ${p.y}px)`;
    rec.el.classList.toggle('selected', state.sel.shots.has(id));
    rec.el.classList.toggle('dimmed', viewingCut && !inCut.has(id));
  }
  for (const [id, rec] of nodeEls) if (!seen.has(id)) { rec.el.remove(); nodeEls.delete(id); }
}

function createNode(id) {
  const img = h('img', { alt: '', loading: 'lazy', decoding: 'async', draggable: 'false' });
  const bar = h('div', { class: 'bar' });
  const noPanel = h('div', { class: 'no-panel', text: 'No panels', hidden: true });
  const thumb = h('div', { class: 'thumb' }, img, bar, noPanel);
  const seq = h('span', { class: 'node-seq' });
  const title = h('span', { class: 'node-title' });
  const l2 = h('div', { class: 'node-l2' });
  const beadsBox = h('div', { class: 'beads' });
  const el = h('div', { class: 'node', tabindex: '0', role: 'button', dataset: { shot: id } },
    beadsBox, thumb, h('div', { class: 'node-text' }, h('div', { class: 'node-l1' }, seq, title), l2),
    h('i', { class: 'port in' }), h('i', { class: 'port out' }));
  img.addEventListener('load', () => { bar.hidden = true; img.classList.remove('stale'); });
  img.addEventListener('error', () => { bar.hidden = true; });
  return { el, img, bar, noPanel, thumb, seq, title, l2, beads: beadsBox, sig: '', url: '', shotSig: '' };
}

function patchNode(rec, entry, beadNumbers) {
  const { shot } = entry;
  const status = shotStatus(shot);
  const pinned = state.model.pinnedToShot.get(shot.id) || [];
  const open = pinned.filter((s) => !s.resolved).length;
  const shotSig = state.model.signatures.get(shot.id) + state.sourceEpoch + NODE_THUMB_H;
  if (rec.shotSig !== shotSig) {
    rec.shotSig = shotSig;
    const take = takeOf(shot, shot.selected_take) || shot.takes[0];
    const panel = take?.panels[0];
    rec.nextUrl = panel ? panelUrl(shot.id, take.id, panel, 240) : '';
  }
  const sig = JSON.stringify([entry.seq, shot.title, shot.duration, status, shot.takes.length, pinned.length, open, beadNumbers, rec.nextUrl, NODE_THUMB_H]);
  if (rec.sig === sig) return;
  rec.sig = sig;
  rec.el.dataset.status = status;
  rec.el.style.height = `${NODE_H}px`;
  rec.thumb.style.height = `${NODE_THUMB_H}px`;
  rec.seq.textContent = entry.seq;
  rec.title.textContent = shot.title || 'Untitled';
  rec.title.classList.toggle('untitled', !shot.title);
  rec.el.setAttribute('aria-label', `Shot ${entry.seq} ${shot.title || 'untitled'}, ${STATUS_LABEL[status]}, ${fmtSeconds(shot.duration)}`);
  const parts = [h('span', { text: fmtSeconds(shot.duration) })];
  if (shot.takes.length > 1) parts.push(h('span', { text: `${shot.takes.length} tk`, title: `${shot.takes.length} takes` }));
  if (pinned.length) {
    parts.push(h('span', { class: 'stk', title: `${pinned.length} sticky notes, ${open} open` }, `${pinned.length} note${pinned.length === 1 ? '' : 's'}`, open ? h('i', { class: 'dot' }) : null));
  }
  rec.l2.replaceChildren(...parts);
  rec.beads.replaceChildren(...beadNumbers.map((n) => h('span', { class: 'bead', text: String(n) })));
  setThumb(rec, rec.nextUrl);
}

/** Swaps a thumbnail without a blank flash: the old image stays at 60% until the new one is decoded. */
function setThumb(rec, url) {
  if (rec.url === url) return;
  rec.url = url;
  rec.noPanel.hidden = !!url;
  if (!url) { rec.img.removeAttribute('src'); rec.img.hidden = true; rec.bar.hidden = true; return; }
  rec.img.hidden = false;
  rec.bar.hidden = false;
  if (!rec.img.getAttribute('src')) { rec.img.src = url; return; }
  rec.img.classList.add('stale');
  const pre = new Image();
  pre.decoding = 'async';
  pre.onload = () => { if (rec.url === url) rec.img.src = url; };
  pre.onerror = () => { if (rec.url === url) { rec.bar.hidden = true; rec.img.classList.remove('stale'); } };
  pre.src = url;
}

function updateSelectionClasses() {
  for (const [id, rec] of nodeEls) rec.el.classList.toggle('selected', state.sel.shots.has(id));
  for (const [id, rec] of stickyEls) rec.el.classList.toggle('selected', state.sel.stickies.has(id));
  for (const [id, rec] of frameEls) rec.el.classList.toggle('selected', state.sel.scene === id);
}

// ---------------------------------------------------------------- canvas stickies

function renderStickies() {
  const { layout, model } = state;
  const seen = new Set();
  for (const [id, p] of layout.stickies) {
    const sticky = model.stickies.get(id);
    seen.add(id);
    let rec = stickyEls.get(id);
    if (!rec) {
      const el = h('div', { class: 'sticky-card', tabindex: '0', role: 'button', dataset: { sticky: id } });
      rec = { el, sig: '' };
      stickyEls.set(id, rec);
      els.stickiesLayer.append(el);
    }
    const replies = model.replies.get(id) || [];
    const author = stickyAuthor(sticky.author);
    const sig = JSON.stringify([sticky.text, sticky.kind, author, replies.length]);
    if (rec.sig !== sig) {
      rec.sig = sig;
      rec.el.classList.toggle('by-human', author.kind === 'human');
      rec.el.setAttribute('aria-label', `${KIND_LABEL[sticky.kind] || 'Note'} by ${author.name}: ${sticky.text}`);
      rec.el.replaceChildren(
        h('div', { class: 'sticky-text' }, h('span', { class: 'kind', text: KIND_GLYPH[sticky.kind] || KIND_GLYPH.note }), sticky.text),
        h('div', { class: 'sticky-meta' },
          h('span', { class: `sticky-author ${author.kind}`, text: author.name }),
          replies.length ? h('span', { text: `${replies.length} repl${replies.length === 1 ? 'y' : 'ies'}` }) : null),
      );
    }
    rec.el.style.transform = `translate(${p.x}px, ${p.y}px)`;
    rec.el.classList.toggle('selected', state.sel.stickies.has(id));
  }
  for (const [id, rec] of stickyEls) if (!seen.has(id)) { rec.el.remove(); stickyEls.delete(id); }
}

// ---------------------------------------------------------------- story line and cut path

function renderStoryWires() {
  const { model, layout } = state;
  const order = model.order;
  const list = [];
  wiresByShot.clear();
  for (let index = 1; index < order.length; index++) {
    const from = order[index - 1], to = order[index];
    const segments = wireSegments(portOut(layout.shots.get(from)), portIn(layout.shots.get(to)));
    const wire = { from, to, segments, sample: sampleSegments(segments), el: storyWires[list.length]?.el || null };
    if (!wire.el) {
      wire.el = svg('path', { class: 'wire', 'marker-end': 'url(#arrow)' });
      els.storyWires.append(wire.el);
    }
    wire.el.setAttribute('d', segmentsPath(segments));
    list.push(wire);
    for (const id of [from, to]) {
      if (!wiresByShot.has(id)) wiresByShot.set(id, []);
      wiresByShot.get(id).push(wire);
    }
  }
  for (let index = list.length; index < storyWires.length; index++) storyWires[index].el.remove();
  storyWires = list;
}

/** Redraws only the wires touching dragged shots, from their live positions. */
function redrawWiresFor(ids, livePos) {
  const done = new Set();
  for (const id of ids) {
    for (const wire of wiresByShot.get(id) || []) {
      if (done.has(wire)) continue;
      done.add(wire);
      const a = livePos(wire.from), b = livePos(wire.to);
      wire.el.setAttribute('d', segmentsPath(wireSegments(portOut(a), portIn(b))));
    }
  }
}

function renderCutPath() {
  els.cutWires.replaceChildren();
  const cut = state.viewCut && state.doc.cuts.find((candidate) => candidate.id === state.viewCut);
  const seen = new Set();
  if (cut) {
    const points = [];
    let previous = null;
    cut.clips.forEach((clip, index) => {
      const shotId = clip.source?.shot?.shot;
      const nestedId = clip.source?.cut?.cut;
      if (shotId && state.layout.shots.has(shotId)) {
        const p = state.layout.shots.get(shotId);
        points.push({ in: portIn(p), out: portOut(p), id: shotId });
        previous = p;
      } else if (nestedId) {
        const key = `${cut.id}/${clip.id}`;
        seen.add(key);
        const stored = state.doc.layout.positions[`cut:${nestedId}`];
        const p = stored ? { x: stored.x, y: stored.y } : previous ? { x: previous.x + NODE_W + 24, y: previous.y + NODE_H / 2 - PILL_H / 2 - 60 } : { x: 0, y: -PILL_H - 40 };
        let el = pillEls.get(key);
        const nested = state.doc.cuts.find((candidate) => candidate.id === nestedId);
        if (!el) {
          el = h('div', { class: 'cut-pill', tabindex: '0', role: 'button', dataset: { cut: nestedId } });
          pillEls.set(key, el);
          els.nodesLayer.append(el);
        }
        el.textContent = nested?.name || nestedId;
        el.title = `Clip ${index + 1}: the cut "${nested?.name || nestedId}". Double-click to view it.`;
        el.setAttribute('aria-label', `Nested cut ${nested?.name || nestedId}, clip ${index + 1}`);
        el.style.transform = `translate(${p.x}px, ${p.y}px)`;
        points.push({ in: { x: p.x, y: p.y + PILL_H / 2 }, out: { x: p.x + PILL_W, y: p.y + PILL_H / 2 }, id: key });
        previous = { x: p.x + PILL_W - NODE_W, y: p.y + PILL_H / 2 - NODE_H / 2 };
      }
    });
    for (let index = 1; index < points.length; index++) {
      if (points[index].id === points[index - 1].id) continue;
      els.cutWires.append(svg('path', { class: 'cut-wire', 'marker-end': 'url(#arrow-cut)', d: segmentsPath(wireSegments(points[index - 1].out, points[index].in)) }));
    }
  }
  for (const [key, el] of pillEls) if (!seen.has(key)) { el.remove(); pillEls.delete(key); }
}

// ---------------------------------------------------------------- viewport

const saveView = debounce(() => {
  if (!state.project) return;
  store.set(`view:${state.project}`, { x: state.view.x, y: state.view.y, z: state.view.z, cut: state.viewCut });
}, 300);

function applyView() {
  const { x, y, z } = state.view;
  els.world.style.transform = `translate(${x}px, ${y}px) scale(${z})`;
  els.world.classList.toggle('lod-1', z < 0.45);
  els.world.classList.toggle('lod-2', z < 0.2);
  els.graph.style.backgroundSize = `${24 * z}px ${24 * z}px`;
  els.graph.style.backgroundPosition = `${x}px ${y}px`;
  els.zoom.textContent = `${Math.round(z * 100)}%`;
  saveView();
}
function zoomAt(clientX, clientY, factor) {
  const rect = els.graph.getBoundingClientRect();
  const sx = clientX - rect.left, sy = clientY - rect.top;
  const z = clamp(state.view.z * factor, ZOOM_MIN, ZOOM_MAX);
  const k = z / state.view.z;
  state.view.x = sx - (sx - state.view.x) * k;
  state.view.y = sy - (sy - state.view.y) * k;
  state.view.z = z;
  applyView();
}
function frameBox(box, maxZoom = 1.25) {
  if (!box) return;
  const rect = els.graph.getBoundingClientRect();
  const margin = 48;
  const z = clamp(Math.min((rect.width - margin * 2) / Math.max(box.w, 1), (rect.height - margin * 2) / Math.max(box.h, 1)), ZOOM_MIN, maxZoom);
  state.view.z = z;
  state.view.x = (rect.width - box.w * z) / 2 - box.x * z;
  state.view.y = (rect.height - box.h * z) / 2 - box.y * z;
  applyView();
}
function frameSelectionOrAll() {
  const ids = [...state.sel.shots, ...state.sel.stickies];
  frameBox(worldBounds(ids.length ? ids : null));
}
const toWorld = (clientX, clientY) => {
  const rect = els.graph.getBoundingClientRect();
  return { x: (clientX - rect.left - state.view.x) / state.view.z, y: (clientY - rect.top - state.view.y) / state.view.z };
};

// ======================================================================== graph interaction

function selectOnly(type, id, { focus = false } = {}) {
  commitFocusedField();
  state.sel.shots.clear(); state.sel.stickies.clear(); state.sel.scene = null;
  if (type === 'shot') state.sel.shots.add(id);
  if (type === 'sticky') state.sel.stickies.add(id);
  if (type === 'scene') state.sel.scene = id;
  state.primary = type ? { type, id } : null;
  state.removedBy = null;
  updateSelectionClasses();
  renderInspector();
  if (focus && type === 'shot') nodeEls.get(id)?.el.focus({ preventScroll: true });
}
function toggleSelect(type, id) {
  commitFocusedField();
  const set = type === 'shot' ? state.sel.shots : state.sel.stickies;
  if (set.has(id)) {
    set.delete(id);
    if (state.primary?.id === id) {
      const next = [...state.sel.shots][0];
      state.primary = next ? { type: 'shot', id: next } : null;
    }
  } else {
    set.add(id);
    state.primary = { type, id };
  }
  state.sel.scene = null;
  updateSelectionClasses();
  renderInspector();
}
function clearSelection() { selectOnly(null, null); }

function hitTarget(target) {
  if (!(target instanceof Element)) return { kind: 'canvas' };
  const ghost = target.closest('.ghost-slot');
  if (ghost) return { kind: 'ghost', id: ghost.dataset.ghost };
  const node = target.closest('.node');
  if (node) return { kind: 'shot', id: node.dataset.shot };
  const sticky = target.closest('.sticky-card');
  if (sticky) return { kind: 'sticky', id: sticky.dataset.sticky, draft: sticky.classList.contains('draft') };
  const header = target.closest('.frame-header');
  if (header) return { kind: 'scene', id: header.dataset.scene };
  const pill = target.closest('.cut-pill');
  if (pill) return { kind: 'pill', id: pill.dataset.cut };
  if (target.closest('.graph-empty, .review, .frame-title-input')) return { kind: 'ui' };
  return { kind: 'canvas' };
}

let gesture = null; // {type: 'pan'|'marquee'|'press', ...}
function capture(pointerId) {
  try { els.graph.setPointerCapture(pointerId); } catch { /* the pointer is already gone */ }
}
let rafPending = false;

els.graph.addEventListener('pointerdown', (event) => {
  if (!state.doc || !els.review.hidden) return;
  closePopover();
  const hit = hitTarget(event.target);
  if (hit.kind === 'ui' || hit.kind === 'ghost' || (hit.kind === 'sticky' && hit.draft)) return;
  if (event.button === 1 || (event.button === 0 && state.space)) {
    event.preventDefault();
    gesture = { type: 'pan', sx: event.clientX, sy: event.clientY, vx: state.view.x, vy: state.view.y };
    els.graph.classList.add('panning');
    capture(event.pointerId);
    return;
  }
  if (event.button !== 0) return;
  if (!isTextTarget(document.activeElement)) els.graph.focus({ preventScroll: true });
  if (hit.kind === 'shot') {
    if (event.shiftKey) toggleSelect('shot', hit.id);
    else if (!state.sel.shots.has(hit.id)) selectOnly('shot', hit.id);
    else if (state.primary?.id !== hit.id) { state.primary = { type: 'shot', id: hit.id }; renderInspector(); }
    nodeEls.get(hit.id)?.el.focus({ preventScroll: true });
  } else if (hit.kind === 'sticky') {
    if (event.shiftKey) toggleSelect('sticky', hit.id);
    else if (!state.sel.stickies.has(hit.id)) selectOnly('sticky', hit.id);
  } else if (hit.kind === 'scene') {
    selectOnly('scene', hit.id);
  } else if (hit.kind === 'pill') {
    return;
  } else {
    if (!event.shiftKey) clearSelection();
    gesture = { type: 'marquee', sx: event.clientX, sy: event.clientY, additive: event.shiftKey, base: new Set(state.sel.shots) };
    capture(event.pointerId);
    return;
  }
  gesture = { type: 'press', hit, sx: event.clientX, sy: event.clientY, shift: event.shiftKey, pointerId: event.pointerId };
  capture(event.pointerId);
});

els.graph.addEventListener('pointermove', (event) => {
  state.pointer = { x: event.clientX, y: event.clientY, alt: event.altKey };
  if (!gesture) { hoverFrames(event); return; }
  if (gesture.type === 'press') {
    if (Math.hypot(event.clientX - gesture.sx, event.clientY - gesture.sy) < 4) return;
    if (state.offline) { gesture = null; setStatus({ text: 'Offline: edits are paused.', error: true }); return; }
    startDrag(gesture);
    gesture = { type: 'drag' };
  }
  scheduleFrame();
});

function scheduleFrame() {
  if (rafPending) return;
  rafPending = true;
  requestAnimationFrame(() => {
    rafPending = false;
    if (!gesture || !state.pointer) return;
    const { x, y } = state.pointer;
    if (gesture.type === 'pan') {
      state.view.x = gesture.vx + (x - gesture.sx);
      state.view.y = gesture.vy + (y - gesture.sy);
      applyView();
    } else if (gesture.type === 'marquee') updateMarquee(x, y);
    else if (gesture.type === 'drag') updateDrag(x, y, state.pointer.alt);
  });
}

els.graph.addEventListener('pointerup', (event) => finishGesture(event, false));
els.graph.addEventListener('pointercancel', (event) => finishGesture(event, true));

function finishGesture(event, cancelled) {
  const current = gesture;
  gesture = null;
  if (!current) return;
  try { els.graph.releasePointerCapture(event.pointerId); } catch { /* already released */ }
  if (current.type === 'pan') els.graph.classList.remove('panning');
  else if (current.type === 'marquee') { els.marquee.hidden = true; }
  else if (current.type === 'drag') { if (cancelled) cancelDrag(); else dropDrag(event.altKey); }
  else if (current.type === 'press' && !current.shift && current.hit.kind === 'shot' && state.sel.shots.size > 1) {
    selectOnly('shot', current.hit.id);
  }
}

let hoveredFrame = null;
function hoverFrames(event) {
  if (!state.layout) return;
  const p = toWorld(event.clientX, event.clientY);
  let found = null;
  for (const [id, frame] of state.layout.frames) {
    if (p.x >= frame.x && p.x <= frame.x + frame.w && p.y >= frame.y && p.y <= frame.y + frame.h) { found = id; break; }
  }
  if (found === hoveredFrame) return;
  frameEls.get(hoveredFrame)?.el.classList.remove('hover');
  hoveredFrame = found;
  frameEls.get(found)?.el.classList.add('hover');
}

// ---------------------------------------------------------------- marquee

function updateMarquee(x, y) {
  const rect = els.graph.getBoundingClientRect();
  const left = Math.min(x, gesture.sx), top = Math.min(y, gesture.sy);
  const width = Math.abs(x - gesture.sx), height = Math.abs(y - gesture.sy);
  Object.assign(els.marquee.style, { left: `${left - rect.left}px`, top: `${top - rect.top}px`, width: `${width}px`, height: `${height}px` });
  els.marquee.hidden = width < 3 && height < 3;
  const a = toWorld(left, top), b = toWorld(left + width, top + height);
  const picked = new Set(gesture.additive ? gesture.base : []);
  for (const [id, p] of state.layout.shots) {
    if (p.x < b.x && p.x + NODE_W > a.x && p.y < b.y && p.y + NODE_H > a.y) picked.add(id);
  }
  state.sel.shots = picked;
  const first = [...picked][0];
  const primaryChanged = (state.primary?.id || null) !== (first || null) && !(state.primary && picked.has(state.primary.id));
  if (primaryChanged) { state.primary = first ? { type: 'shot', id: first } : null; renderInspector(); }
  updateSelectionClasses();
}

// ---------------------------------------------------------------- drag: move and insert

function startDrag(press) {
  const hit = press.hit;
  const layout = state.layout;
  const drag = { kind: hit.kind, base: state.version, sx: press.sx, sy: press.sy, items: [], frames: new Map(), target: null };
  if (hit.kind === 'shot') {
    for (const id of state.sel.shots.size && state.sel.shots.has(hit.id) ? state.sel.shots : [hit.id]) {
      const p = layout.shots.get(id);
      if (p) drag.items.push({ key: `shot:${id}`, id, x0: p.x, y0: p.y, stored: p.stored, el: nodeEls.get(id).el });
    }
    drag.lead = hit.id;
  } else if (hit.kind === 'sticky') {
    const p = layout.stickies.get(hit.id);
    if (!p) return;
    drag.items.push({ key: `sticky:${hit.id}`, id: hit.id, x0: p.x, y0: p.y, stored: p.stored, el: stickyEls.get(hit.id).el });
  } else if (hit.kind === 'scene') {
    const scene = state.model.scenes.get(hit.id)?.scene;
    if (!scene || !scene.shots.length) { state.drag = null; return; }
    for (const shot of scene.shots) {
      const p = layout.shots.get(shot.id);
      drag.items.push({ key: `shot:${shot.id}`, id: shot.id, x0: p.x, y0: p.y, stored: p.stored, el: nodeEls.get(shot.id).el });
    }
    drag.scene = hit.id;
  }
  for (const [id, frame] of layout.frames) drag.frames.set(id, { ...frame });
  for (const item of drag.items) item.el.classList.add('dragging');
  if (hit.kind === 'sticky') item0(drag).el.style.pointerEvents = 'none';
  state.drag = drag;
  setHint(drag.kind === 'shot'
    ? (state.viewCut ? 'Cut editing is not available yet. Dragging only moves.' : 'Drop on the line to reorder, Alt to only move')
    : drag.kind === 'sticky' ? 'Drop on a shot, panel or take to pin' : 'Moving the scene');
  els.chip.hidden = false;
}
const item0 = (drag) => drag.items[0];

function updateDrag(clientX, clientY, alt) {
  const drag = state.drag;
  if (!drag) return;
  const z = state.view.z;
  const dx = (clientX - drag.sx) / z, dy = (clientY - drag.sy) / z;
  drag.dx = dx; drag.dy = dy;
  for (const item of drag.items) item.el.style.transform = `translate(${item.x0 + dx}px, ${item.y0 + dy}px)`;
  if (drag.kind === 'scene') {
    const rec = frameEls.get(drag.scene);
    if (rec) placeFrame(rec, drag.frames.get(drag.scene), dx, dy);
  }
  if (drag.kind !== 'sticky') {
    const moving = new Map(drag.items.map((item) => [item.id, item]));
    redrawWiresFor(moving.keys(), (id) => {
      const item = moving.get(id);
      return item ? { x: item.x0 + dx, y: item.y0 + dy } : state.layout.shots.get(id);
    });
  }
  let target = null;
  if (drag.kind === 'shot' && drag.items.length === 1 && !alt && !state.viewCut) target = insertTarget(drag, toWorld(clientX, clientY));
  if (drag.kind === 'sticky') target = pinDropTarget(clientX, clientY);
  drag.target = target;
  showDropMarker(target);
  const chip = els.chip;
  chip.textContent = target ? target.label : 'Move';
  chip.classList.toggle('insert', !!target);
  chip.style.transform = `translate(${clientX + 14}px, ${clientY + 16}px)`;
}

/** UX 3.1: within 16 screen px of the story line, or inside a different scene's frame. */
function insertTarget(drag, p) {
  const id = drag.lead;
  const z = state.view.z;
  const model = state.model;
  const own = model.shots.get(id);
  let best = null;
  for (const wire of storyWires) {
    if (wire.from === id || wire.to === id) continue;
    const near = nearestOnPolyline(wire.sample, p);
    if (near.d * z > HIT_PX || (best && near.d >= best.d)) continue;
    best = { d: near.d, near, wire };
  }
  if (best) {
    const a = model.shots.get(best.wire.from), b = model.shots.get(best.wire.to);
    const { near } = best;
    let scene, gap, label;
    if (a.scene.id === b.scene.id) { scene = a.scene; gap = a.index + 1; label = `Insert after ${a.seq}`; }
    else if (near.at < 0.5) { scene = a.scene; gap = a.scene.shots.length; label = `End of ${a.scene.title || `scene ${a.sceneIndex + 1}`}`; }
    else { scene = b.scene; gap = 0; label = `Start of ${b.scene.title || `scene ${b.sceneIndex + 1}`}`; }
    return { scene: scene.id, gap, label, point: { x: near.x, y: near.y }, tangent: { x: near.tx, y: near.ty } };
  }
  for (const [sceneId, frame] of drag.frames) {
    if (sceneId === own.scene.id) continue;
    if (p.x < frame.x || p.x > frame.x + frame.w || p.y < frame.y || p.y > frame.y + frame.h) continue;
    const scene = model.scenes.get(sceneId).scene;
    const name = scene.title || `scene ${model.scenes.get(sceneId).index + 1}`;
    if (!scene.shots.length) {
      return { scene: sceneId, gap: 0, label: `Into ${name}`, point: { x: frame.ghost.x + GHOST / 2, y: frame.ghost.y + GHOST / 2 }, tangent: { x: 1, y: 0 }, frame: sceneId };
    }
    const gaps = [];
    scene.shots.forEach((shot, index) => {
      const pos = state.layout.shots.get(shot.id);
      const left = portIn(pos), right = portOut(pos);
      if (index === 0) gaps.push({ gap: 0, x: left.x - 20, y: left.y });
      const next = scene.shots[index + 1] && state.layout.shots.get(scene.shots[index + 1].id);
      if (next) { const nl = portIn(next); gaps.push({ gap: index + 1, x: (right.x + nl.x) / 2, y: (right.y + nl.y) / 2 }); }
      else gaps.push({ gap: index + 1, x: right.x + 20, y: right.y });
    });
    let pick = gaps[0];
    for (const candidate of gaps) if (Math.hypot(candidate.x - p.x, candidate.y - p.y) < Math.hypot(pick.x - p.x, pick.y - p.y)) pick = candidate;
    const label = pick.gap === 0 ? `Start of ${name}` : pick.gap === scene.shots.length ? `End of ${name}` : `Insert after ${model.shots.get(scene.shots[pick.gap - 1].id).seq}`;
    return { scene: sceneId, gap: pick.gap, label, point: { x: pick.x, y: pick.y }, tangent: { x: 1, y: 0 }, frame: sceneId };
  }
  return null;
}

function showDropMarker(target) {
  for (const [id, rec] of frameEls) rec.el.classList.toggle('drop-target', !!target?.frame && target.frame === id);
  if (!target || !target.point) { els.dropMarker.hidden = true; return; }
  const z = state.view.z;
  const half = 12 / z, cap = 8 / z;
  const { point: p, tangent: t } = target;
  const nx = -t.y, ny = t.x;
  const a = { x: p.x - t.x * half, y: p.y - t.y * half }, b = { x: p.x + t.x * half, y: p.y + t.y * half };
  const set = (el, p1, p2, width) => {
    el.setAttribute('x1', p1.x); el.setAttribute('y1', p1.y); el.setAttribute('x2', p2.x); el.setAttribute('y2', p2.y);
    el.style.strokeWidth = `${width / z}px`;
  };
  set(els.dropGap, a, b, 8);
  set(els.dropCapA, { x: a.x - nx * cap, y: a.y - ny * cap }, { x: a.x + nx * cap, y: a.y + ny * cap }, 2);
  set(els.dropCapB, { x: b.x - nx * cap, y: b.y - ny * cap }, { x: b.x + nx * cap, y: b.y + ny * cap }, 2);
  els.dropMarker.hidden = false;
}

function endDragVisuals(drag) {
  for (const item of drag.items) { item.el.classList.remove('dragging'); item.el.style.pointerEvents = ''; }
  els.chip.hidden = true;
  els.dropMarker.hidden = true;
  for (const rec of frameEls.values()) rec.el.classList.remove('drop-target');
  for (const el of document.querySelectorAll('.drop-hover')) el.classList.remove('drop-hover');
  setHint('');
  state.drag = null;
}

function cancelDrag() {
  const drag = state.drag;
  if (!drag) return;
  endDragVisuals(drag);
  adoptDeferred();
  rebuild();
}

/** A remote document that arrived mid-drag becomes the confirmed one now. */
function adoptDeferred() {
  const deferred = state.deferred;
  state.deferred = null;
  if (!deferred) return null;
  const old = state.confirmed;
  state.confirmed = deferred.doc;
  state.doc = deferred.doc;
  state.version = deferred.version;
  return () => announceRemote(old, deferred.doc, deferred.meta);
}

function dropDrag(alt) {
  const drag = state.drag;
  if (!drag) return;
  const target = drag.kind === 'shot' && drag.items.length === 1 && !alt && !state.viewCut ? drag.target : drag.kind === 'sticky' ? drag.target : null;
  endDragVisuals(drag);
  const announce = adoptDeferred();
  const dx = drag.dx || 0, dy = drag.dy || 0;
  const pos = (item) => ({ x: clamp(Math.round(item.x0 + dx), -100000, 100000), y: clamp(Math.round(item.y0 + dy), -100000, 100000) });
  const options = { base: drag.base, what: 'Move' };
  if (drag.kind === 'sticky' && target) {
    const item = item0(drag);
    optimisticCommit([{ update_sticky: { sticky: item.id, patch: { pin: target.pin } } }], { ...options, label: `pinned ${item.id} to ${target.label.replace(/^Pin to /, '')}` });
  } else if (drag.kind === 'shot' && target) {
    const item = item0(drag);
    const entry = state.model.shots.get(item.id);
    const ops = [];
    if (target.scene === entry.scene.id) {
      const index = target.gap > entry.index ? target.gap - 1 : target.gap;
      if (index !== entry.index) ops.push({ move_shot: { shot: item.id, index } });
    } else {
      ops.push({ move_shot_between_scenes: { shot: item.id, scene: target.scene, index: target.gap } });
    }
    if (ops.length && item.stored) ops.push({ move_node: { node: item.key, position: pos(item) } });
    if (ops.length) optimisticCommit(ops, { ...options, what: 'Reorder' });
    else rebuild();
  } else if (dx || dy) {
    optimisticCommit(drag.items.map((item) => ({ move_node: { node: item.key, position: pos(item) } })), options);
  } else {
    rebuild();
  }
  announce?.();
}

/** A free sticky dropped on a shot node, a panel thumbnail or a take tab pins to it (UX 3.2). */
function pinDropTarget(clientX, clientY) {
  for (const el of document.querySelectorAll('.drop-hover')) el.classList.remove('drop-hover');
  const under = document.elementFromPoint(clientX, clientY);
  if (!under) return null;
  const pinEl = under.closest('[data-pin]');
  if (pinEl) { pinEl.classList.add('drop-hover'); return { pin: pinEl.dataset.pin, label: `Pin to ${pinEl.dataset.pinLabel}` }; }
  const node = under.closest('.node');
  if (node) {
    const entry = state.model.shots.get(node.dataset.shot);
    return entry ? { pin: `shot:${entry.shot.id}`, label: `Pin to ${entry.seq}` } : null;
  }
  return null;
}
// sticky drags can leave the graph for the inspector: follow the pointer on the whole window
window.addEventListener('pointermove', (event) => {
  if (state.drag?.kind === 'sticky' && !els.graph.contains(event.target)) {
    state.pointer = { x: event.clientX, y: event.clientY, alt: event.altKey };
    scheduleFrame();
  }
});

// ---------------------------------------------------------------- clicks, double-clicks, wheel

els.graph.addEventListener('click', (event) => {
  const hit = hitTarget(event.target);
  if (hit.kind === 'ghost') addShotToScene(hit.id, null);
});
els.graph.addEventListener('dblclick', (event) => {
  const hit = hitTarget(event.target);
  if (hit.kind === 'shot') { selectOnly('shot', hit.id, { focus: true }); frameBox(worldBounds([hit.id]), 1.5); }
  else if (hit.kind === 'scene') startRenameScene(hit.id);
  else if (hit.kind === 'pill') viewCut(hit.id);
  else if (hit.kind === 'sticky' && !hit.draft) selectOnly('sticky', hit.id);
});
els.graph.addEventListener('scroll', () => { els.graph.scrollTop = 0; els.graph.scrollLeft = 0; });

els.graph.addEventListener('wheel', (event) => {
  if (!state.doc || !els.review.hidden) return;
  event.preventDefault();
  if (event.ctrlKey || event.metaKey) {
    const factor = Math.exp(-event.deltaY * (event.ctrlKey && !event.metaKey ? 0.01 : 0.002));
    zoomAt(event.clientX, event.clientY, factor);
    return;
  }
  // UX 3.3: deltaX or a fractional deltaY is a trackpad pan; whole-line or 120-step wheel deltas zoom
  const legacy = event.wheelDeltaY;
  const mouse = event.deltaMode === 1 || (event.deltaX === 0 && (typeof legacy === 'number' && legacy !== 0
    ? legacy % 120 === 0 : Number.isInteger(event.deltaY)));
  if (mouse && !event.shiftKey) zoomAt(event.clientX, event.clientY, Math.exp(-Math.sign(event.deltaY) * Math.min(Math.abs(event.deltaY), 120) * 0.0015));
  else {
    state.view.x -= event.shiftKey && event.deltaX === 0 ? event.deltaY : event.deltaX;
    state.view.y -= event.shiftKey && event.deltaX === 0 ? 0 : event.deltaY;
    applyView();
  }
}, { passive: false });

// Safari reports pinch as gesture events rather than ctrl+wheel
let gestureScale = 1;
els.graph.addEventListener('gesturestart', (event) => { event.preventDefault(); gestureScale = 1; });
els.graph.addEventListener('gesturechange', (event) => {
  event.preventDefault();
  const p = state.pointer || { x: event.clientX, y: event.clientY };
  zoomAt(p.x, p.y, event.scale / gestureScale);
  gestureScale = event.scale;
});

els.graph.addEventListener('contextmenu', (event) => {
  if (!state.doc) return;
  const hit = hitTarget(event.target);
  if (hit.kind === 'ui') return;
  event.preventDefault();
  const items = [];
  if (hit.kind === 'shot') {
    if (!state.sel.shots.has(hit.id)) selectOnly('shot', hit.id);
    items.push({ label: 'Add shot after', key: 'A', run: () => addShot() });
    items.push({ label: 'Tidy to auto-layout', key: 'Shift+T', run: () => tidySelection() });
    items.push({ sep: true });
    items.push({ label: state.sel.shots.size > 1 ? `Remove ${state.sel.shots.size} shots` : 'Remove shot', key: 'Del', danger: true, run: () => removeSelection() });
  } else if (hit.kind === 'scene') {
    selectOnly('scene', hit.id);
    items.push({ label: 'Add shot at the end', run: () => addShotToScene(hit.id, null) });
    items.push({ label: 'Add scene after', key: 'Shift+A', run: () => addScene() });
    items.push({ label: 'Rename scene', run: () => startRenameScene(hit.id) });
    items.push({ sep: true });
    items.push({ label: 'Remove scene', key: 'Del', danger: true, run: () => removeSelection() });
  } else if (hit.kind === 'sticky' && !hit.draft) {
    selectOnly('sticky', hit.id);
    items.push({ label: 'Remove sticky', key: 'Del', danger: true, run: () => removeSelection() });
  } else {
    const where = toWorld(event.clientX, event.clientY);
    items.push({ label: 'New note here', key: 'N', run: () => startFreeSticky(where) });
    items.push({ label: 'Add scene', key: 'Shift+A', run: () => addScene() });
    items.push({ label: 'Frame everything', key: 'F', run: () => frameBox(worldBounds(null)) });
  }
  openMenu(items, { x: event.clientX, y: event.clientY });
});

// ---------------------------------------------------------------- scene rename

function startRenameScene(sceneId) {
  const rec = frameEls.get(sceneId);
  const entry = state.model.scenes.get(sceneId);
  if (!rec || !entry) return;
  rec.renaming = true;
  const base = state.version;
  const input = h('input', { class: 'frame-title-input', value: entry.scene.title || '', 'aria-label': 'Scene title' });
  rec.title.replaceWith(input);
  input.focus({ preventScroll: true });
  input.select();
  let done = false;
  const finish = (save) => {
    if (done) return;
    done = true;
    rec.renaming = false;
    input.replaceWith(rec.title);
    rec.sig = '';
    const title = input.value.trim();
    if (save && title !== (entry.scene.title || '')) commit([{ update_scene: { scene: sceneId, patch: { title } } }], { base, what: 'Rename' });
    else rebuild();
  };
  input.addEventListener('keydown', (event) => {
    event.stopPropagation();
    if (event.key === 'Enter') finish(true);
    else if (event.key === 'Escape') finish(false);
  });
  input.addEventListener('pointerdown', (event) => event.stopPropagation());
  input.addEventListener('blur', () => finish(true));
}

// ======================================================================== inspector

const insp = { key: null, fields: new Map(), parts: null, sigs: {}, previewUrl: '', previewObjectUrl: '', layersOpen: false, replyDrafts: new Map(), newSticky: { text: '', kind: 'note', pin: 'shot' } };
let focusedField = null;

function renderInspector() {
  if (!state.doc) { els.inspector.replaceChildren(); insp.key = null; return; }
  const primary = state.primary;
  if (primary?.type === 'shot' && state.model.shots.has(primary.id)) return renderShotInspector(state.model.shots.get(primary.id));
  if (primary?.type === 'sticky' && state.model.stickies.has(primary.id)) return renderStickyInspector(primary.id);
  return renderSummary();
}

function resetInspector(key) {
  if (insp.previewObjectUrl) URL.revokeObjectURL(insp.previewObjectUrl);
  insp.key = key;
  insp.fields.clear();
  insp.parts = null;
  insp.sigs = {};
  insp.previewUrl = '';
  insp.previewObjectUrl = '';
  els.inspector.replaceChildren();
}

/** Rebuilds a section without losing the caret of a focused input inside it. */
function preserveFocus(container, build) {
  const active = document.activeElement;
  let saved = null;
  if (active && container.contains(active) && active.dataset?.key) {
    saved = { key: active.dataset.key, value: active.value, start: active.selectionStart, end: active.selectionEnd };
  }
  build();
  if (!saved) return;
  const el = container.querySelector(`[data-key="${CSS.escape(saved.key)}"]`);
  if (!el) return;
  if (saved.value !== undefined && 'value' in el) el.value = saved.value;
  el.focus({ preventScroll: true });
  try { if (saved.start !== null && saved.start !== undefined) el.setSelectionRange(saved.start, saved.end); } catch { /* not a text input */ }
}

// ---------------------------------------------------------------- summary and removed note

function renderSummary() {
  const doc = state.doc;
  const key = 'summary';
  const shots = state.model.order.length;
  const frames = state.model.order.reduce((sum, id) => sum + Math.round((state.model.shots.get(id).shot.duration || 0) * doc.fps), 0);
  const open = doc.stickies.filter((s) => !s.reply_to && !s.resolved).length;
  const active = doc.cuts.find((cut) => cut.id === doc.active_cut);
  const viewed = state.viewCut && doc.cuts.find((cut) => cut.id === state.viewCut);
  const sig = JSON.stringify([doc.title, doc.scenes.length, shots, frames, open, active?.name, viewed?.name, state.sequence?.frames, state.removedBy]);
  if (insp.key === key && insp.sigs.summary === sig) return;
  if (insp.key !== key) resetInspector(key);
  insp.sigs.summary = sig;
  const rows = [
    ['Scenes', String(doc.scenes.length)],
    ['Shots', String(shots)],
    ['Story length', `${fmtDuration(frames, doc.fps)} (${frames} f @ ${doc.fps})`],
    ['Open stickies', String(open)],
    ['Plays', active ? `Cut "${active.name}"` : 'Story order'],
  ];
  if (viewed && state.sequence?.cut === viewed.id) rows.push([`Cut "${viewed.name}"`, `${fmtDuration(state.sequence.frames, doc.fps)} (${state.sequence.frames} f)`]);
  els.inspector.replaceChildren(h('div', { class: 'insp-scroll' },
    state.removedBy ? h('div', { class: 'removed-note' }, 'The selected shot was removed by ', h('strong', { text: state.removedBy }), '.') : null,
    h('div', { class: 'summary' },
      h('h2', { text: doc.title || state.project }),
      h('dl', null, rows.map(([term, value]) => [h('dt', { text: term }), h('dd', { text: value })]))),
    doc.scenes.length ? h('p', { class: 'insp-empty', text: 'Select a shot to see its panels, takes and notes.' }) : null,
  ));
}

// ---------------------------------------------------------------- shot inspector

function renderShotInspector(entry) {
  const shot = entry.shot;
  const key = `shot:${shot.id}`;
  if (insp.key !== key) {
    resetInspector(key);
    buildShotSkeleton(shot.id);
  }
  const view = shotView(shot);
  patchHeader(entry);
  patchPreview(entry, view);
  patchStrip(entry, view);
  patchTakes(entry, view);
  for (const rec of insp.fields.values()) syncField(rec);
  patchPanelFields(entry, view);
  patchLayers(entry, view);
  patchShotStickies(entry, view);
}

function buildShotSkeleton(shotId) {
  const seq = h('span', { class: 'insp-seq' });
  const title = makeField({
    key: `${shotId}:title`, label: 'Title', className: 'insp-title', bare: true,
    get: () => shotEntry(shotId)?.shot.title || '',
    toOps: (value) => ({ ops: [{ update_shot: { shot: shotId, patch: { title: value.trim() } } }] }),
  });
  const status = h('button', { class: 'status-pill', type: 'button', 'aria-haspopup': 'menu', title: 'Status (keys 1 to 4)' });
  status.addEventListener('click', () => {
    const rect = status.getBoundingClientRect();
    openMenu(STATUSES.map((value, index) => ({
      label: STATUS_LABEL[value], key: String(index + 1), status: value, on: shotStatus(shotEntry(shotId).shot) === value,
      run: () => setStatusFor([shotId], value),
    })), { x: rect.left, y: rect.bottom + 4 }, status);
  });
  const header = h('div', { class: 'insp-header' }, seq, title.wrap, status);
  const previewImg = h('img', { alt: '' });
  const previewBar = h('div', { class: 'bar', hidden: true });
  const previewEmpty = h('div', { class: 'empty-msg', hidden: true });
  const layerBox = h('div', { class: 'layer-box', hidden: true });
  const preview = h('div', { class: 'preview', tabindex: '0', role: 'img', title: 'Double-click or press Enter to review the panel full size' }, previewImg, layerBox, previewBar, previewEmpty);
  preview.addEventListener('dblclick', () => openReview());
  preview.addEventListener('keydown', (event) => { if (event.key === 'Enter') { event.preventDefault(); openReview(); } });
  const warn = h('div', { class: 'preview-warn', hidden: true });
  const strip = h('div', { class: 'section' });
  const panelFields = h('div', { class: 'panel-fields' });
  strip.append(panelFields);
  const takes = h('div', { class: 'section' });
  const fields = h('div', { class: 'section' });
  const fieldsGrid = h('div', { class: 'fields' });
  fields.append(fieldsGrid);
  const textField = (name, label, multiline) => makeField({
    key: `${shotId}:${name}`, label, multiline,
    get: () => shotEntry(shotId)?.shot[name] || '',
    toOps: (value) => ({ ops: [{ update_shot: { shot: shotId, patch: { [name]: value } } }] }),
  });
  const durationField = makeField({
    key: `${shotId}:duration`, label: 'Duration', number: true,
    get: () => { const d = shotEntry(shotId)?.shot.duration; return d === undefined ? '' : String(Math.round(d * 1000) / 1000); },
    toOps: (value) => {
      const seconds = Number(value);
      if (!value.trim() || !Number.isFinite(seconds) || seconds <= 0) return { error: 'Enter the length in seconds, above 0.' };
      return { ops: [{ update_shot: { shot: shotId, patch: { duration: seconds } } }] };
    },
  });
  const frames = h('span', { class: 'frames' });
  durationField.framesEl = frames;
  durationField.el.addEventListener('input', () => updateFramesLabel(durationField));
  const durationRow = h('div', { class: 'duration-row' }, durationField.el, frames);
  durationField.wrap.prepend(durationRow);
  const rows = [
    textField('action', 'Action', true), textField('dialogue', 'Dialogue', true), textField('speaker', 'Speaker'),
    textField('camera', 'Camera'), durationField, textField('notes', 'Shot notes', true),
  ];
  for (const rec of rows) fieldsGrid.append(h('label', { for: rec.el.id, text: rec.label }), rec.wrap);
  const layers = h('details', { class: 'section layers' });
  layers.open = insp.layersOpen;
  layers.addEventListener('toggle', () => { insp.layersOpen = layers.open; });
  const stickies = h('div', { class: 'section' });
  const pinned = h('div', { class: 'insp-pinned' }, header, preview, warn);
  els.inspector.replaceChildren(pinned, h('div', { class: 'insp-scroll' }, strip, takes, fields, layers, stickies));
  insp.parts = { seq, status, preview, previewImg, previewBar, previewEmpty, layerBox, warn, strip, panelFields, takes, layers, stickies };
}

function patchHeader(entry) {
  const { seq, status } = insp.parts;
  seq.textContent = entry.seq;
  const value = shotStatus(entry.shot);
  status.textContent = STATUS_LABEL[value];
  status.style.setProperty('--sw', `var(--status-${value})`);
  status.setAttribute('aria-label', `Status: ${STATUS_LABEL[value]}. Change status`);
}

// ---------------------------------------------------------------- preview

function previewWidth() {
  const width = Math.max(120, els.inspector.clientWidth - 24);
  return clamp(Math.round(width * (window.devicePixelRatio || 1)), 16, 4096);
}

function patchPreview(entry, view) {
  const parts = insp.parts;
  const format = state.doc.format;
  parts.preview.style.aspectRatio = `${format.width} / ${format.height}`;
  if (!view.take || !view.panel) {
    parts.previewImg.hidden = true;
    parts.previewBar.hidden = true;
    parts.warn.hidden = true;
    insp.previewUrl = '';
    parts.previewEmpty.hidden = false;
    parts.previewEmpty.replaceChildren(
      h('span', { text: view.take ? `${view.take.name || 'This take'} has no panels.` : 'This shot has no takes.' }),
      view.take ? h('button', { class: 'btn small', type: 'button', text: 'Add panel', onclick: () => addPanel(entry.shot.id, view.take.id, 0) }) : null,
    );
    return;
  }
  parts.previewEmpty.hidden = true;
  parts.previewImg.hidden = false;
  parts.preview.setAttribute('aria-label', `Panel ${view.take.panels.indexOf(view.panel) + 1} of ${view.take.name || 'take'}`);
  loadPreview(panelUrl(entry.shot.id, view.take.id, view.panel, previewWidth()));
}

async function loadPreview(url) {
  if (insp.previewUrl === url) return;
  insp.previewUrl = url;
  const parts = insp.parts;
  parts.previewBar.hidden = false;
  if (parts.previewImg.getAttribute('src')) parts.previewImg.classList.add('stale');
  let response;
  try { response = await fetch(url); } catch { response = null; }
  if (insp.previewUrl !== url || !insp.parts) return;
  if (!response || !response.ok) {
    let message = 'The panel could not be rendered.';
    try { const body = await response.json(); message = body.error?.message || message; } catch { /* not JSON */ }
    parts.previewBar.hidden = true;
    parts.previewImg.classList.remove('stale');
    parts.warn.hidden = false;
    parts.warn.textContent = message;
    return;
  }
  let warnings = [];
  try { warnings = JSON.parse(response.headers.get('X-Render-Warnings') || '[]'); } catch { warnings = []; }
  const blob = await response.blob();
  if (insp.previewUrl !== url || !insp.parts) return;
  const objectUrl = URL.createObjectURL(blob);
  const img = parts.previewImg;
  img.onload = () => {
    if (insp.previewObjectUrl && insp.previewObjectUrl !== objectUrl) URL.revokeObjectURL(insp.previewObjectUrl);
    insp.previewObjectUrl = objectUrl;
    img.classList.remove('stale');
    parts.previewBar.hidden = true;
  };
  img.src = objectUrl;
  const text = (Array.isArray(warnings) ? warnings : []).map((w) => (typeof w === 'string' ? w : w.message || JSON.stringify(w))).join('; ');
  parts.warn.hidden = !text;
  parts.warn.textContent = text;
}

// ---------------------------------------------------------------- panel strip

function patchStrip(entry, view) {
  const { strip, panelFields } = insp.parts;
  const shot = entry.shot;
  const take = view.take;
  const thumbs = take ? take.panels.map((panel) => [panel.id, panel.time, panelUrl(shot.id, take.id, panel, 144)]) : [];
  const sig = JSON.stringify([take?.id, thumbs, view.panel?.id, NODE_THUMB_H]);
  if (insp.sigs.strip === sig) return;
  insp.sigs.strip = sig;
  preserveFocus(strip, () => {
    for (const child of [...strip.children]) if (child !== panelFields) child.remove();
    if (!take) return;
    const head = h('div', { class: 'section-head' }, 'Panels', h('span', { class: 'count', text: String(take.panels.length) }));
    const row = h('div', { class: 'strip', role: 'listbox', 'aria-label': 'Panels' });
    take.panels.forEach((panel, index) => {
      const selected = panel.id === view.panel?.id;
      const item = h('button', {
        class: `strip-item${selected ? ' selected' : ''}`, type: 'button', role: 'option', 'aria-selected': String(selected),
        'aria-label': `Panel ${index + 1}, ${fmtSeconds(panel.time)}`,
        dataset: { key: `strip:${panel.id}`, pin: `panel:${shot.id}/${take.id}/${panel.id}`, pinLabel: `panel ${index + 1}` },
      },
      h('div', { class: 'st-img', style: { height: `${Math.round(72 * state.doc.format.height / state.doc.format.width)}px` } },
        h('img', { alt: '', loading: 'lazy', decoding: 'async', src: panelUrl(shot.id, take.id, panel, 144), draggable: 'false' })),
      h('span', { class: 'st-time', text: fmtSeconds(panel.time) }));
      item.addEventListener('click', () => selectPanel(shot.id, panel.id));
      item.addEventListener('keydown', (event) => {
        if (event.key === 'Delete' || event.key === 'Backspace') {
          event.preventDefault();
          event.stopPropagation();
          commit([{ remove_panel: { shot: shot.id, take: take.id, panel: panel.id } }], { what: 'Remove panel' });
        }
      });
      row.append(item);
    });
    const add = h('button', { class: 'strip-add', type: 'button', html: ICON_PLUS, 'aria-label': 'Add panel after the selected one', title: 'Add panel after the selected one' });
    const selectedIndex = take.panels.findIndex((panel) => panel.id === view.panel?.id);
    add.addEventListener('click', () => addPanel(shot.id, take.id, selectedIndex + 1));
    row.append(add);
    strip.insertBefore(head, panelFields);
    strip.insertBefore(row, panelFields);
  });
}

function selectPanel(shotId, panelId) {
  commitFocusedField();
  const entry = shotEntry(shotId);
  if (!entry) return;
  const view = shotView(entry.shot);
  view.ui.panel = panelId;
  renderInspector();
}
function stepPanel(delta) {
  const entry = state.primary?.type === 'shot' && shotEntry(state.primary.id);
  if (!entry) return;
  const { take, panel } = shotView(entry.shot);
  if (!take || !take.panels.length) return;
  const index = clamp(take.panels.indexOf(panel) + delta, 0, take.panels.length - 1);
  selectPanel(entry.shot.id, take.panels[index].id);
}

function addPanel(shotId, takeId, index) {
  commit([{ add_panel: { shot: shotId, take: takeId, index } }], {
    what: 'Add panel',
    onDone: (result) => {
      const panelId = (result.ids || []).find((id) => id.startsWith('panel-'));
      if (panelId) { const ui = state.shotUi.get(shotId); if (ui) { ui.take = takeId; ui.panel = panelId; } renderInspector(); }
    },
  });
}

function patchPanelFields(entry, view) {
  const box = insp.parts.panelFields;
  const panel = view.panel;
  const key = panel ? `${entry.shot.id}/${view.take.id}/${panel.id}` : '';
  if (box.dataset.panel !== key) {
    box.dataset.panel = key;
    for (const [fieldKey] of insp.fields) if (fieldKey.startsWith('panel:')) insp.fields.delete(fieldKey);
    box.replaceChildren();
    if (!panel) return;
    const shotId = entry.shot.id, takeId = view.take.id, panelId = panel.id;
    const currentPanel = () => takeOf(shotEntry(shotId)?.shot || { takes: [] }, takeId)?.panels.find((p) => p.id === panelId);
    const time = makeField({
      key: `panel:${key}:time`, label: 'Time', number: true,
      get: () => { const p = currentPanel(); return p ? String(Math.round((p.time || 0) * 1000) / 1000) : ''; },
      toOps: (value) => {
        const seconds = Number(value);
        if (!value.trim() || !Number.isFinite(seconds) || seconds < 0) return { error: 'Enter seconds from the shot start, 0 or more.' };
        return { ops: [{ update_panel: { shot: shotId, take: takeId, panel: panelId, patch: { time: seconds } } }] };
      },
    });
    const direction = makeField({
      key: `panel:${key}:direction`, label: 'Direction',
      get: () => currentPanel()?.direction || '',
      toOps: (value) => ({ ops: [{ update_panel: { shot: shotId, take: takeId, panel: panelId, patch: { direction: value } } }] }),
    });
    for (const rec of [time, direction]) { box.append(h('label', { for: rec.el.id, text: rec.label }), rec.wrap); syncField(rec); }
  }
}

// ---------------------------------------------------------------- takes

function patchTakes(entry, view) {
  const box = insp.parts.takes;
  const shot = entry.shot;
  const sig = JSON.stringify([shot.takes.map((t) => [t.id, t.name, t.panels.length]), shot.selected_take, view.take?.id]);
  if (insp.sigs.takes === sig) return;
  insp.sigs.takes = sig;
  preserveFocus(box, () => {
    box.replaceChildren();
    const tabs = h('div', { class: 'takes', role: 'tablist', 'aria-label': 'Takes' });
    shot.takes.forEach((take, index) => {
      const viewed = take.id === view.take?.id;
      const selected = take.id === shot.selected_take;
      const tab = h('button', {
        class: `take-tab${viewed ? ' viewed' : ''}`, type: 'button', role: 'tab', 'aria-selected': String(viewed),
        title: `${take.name || `Take ${index + 1}`}${selected ? ' (the take this shot uses)' : ''}. Right-click for more.`,
        dataset: { key: `take:${take.id}`, pin: `take:${shot.id}/${take.id}`, pinLabel: `take ${take.name || index + 1}` },
      }, selected ? h('i', { class: 'sel-dot', 'aria-label': 'used' }) : null, h('span', { text: take.name || `Take ${index + 1}` }));
      tab.addEventListener('click', () => { commitFocusedField(); view.ui.take = take.id; view.ui.panel = null; renderInspector(); });
      tab.addEventListener('contextmenu', (event) => { event.preventDefault(); takeMenu(shot.id, take, { x: event.clientX, y: event.clientY }); });
      tabs.append(tab);
    });
    const add = iconButton('Add a blank take', ICON_PLUS, () => {
      commit([{ add_take: { shot: shot.id, name: `Take ${shot.takes.length + 1}` } }], {
        what: 'Add take',
        onDone: (result) => {
          const takeId = (result.ids || []).find((id) => id.startsWith('take-'));
          if (takeId) { view.ui.take = takeId; view.ui.panel = null; renderInspector(); }
        },
      });
    });
    tabs.append(add);
    box.append(h('div', { class: 'section-head' }, 'Takes', h('span', { class: 'count', text: String(shot.takes.length) })), tabs);
    const actions = h('div', { class: 'take-actions' });
    if (view.take && view.take.id !== shot.selected_take) {
      actions.append(h('button', {
        class: 'btn primary small', type: 'button', text: `Use ${view.take.name || 'this take'}`,
        onclick: () => commit([{ select_take: { shot: shot.id, take: view.take.id } }], { what: 'Use take' }),
      }), h('span', { class: 'preview-warn', style: { margin: 0 }, text: 'Previewing. Nothing changes until you use it.' }));
    }
    if (view.take) {
      const more = h('button', { class: 'btn small', type: 'button', text: 'Take menu', 'aria-haspopup': 'menu', title: `Duplicate or remove ${view.take.name || 'this take'}` });
      more.addEventListener('click', () => { const r = more.getBoundingClientRect(); takeMenu(shot.id, view.take, { x: r.left, y: r.bottom + 4 }, more); });
      tabs.append(more);
    }
    if (actions.childElementCount) box.append(actions);
  });
}

function takeMenu(shotId, take, at, anchor) {
  openMenu([
    { label: `Duplicate ${take.name || 'take'}`, run: () => commit([{ duplicate_take: { shot: shotId, take: take.id } }], { what: 'Duplicate take' }) },
    { label: `Remove ${take.name || 'take'}`, danger: true, run: () => commit([{ remove_take: { shot: shotId, take: take.id } }], { what: 'Remove take', label: `removed ${take.name || take.id}. Cmd+Z to undo` }) },
  ], at, anchor);
}

// ---------------------------------------------------------------- layers (read-only in S9)

const LAYER_GLYPH = { image: '▣', text: 'T', solid: '■', box: '□' };
function patchLayers(entry, view) {
  const box = insp.parts.layers;
  const layers = view.panel ? [...view.panel.layers].reverse() : [];
  const sig = JSON.stringify([view.panel?.id, layers]);
  if (insp.sigs.layers === sig) return;
  insp.sigs.layers = sig;
  box.hidden = !view.panel;
  box.replaceChildren(h('summary', { class: 'section-head' }, h('span', { class: 'tw', text: '›' }), 'Layers', h('span', { class: 'count', text: String(layers.length) })));
  if (!layers.length) { box.append(h('div', { class: 'preview-warn', style: { margin: 0 }, text: 'No layers on this panel.' })); return; }
  for (const layer of layers) {
    const label = layer.label || (layer.type === 'text' ? layer.text : layer.type === 'image' ? layer.src : '') || layer.type;
    const row = h('div', { class: `layer-row${layer.hidden ? ' hidden-layer' : ''}` },
      h('span', { class: 'glyph', text: LAYER_GLYPH[layer.type] || '?', title: layer.type }),
      h('span', { class: 'lbl', text: label, title: label }),
      layer.hidden ? h('span', { html: ICON_EYE_OFF, title: 'Hidden', 'aria-label': 'Hidden' }) : null);
    row.addEventListener('pointerenter', () => showLayerBox(layer));
    row.addEventListener('pointerleave', () => { insp.parts.layerBox.hidden = true; });
    box.append(row);
  }
}
function showLayerBox(layer) {
  const { width, height } = state.doc.format;
  const boxEl = insp.parts.layerBox;
  Object.assign(boxEl.style, {
    left: `${(layer.x / width) * 100}%`, top: `${(layer.y / height) * 100}%`,
    width: `${(layer.width / width) * 100}%`, height: `${(layer.height / height) * 100}%`,
  });
  boxEl.hidden = false;
}

// ---------------------------------------------------------------- panel review overlay

function openReview() {
  const entry = state.primary?.type === 'shot' && shotEntry(state.primary.id);
  if (!entry) return;
  const { take, panel } = shotView(entry.shot);
  if (!take || !panel) return;
  els.review.hidden = false;
  const width = clamp(Math.round(els.graph.clientWidth * (window.devicePixelRatio || 1)), 16, 4096);
  els.reviewImg.src = panelUrl(entry.shot.id, take.id, panel, width);
  els.reviewImg.alt = `Panel ${take.panels.indexOf(panel) + 1} of shot ${entry.seq}`;
  els.reviewCaption.textContent = `${entry.seq} ${entry.shot.title || 'Untitled'}, panel ${take.panels.indexOf(panel) + 1} of ${take.panels.length}. Left and Right step, Esc returns.`;
}
function closeReview() { els.review.hidden = true; els.reviewImg.removeAttribute('src'); }

// ---------------------------------------------------------------- editable fields

let fieldSeq = 0;
/**
 * An inspector field. Commits on blur, Enter (single line) or Cmd/Ctrl+Enter (multi-line); Esc
 * reverts. The base version is the one the person started typing on, so an agent's write to the
 * same thing in the meantime comes back as a conflict instead of being overwritten (AC7).
 */
function makeField(spec) {
  const id = `f${++fieldSeq}`;
  const el = spec.multiline
    ? h('textarea', { id, rows: '1', dataset: { key: spec.key }, spellcheck: 'true' })
    : h('input', { id, type: 'text', dataset: { key: spec.key }, inputmode: spec.number ? 'decimal' : null, spellcheck: spec.number ? 'false' : 'true' });
  if (spec.className) el.className = spec.className;
  if (spec.bare) el.setAttribute('aria-label', spec.label);
  const remote = h('div', { class: 'remote-dot', hidden: true });
  const error = h('div', { class: 'field-error', hidden: true, role: 'alert' });
  const conflict = h('div', { class: 'conflict-bar', hidden: true, role: 'alert' });
  const wrap = spec.bare ? h('div', { class: 'field', style: { flex: '1', minWidth: '0' } }, el, remote, error, conflict) : h('div', { class: 'field' }, el, remote, error, conflict);
  const rec = { ...spec, el, wrap, remote, error, conflict, start: null, base: null, lastSeen: null, dirty: false, cancel: false };
  const nudge = debounce(() => commitField(rec, true), 500);
  el.addEventListener('focus', () => {
    focusedField = rec;
    if (!rec.dirty) { rec.start = el.value; rec.base = state.version; }
  });
  el.addEventListener('blur', () => {
    if (focusedField === rec) focusedField = null;
    nudge.cancel();
    if (rec.cancel) { rec.cancel = false; return; }
    commitField(rec);
  });
  el.addEventListener('input', () => { if (spec.multiline) autoGrow(el); });
  el.addEventListener('keydown', (event) => {
    event.stopPropagation();
    if (event.key === 'Escape') {
      event.preventDefault();
      rec.cancel = true;
      rec.dirty = false;
      el.value = rec.get();
      clearFieldNotes(rec);
      updateFramesLabel(rec);
      if (spec.multiline) autoGrow(el);
      el.blur();
      els.graph.focus({ preventScroll: true });
    } else if (event.key === 'Enter' && (!spec.multiline || event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      commitField(rec);
    } else if (spec.number && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      const step = event.shiftKey ? 1 : 0.1;
      const current = Number(el.value) || 0;
      const next = Math.max(0, Math.round((current + (event.key === 'ArrowUp' ? step : -step)) * 1000) / 1000);
      el.value = String(next);
      updateFramesLabel(rec);
      nudge();
    }
  });
  insp.fields.set(spec.key, rec);
  return rec;
}

function autoGrow(el) {
  el.style.height = 'auto';
  el.style.height = `${el.scrollHeight + 2}px`;
}
function updateFramesLabel(rec) {
  if (!rec.framesEl) return;
  const seconds = Number(rec.el.value);
  rec.framesEl.textContent = Number.isFinite(seconds) && seconds > 0 ? `${Math.round(seconds * state.doc.fps)}f @ ${state.doc.fps}` : '';
}
function clearFieldNotes(rec) {
  rec.remote.hidden = true;
  rec.error.hidden = true;
  rec.conflict.hidden = true;
}

/** Brings a field up to the document; never replaces text the person is typing. */
function syncField(rec) {
  const current = rec.get();
  const editing = document.activeElement === rec.el || rec.dirty;
  if (editing) {
    if (rec.lastSeen !== null && current !== rec.lastSeen && current !== rec.el.value) {
      rec.remote.hidden = false;
      rec.remote.textContent = `${state.remoteName || 'Someone'} changed this`;
    }
  } else if (rec.el.value !== current) {
    rec.el.value = current;
    if (rec.lastSeen !== null && state.remoteName) {
      rec.wrap.classList.remove('tint');
      void rec.wrap.offsetWidth;
      rec.wrap.classList.add('tint');
    }
  }
  rec.lastSeen = current;
  updateFramesLabel(rec);
  if (rec.multiline) requestAnimationFrame(() => autoGrow(rec.el));
}

function commitField(rec, keepFocus = false) {
  const raw = rec.el.value;
  const current = rec.get();
  if (raw === current) {
    rec.dirty = false;
    rec.start = raw;
    rec.base = state.version;
    rec.error.hidden = true;
    return;
  }
  if (raw === rec.start && !rec.dirty) return;
  const result = rec.toOps(raw);
  if (result.error) { showFieldError(rec, { message: result.error }); rec.dirty = true; return; }
  const base = rec.base || state.version;
  const startValue = rec.start;
  rec.dirty = true;
  rec.start = raw;
  rec.base = null;
  const done = () => {
    rec.dirty = false;
    rec.error.hidden = true;
    rec.conflict.hidden = true;
    rec.remote.hidden = true;
    rec.base = state.version;
    if (keepFocus || document.activeElement === rec.el) rec.start = rec.el.value;
  };
  const fail = (error) => { showFieldError(rec, error); };
  commit(result.ops, {
    base, what: rec.label, onDone: done, onError: fail,
    onOffline: () => showFieldError(rec, { message: 'Not saved: storyboard is offline. Your text is kept and saves when it reconnects.' }),
    onConflict: (error, others) => {
      const now = rec.get();
      if (now === startValue) {
        commit(result.ops, { what: rec.label, onDone: done, onError: fail });
      } else {
        showFieldConflict(rec, raw, now, others.length ? others : error.intervening);
      }
    },
  });
}

function showFieldError(rec, error) {
  rec.error.hidden = false;
  const valid = error.valid?.length ? ` Valid: ${error.valid.join(', ')}.` : '';
  rec.error.textContent = `${error.message}${error.hint ? `. ${error.hint}` : ''}.${valid}`.replace(/\.\./g, '.');
}

/** UX 5: "codex changed this first", the current value, Keep theirs or Use mine. */
function showFieldConflict(rec, mine, theirs, intervening) {
  const who = [...new Set(intervening.map((r) => eventAuthor(r.author).name))].join(', ') || 'Someone';
  rec.dirty = false;
  rec.el.value = theirs;
  rec.lastSeen = theirs;
  if (rec.multiline) autoGrow(rec.el);
  updateFramesLabel(rec);
  rec.remote.hidden = true;
  rec.conflict.hidden = false;
  rec.conflict.replaceChildren(
    h('div', null, h('span', { class: 'who', text: who }), ' changed this first.'),
    intervening.length ? h('ul', null, intervening.slice(0, 5).map((r) => h('li', { text: `${eventAuthor(r.author).name}: ${r.summary}` }))) : null,
    h('div', { text: 'Your draft:' }),
    h('div', { class: 'cur', text: mine || '(empty)' }),
    h('div', { class: 'row' },
      h('button', { class: 'btn small', type: 'button', text: 'Keep theirs', onclick: () => { rec.conflict.hidden = true; rec.start = rec.get(); } }),
      h('button', {
        class: 'btn small primary', type: 'button', text: 'Use mine',
        onclick: () => {
          rec.conflict.hidden = true;
          rec.el.value = mine;
          rec.start = theirs;
          rec.base = state.version;
          rec.dirty = true;
          commitField(rec, true);
        },
      })),
  );
}

/** Commits the focused field before the selection or project changes under it. */
function commitFocusedField() {
  const rec = focusedField;
  if (!rec) return;
  commitField(rec, true);
}

// ======================================================================== stickies

function stickyActivity(root) {
  const replies = state.model.replies.get(root.id) || [];
  return [root, ...replies].reduce((latest, s) => (s.created > latest ? s.created : latest), root.created || '');
}

/** Thread view: root, replies, Resolve, Unpin and a reply field. */
function renderThread(root, groupLabel) {
  const replies = [...(state.model.replies.get(root.id) || [])].sort((a, b) => (a.created < b.created ? -1 : 1));
  const item = (sticky) => {
    const author = stickyAuthor(sticky.author);
    return h('div', { class: 't-item' },
      h('div', { class: 't-meta' },
        h('span', { class: `who ${author.kind}`, text: author.name }),
        h('span', { class: 'kind', text: KIND_GLYPH[sticky.kind] || KIND_GLYPH.note, title: KIND_LABEL[sticky.kind] || 'Note' }),
        h('span', { dataset: { time: sticky.created || '' }, text: relTime(sticky.created) })),
      h('div', { class: 't-text', text: sticky.text }));
  };
  const thread = h('div', { class: `thread${root.resolved ? ' resolved' : ''}` });
  if (groupLabel) thread.append(h('div', { class: 'thread-group', text: groupLabel }));
  thread.append(item(root), ...replies.map(item));
  const actions = h('div', { class: 't-actions' });
  if (!root.resolved) {
    actions.append(h('button', { class: 'link-button', type: 'button', text: 'Resolve', onclick: () => commit([{ resolve_sticky: { sticky: root.id } }], { what: 'Resolve' }) }));
  } else actions.append(h('span', { class: 'preview-warn', style: { margin: 0 }, text: 'Resolved' }));
  const target = pinTarget(root.pin);
  if (target.shot) {
    actions.append(h('button', { class: 'link-button', type: 'button', text: 'Unpin', title: 'Make it a free note on the graph', onclick: () => unpinSticky(root, target.shot) }));
  }
  thread.append(actions);
  if (!root.resolved) {
    const reply = h('textarea', { class: 'reply-input', rows: '1', placeholder: 'Reply', 'aria-label': `Reply to ${stickyAuthor(root.author).name}`, dataset: { key: `reply:${root.id}` } });
    reply.value = insp.replyDrafts.get(root.id) || '';
    reply.addEventListener('input', () => { insp.replyDrafts.set(root.id, reply.value); autoGrow(reply); });
    reply.addEventListener('keydown', (event) => {
      event.stopPropagation();
      if (event.key === 'Enter' && !event.shiftKey) {
        event.preventDefault();
        const text = reply.value.trim();
        if (!text) return;
        commit([{ reply_sticky: { sticky: root.id, text, kind: 'note', author: 'human', created: nowIso() } }], {
          what: 'Reply', onDone: () => { insp.replyDrafts.delete(root.id); },
        });
        insp.replyDrafts.delete(root.id);
        reply.value = '';
      } else if (event.key === 'Escape') { reply.blur(); }
    });
    thread.append(reply);
  }
  return thread;
}

function unpinSticky(sticky, shotId) {
  const p = state.layout.shots.get(shotId);
  const position = p ? { x: Math.round(p.x + NODE_W + 40), y: Math.round(p.y) } : { x: 0, y: 0 };
  commit([
    { update_sticky: { sticky: sticky.id, patch: { pin: 'none' } } },
    { move_node: { node: `sticky:${sticky.id}`, position } },
  ], { what: 'Unpin', label: `unpinned ${sticky.id}` });
}

function patchShotStickies(entry, view) {
  const box = insp.parts.stickies;
  const shot = entry.shot;
  const roots = (state.model.pinnedToShot.get(shot.id) || []);
  const shown = roots.filter((s) => state.showResolved || !s.resolved).sort((a, b) => (stickyActivity(a) > stickyActivity(b) ? -1 : 1));
  const replies = shown.map((s) => (state.model.replies.get(s.id) || []).map((r) => [r.id, r.text]));
  const panelIndex = view.take && view.panel ? view.take.panels.indexOf(view.panel) + 1 : 0;
  const sig = JSON.stringify([shown, replies, state.showResolved, view.take?.id, view.take?.name, view.panel?.id, panelIndex, roots.length]);
  if (insp.sigs.stickies === sig) return;
  insp.sigs.stickies = sig;
  preserveFocus(box, () => {
    box.replaceChildren();
    const resolvedCount = roots.filter((s) => s.resolved).length;
    box.append(h('div', { class: 'section-head' }, 'Stickies', h('span', { class: 'count', text: String(roots.filter((s) => !s.resolved).length) })));
    box.append(newStickyForm(shot, view, panelIndex));
    if (!shown.length) box.append(h('div', { class: 'preview-warn', style: { margin: '4px 0' }, text: roots.length ? 'All notes here are resolved.' : 'No notes on this shot yet.' }));
    for (const root of shown) {
      const target = pinTarget(root.pin);
      let group = null;
      if (target.kind === 'take') group = `Take ${takeOf(shot, target.take)?.name || target.take}`;
      else if (target.kind === 'panel' || target.kind === 'layer') {
        const take = takeOf(shot, target.take);
        const index = take ? take.panels.findIndex((p) => p.id === target.panel) + 1 : 0;
        group = `${take && shot.takes.length > 1 ? `${take.name}, ` : ''}Panel ${index || target.panel}${target.kind === 'layer' ? `, layer ${target.layer}` : ''}`;
      }
      box.append(renderThread(root, group));
    }
    if (resolvedCount) {
      box.append(h('button', {
        class: 'link-button', type: 'button', style: { marginTop: '8px' },
        text: state.showResolved ? 'Hide resolved' : `Show resolved (${resolvedCount})`,
        onclick: () => { state.showResolved = !state.showResolved; insp.sigs.stickies = ''; renderInspector(); },
      }));
    }
  });
}

function newStickyForm(shot, view, panelIndex) {
  const draft = insp.newSticky;
  const text = h('textarea', { rows: '2', placeholder: 'New note on this shot', 'aria-label': 'New sticky text', dataset: { key: `new-sticky:${shot.id}` } });
  text.value = draft.text;
  const kind = h('select', { 'aria-label': 'Kind', dataset: { key: 'new-sticky-kind' } }, KINDS.map((k) => h('option', { value: k, text: KIND_LABEL[k] })));
  kind.value = draft.kind;
  const pins = [['shot', `Shot ${state.model.shots.get(shot.id).seq}`]];
  if (view.take) pins.push(['take', `Take ${view.take.name || ''}`.trim()]);
  if (view.panel) pins.push(['panel', `Panel ${panelIndex}`]);
  const pin = h('select', { 'aria-label': 'Pin to', dataset: { key: 'new-sticky-pin' } }, pins.map(([value, label]) => h('option', { value, text: label })));
  pin.value = pins.some(([value]) => value === draft.pin) ? draft.pin : 'shot';
  const add = h('button', { class: 'btn small primary', type: 'button', text: 'Add note' });
  const submit = () => {
    const value = text.value.trim();
    if (!value) { text.focus(); return; }
    const pinText = pin.value === 'panel' && view.panel ? `panel:${shot.id}/${view.take.id}/${view.panel.id}`
      : pin.value === 'take' && view.take ? `take:${shot.id}/${view.take.id}` : `shot:${shot.id}`;
    commit([{ add_sticky: { text: value, kind: kind.value, author: 'human', pin: pinText, created: nowIso() } }], { what: 'Add note' });
    draft.text = '';
    text.value = '';
  };
  text.addEventListener('input', () => { draft.text = text.value; autoGrow(text); });
  text.addEventListener('keydown', (event) => {
    event.stopPropagation();
    if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) { event.preventDefault(); submit(); }
    if (event.key === 'Escape') text.blur();
  });
  kind.addEventListener('change', () => { draft.kind = kind.value; });
  pin.addEventListener('change', () => { draft.pin = pin.value; });
  add.addEventListener('click', submit);
  return h('div', { class: 'new-sticky' }, text, h('div', { class: 'row' }, kind, h('span', { class: 'preview-warn', style: { margin: 0 }, text: 'on' }), pin, h('span', { style: { flex: '1' } }), add));
}

function renderStickyInspector(id) {
  const sticky = state.model.stickies.get(id);
  const root = sticky.reply_to ? state.model.stickies.get(sticky.reply_to) || sticky : sticky;
  const key = `sticky:${root.id}`;
  const replies = (state.model.replies.get(root.id) || []).map((r) => [r.id, r.text]);
  const sig = JSON.stringify([root, replies]);
  if (insp.key === key && insp.sigs.thread === sig) return;
  if (insp.key !== key) resetInspector(key);
  insp.sigs.thread = sig;
  const author = stickyAuthor(root.author);
  const body = h('div', { class: 'section' },
    h('div', { class: 'section-head' }, `${KIND_LABEL[root.kind] || 'Note'} by `, h('span', { class: `sticky-author ${author.kind}`, text: author.name }), h('span', { class: 'grow' })),
    renderThread(root, pinTarget(root.pin).kind ? null : 'Free on the graph. Drag it onto a shot, a panel or a take to pin it.'));
  preserveFocus(els.inspector, () => els.inspector.replaceChildren(h('div', { class: 'insp-scroll' }, body)));
}

/** UX 3.2: N with nothing selected writes a free sticky at the pointer (or the view centre). */
function startFreeSticky(at) {
  if (!state.doc) return;
  cancelFreeSticky();
  let where = at;
  if (!where) {
    const rect = els.graph.getBoundingClientRect();
    const p = state.pointer;
    const inside = p && p.x >= rect.left && p.x <= rect.right && p.y >= rect.top && p.y <= rect.bottom;
    where = inside ? toWorld(p.x, p.y) : toWorld(rect.left + rect.width / 2 - 100, rect.top + rect.height / 2 - 50);
  }
  const textarea = h('textarea', { 'aria-label': 'New sticky text', placeholder: 'Write a note' });
  const kind = h('select', { 'aria-label': 'Kind' }, KINDS.map((k) => h('option', { value: k, text: KIND_LABEL[k] })));
  kind.style.cssText = 'background:transparent;border:0;color:var(--text-dim);font-size:11px';
  const el = h('div', { class: 'sticky-card draft', style: { transform: `translate(${Math.round(where.x)}px, ${Math.round(where.y)}px)` } },
    textarea, h('div', { class: 'draft-help' }, kind, ' Enter adds it, Esc cancels'));
  els.stickiesLayer.append(el);
  draftSticky = { el, where };
  textarea.focus({ preventScroll: true });
  const submit = () => {
    const text = textarea.value.trim();
    if (!text) { cancelFreeSticky(); return; }
    const id = nextId('sticky', state.model.stickies.keys());
    const position = { x: Math.round(where.x), y: Math.round(where.y) };
    cancelFreeSticky();
    commit([
      { add_sticky: { id, text, kind: kind.value, author: 'human', pin: 'none', created: nowIso() } },
      { move_node: { node: `sticky:${id}`, position } },
    ], { what: 'Add note', label: `added note ${id}` });
  };
  textarea.addEventListener('keydown', (event) => {
    event.stopPropagation();
    if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); submit(); }
    else if (event.key === 'Escape') { event.preventDefault(); cancelFreeSticky(); els.graph.focus({ preventScroll: true }); }
  });
  textarea.addEventListener('blur', () => setTimeout(() => {
    if (draftSticky?.el === el && !el.contains(document.activeElement)) {
      if (textarea.value.trim()) submit(); else cancelFreeSticky();
    }
  }, 0));
}
function cancelFreeSticky() {
  if (!draftSticky) return;
  draftSticky.el.remove();
  draftSticky = null;
}

function newSticky() {
  const primary = state.primary;
  if (primary?.type === 'shot' && state.model.shots.has(primary.id)) {
    if (els.app.classList.contains('inspector-collapsed')) toggleInspector();
    renderInspector();
    const text = els.inspector.querySelector(`[data-key="new-sticky:${CSS.escape(primary.id)}"]`);
    if (text) { text.scrollIntoView({ block: 'nearest' }); text.focus({ preventScroll: true }); }
  } else startFreeSticky(null);
}

// ======================================================================== shot and scene actions

function addShotToScene(sceneId, index) {
  const entry = state.model.scenes.get(sceneId);
  if (!entry) return;
  commit([{ add_shot: { scene: sceneId, title: '', index: index ?? entry.scene.shots.length } }], {
    what: 'Add shot',
    onDone: (result) => focusNewShot(result),
  });
}
function focusNewShot(result) {
  const shotId = (result.ids || []).find((id) => id.startsWith('shot-') && state.model.shots.has(id));
  if (!shotId) return;
  selectOnly('shot', shotId);
  const title = insp.fields.get(`${shotId}:title`);
  if (title) { title.el.focus({ preventScroll: true }); title.el.select(); }
}

/** + Shot / A: after the selected shot, or at the end of the selected (or last) scene. */
function addShot() {
  if (!state.doc) return;
  const primary = state.primary;
  if (primary?.type === 'shot' && state.model.shots.has(primary.id)) {
    const entry = state.model.shots.get(primary.id);
    return addShotToScene(entry.scene.id, entry.index + 1);
  }
  if (primary?.type === 'scene') return addShotToScene(primary.id, null);
  const last = state.doc.scenes[state.doc.scenes.length - 1];
  if (last) return addShotToScene(last.id, null);
  const sceneId = nextId('scene', []);
  commit([{ add_scene: { id: sceneId, title: '' } }, { add_shot: { scene: sceneId, title: '' } }], { what: 'Add shot', onDone: focusNewShot });
}

/** Shift+A: a new scene after the selected one (or last), title in edit. */
function addScene() {
  if (!state.doc) return;
  let index = state.doc.scenes.length;
  const primary = state.primary;
  const sceneId = primary?.type === 'scene' ? primary.id : primary?.type === 'shot' ? state.model.shots.get(primary.id)?.scene.id : null;
  if (sceneId && state.model.scenes.has(sceneId)) index = state.model.scenes.get(sceneId).index + 1;
  commit([{ add_scene: { title: '', index } }], {
    what: 'Add scene',
    onDone: (result) => {
      const id = (result.ids || []).find((candidate) => state.model.scenes.has(candidate));
      if (!id) return;
      selectOnly('scene', id);
      requestAnimationFrame(() => startRenameScene(id));
    },
  });
}

function removeSelection() {
  const ops = [];
  const names = [];
  for (const id of state.sel.shots) { ops.push({ remove_shot: { shot: id } }); names.push(id); }
  for (const id of state.sel.stickies) { ops.push({ remove_sticky: { sticky: id } }); names.push(id); }
  if (!ops.length && state.sel.scene) { ops.push({ remove_scene: { scene: state.sel.scene } }); names.push(state.sel.scene); }
  if (!ops.length) return;
  const label = `removed ${names.length > 3 ? `${names.length} items` : names.join(', ')}. Cmd+Z to undo`;
  commit(ops, { what: 'Remove', label, onDone: () => clearSelection() });
}

function setStatusFor(ids, status) {
  const ops = ids.filter((id) => state.model.shots.has(id) && shotStatus(state.model.shots.get(id).shot) !== status)
    .map((id) => ({ update_shot: { shot: id, patch: { status } } }));
  if (ops.length) commit(ops, { what: 'Status' });
}

/** Shift+T: clear stored positions so the nodes return to their auto-layout slots. */
function tidySelection() {
  const positions = state.doc.layout.positions;
  const keys = [...[...state.sel.shots].map((id) => `shot:${id}`), ...[...state.sel.stickies].map((id) => `sticky:${id}`)].filter((key) => positions[key]);
  if (!keys.length) { setStatus({ text: state.sel.shots.size || state.sel.stickies.size ? 'Already in auto-layout.' : 'Select the nodes to tidy first.' }); return; }
  optimisticCommit(keys.map((node) => ({ move_node: { node, position: null } })), { what: 'Tidy', label: `tidied ${keys.length} node${keys.length === 1 ? '' : 's'}` });
}

/** Alt+Left/Right: earlier or later by one, crossing into the neighbouring scene at its edge. */
function nudgeOrder(delta) {
  const entry = state.primary?.type === 'shot' && shotEntry(state.primary.id);
  if (!entry || state.sel.shots.size !== 1) return;
  const { scene, index, sceneIndex, shot } = entry;
  const target = index + delta;
  let op;
  if (target >= 0 && target < scene.shots.length) op = { move_shot: { shot: shot.id, index: target } };
  else {
    const neighbour = state.doc.scenes[sceneIndex + delta];
    if (!neighbour) return;
    op = { move_shot_between_scenes: { shot: shot.id, scene: neighbour.id, index: delta < 0 ? neighbour.shots.length : 0 } };
  }
  optimisticCommit([op], { what: 'Reorder' });
}

function moveSelection(direction) {
  const model = state.model;
  if (!model.order.length) return;
  const current = state.primary?.type === 'shot' ? model.shots.get(state.primary.id) : null;
  let next = null;
  if (!current) next = model.order[0];
  else if (direction === 'left' || direction === 'right') {
    const index = model.order.indexOf(current.shot.id) + (direction === 'right' ? 1 : -1);
    next = model.order[clamp(index, 0, model.order.length - 1)];
  } else {
    const step = direction === 'down' ? 1 : -1;
    const from = state.layout.shots.get(current.shot.id);
    for (let sceneIndex = current.sceneIndex + step; sceneIndex >= 0 && sceneIndex < state.doc.scenes.length; sceneIndex += step) {
      const shots = state.doc.scenes[sceneIndex].shots;
      if (!shots.length) continue;
      next = shots.reduce((best, shot) => {
        const p = state.layout.shots.get(shot.id);
        const b = state.layout.shots.get(best.id);
        return Math.abs(p.x - from.x) < Math.abs(b.x - from.x) ? shot : best;
      }).id;
      break;
    }
  }
  if (!next) return;
  selectOnly('shot', next, { focus: true });
  ensureVisible(next);
}
function ensureVisible(shotId) {
  const p = state.layout.shots.get(shotId);
  if (!p) return;
  const rect = els.graph.getBoundingClientRect();
  const z = state.view.z;
  const sx = p.x * z + state.view.x, sy = p.y * z + state.view.y;
  const margin = 40;
  if (sx < margin) state.view.x += margin - sx;
  else if (sx + NODE_W * z > rect.width - margin) state.view.x -= sx + NODE_W * z - (rect.width - margin);
  if (sy < margin) state.view.y += margin - sy;
  else if (sy + NODE_H * z > rect.height - margin) state.view.y -= sy + NODE_H * z - (rect.height - margin);
  applyView();
}

// ======================================================================== toolbar, path picker, menus

function renderToolbar() {
  const doc = state.doc;
  els.projectTitle.textContent = doc ? (doc.title || state.project) : state.workspace ? 'No project' : 'Storyboard';
  document.title = doc ? `${doc.title || state.project} - Storyboard` : 'Storyboard';
  els.spinner.hidden = !state.loading;
  const has = !!doc;
  els.pathButton.hidden = !has || !doc.cuts.length;
  els.addShot.hidden = !has;
  els.addNote.hidden = !has;
  if (!has) return;
  const viewed = state.viewCut && doc.cuts.find((cut) => cut.id === state.viewCut);
  els.pathName.textContent = viewed ? viewed.name : 'Story order';
  els.pathName.style.color = viewed ? 'var(--cut)' : '';
}

let popover = null;
function closePopover() {
  if (!popover) return;
  const { el, scrim, anchor, onClose } = popover;
  popover = null;
  el.remove();
  scrim?.remove();
  anchor?.setAttribute('aria-expanded', 'false');
  onClose?.();
}
function openPopover(el, { x, y, anchor, onClose, center }) {
  closePopover();
  const scrim = h('div', { class: 'scrim' });
  scrim.addEventListener('pointerdown', (event) => { event.preventDefault(); closePopover(); });
  els.popRoot.append(scrim, el);
  el.classList.add('popover');
  if (center) {
    el.style.left = `${Math.max(8, (window.innerWidth - el.offsetWidth) / 2)}px`;
    el.style.top = `${Math.max(48, window.innerHeight * 0.12)}px`;
  } else {
    el.style.left = `${clamp(x, 8, window.innerWidth - el.offsetWidth - 8)}px`;
    el.style.top = `${clamp(y, 8, window.innerHeight - el.offsetHeight - 8)}px`;
  }
  anchor?.setAttribute('aria-expanded', 'true');
  popover = { el, scrim, anchor, onClose };
}

/** items: [{label, key?, run, danger?, on?, status?, sep?, viewing?}] */
function openMenu(items, at, anchor) {
  const menu = h('div', { class: 'menu', role: 'menu' });
  for (const item of items) {
    if (item.sep) { menu.append(h('div', { class: 'sep', role: 'separator' })); continue; }
    const mark = item.status ? h('i', { class: 'mark status', style: { background: `var(--status-${item.status})` } })
      : item.on !== undefined ? h('i', { class: `mark${item.on ? ' on' : ''}` }) : null;
    const button = h('button', { type: 'button', role: 'menuitem', class: `${item.danger ? 'danger' : ''} ${item.viewing ? 'viewing' : ''}`.trim() || null },
      mark, item.label, item.key ? h('span', { class: 'key', text: item.key }) : null);
    button.addEventListener('click', () => { closePopover(); item.run(); });
    menu.append(button);
  }
  menu.addEventListener('keydown', (event) => {
    const buttons = [...menu.querySelectorAll('button')];
    const index = buttons.indexOf(document.activeElement);
    if (event.key === 'ArrowDown') { event.preventDefault(); buttons[(index + 1) % buttons.length]?.focus(); }
    else if (event.key === 'ArrowUp') { event.preventDefault(); buttons[(index - 1 + buttons.length) % buttons.length]?.focus(); }
    else if (event.key === 'Escape') { event.preventDefault(); closePopover(); anchor?.focus(); }
    event.stopPropagation();
  });
  openPopover(menu, { ...at, anchor });
  menu.querySelector('button')?.focus({ preventScroll: true });
}

els.pathButton.addEventListener('click', () => {
  const doc = state.doc;
  if (!doc) return;
  const items = [{ label: 'Story order', on: !doc.active_cut, viewing: !state.viewCut, run: () => viewCut(null) }];
  for (const cut of doc.cuts) items.push({ label: cut.name || cut.id, on: doc.active_cut === cut.id, viewing: state.viewCut === cut.id, run: () => viewCut(cut.id) });
  items.push({ sep: true });
  const viewed = state.viewCut && doc.cuts.find((cut) => cut.id === state.viewCut);
  if (viewed && doc.active_cut !== viewed.id) {
    items.push({ label: `Make "${viewed.name}" the active cut`, run: () => commit([{ set_active_cut: { cut: viewed.id } }], { what: 'Active cut', label: `"${viewed.name}" now plays` }) });
  } else if (!viewed && doc.active_cut) {
    items.push({ label: 'Play story order', run: () => commit([{ set_active_cut: { cut: null } }], { what: 'Active cut', label: 'story order now plays' }) });
  } else {
    items.push({ label: viewed ? `"${viewed.name}" is the active cut` : 'Story order plays', run: () => {} });
  }
  const rect = els.pathButton.getBoundingClientRect();
  openMenu(items, { x: rect.left, y: rect.bottom + 4 }, els.pathButton);
});

/** Viewing a cut is UI state only: it never writes (UX 2.4). */
async function viewCut(cutId) {
  state.viewCut = cutId;
  saveView();
  rebuild();
  try {
    const result = await getProject(state.project, cutId);
    if (state.viewCut !== cutId) return;
    state.sequence = result.sequence;
    if (result.version !== state.version) applyServer(result.document, result.version, { self: false });
    else renderInspector();
  } catch (error) {
    if (error instanceof ApiFailure) showError(error, 'Viewing the cut');
  }
}

// ======================================================================== project switcher

async function refreshWorkspace() {
  try {
    state.workspace = await getWorkspace();
    if (popover?.switcher) popover.switcher.refresh();
    if (!state.project) { renderGraphEmpty(); renderToolbar(); }
    return state.workspace;
  } catch (error) {
    if (error instanceof ApiFailure && error.kind !== 'network') showError(error, 'Reading the workspace');
    return null;
  }
}
const refreshWorkspaceSoon = debounce(refreshWorkspace, 400);

function openSwitcher() {
  if (popover?.switcher) { closePopover(); return; }
  const filter = h('input', { type: 'search', placeholder: 'Filter projects', 'aria-label': 'Filter projects' });
  const cards = h('div', { class: 'cards', role: 'listbox', 'aria-label': 'Projects' });
  const panel = h('div', { class: 'switcher', role: 'dialog', 'aria-label': 'Projects' }, filter, cards);
  let active = 0;
  let list = [];
  const refresh = () => {
    const projects = state.workspace?.projects || [];
    const query = filter.value.trim().toLowerCase();
    list = projects.filter((p) => !query || `${p.title} ${p.project}`.toLowerCase().includes(query));
    active = clamp(active, 0, Math.max(0, list.length - 1));
    cards.replaceChildren();
    if (!projects.length) { cards.append(h('div', { class: 'none', text: `No projects in ${state.workspace?.root || 'this workspace'}. Create one with storyboard new.` })); return; }
    if (!list.length) { cards.append(h('div', { class: 'none', text: 'No project matches.' })); return; }
    list.forEach((p, index) => {
      const last = p.last_author ? (p.last_author === 'human' ? 'you' : p.last_author.replace(/^agent:/, '')) : null;
      const card = h('button', {
        class: `card${index === active ? ' active' : ''}${p.project === state.project ? ' current' : ''}`, type: 'button', role: 'option',
        'aria-selected': String(index === active), 'aria-label': `${p.title || p.project}, ${p.scene_count} scenes, ${p.shot_count} shots`,
      },
      h('div', { class: 'c-thumb' }, p.thumbnail ? h('img', { src: p.thumbnail, alt: '', loading: 'lazy', decoding: 'async' }) : null),
      h('div', { class: 'c-body' },
        h('div', { class: 'c-title', text: p.title || p.project }),
        h('div', { class: 'c-line', text: `${p.scene_count} scene${p.scene_count === 1 ? '' : 's'}, ${p.shot_count} shot${p.shot_count === 1 ? '' : 's'}, ${p.duration} frames` }),
        h('div', { class: 'c-line', text: [p.unresolved_stickies ? `${p.unresolved_stickies} open note${p.unresolved_stickies === 1 ? '' : 's'}` : null, last ? `last edit by ${last}` : null, p.modified ? relTime(p.modified) : null].filter(Boolean).join(', ') }),
        p.problem ? h('div', { class: 'c-line problem', text: p.problem }) : null));
      card.addEventListener('click', () => { closePopover(); openProject(p.project); });
      cards.append(card);
    });
  };
  filter.addEventListener('input', () => { active = 0; refresh(); });
  filter.addEventListener('keydown', (event) => {
    event.stopPropagation();
    const columns = Math.max(1, Math.round(cards.clientWidth / 210));
    if (event.key === 'ArrowRight') { active = Math.min(list.length - 1, active + 1); refresh(); event.preventDefault(); }
    else if (event.key === 'ArrowLeft') { active = Math.max(0, active - 1); refresh(); event.preventDefault(); }
    else if (event.key === 'ArrowDown') { active = Math.min(list.length - 1, active + columns); refresh(); event.preventDefault(); }
    else if (event.key === 'ArrowUp') { active = Math.max(0, active - columns); refresh(); event.preventDefault(); }
    else if (event.key === 'Enter' && list[active]) { event.preventDefault(); closePopover(); openProject(list[active].project); }
    else if (event.key === 'Escape') { event.preventDefault(); closePopover(); els.projectButton.focus(); }
  });
  const current = (state.workspace?.projects || []).findIndex((p) => p.project === state.project);
  active = Math.max(0, current);
  refresh();
  openPopover(panel, { center: true, anchor: els.projectButton });
  popover.switcher = { refresh };
  filter.focus({ preventScroll: true });
  refreshWorkspace();
}
els.projectButton.addEventListener('click', openSwitcher);

/** Opens a project: commits the focused field, drops the old project from the page entirely. */
async function openProject(name) {
  commitFocusedField();
  cancelFreeSticky();
  closeReview();
  const saved = store.get(`view:${name}`);
  state.loading = true;
  renderToolbar();
  let result;
  try {
    result = await getProject(name, saved?.cut || null);
  } catch (error) {
    if (saved?.cut) { try { result = await getProject(name, null); } catch { result = null; } }
    if (!result) {
      state.loading = false;
      renderToolbar();
      if (error instanceof ApiFailure) showError(error, 'Opening the project');
      return;
    }
  }
  // drop everything from the previous project
  for (const map of [nodeEls, frameEls, stickyEls, pillEls]) { for (const rec of map.values()) (rec.el || rec).remove(); map.clear(); }
  for (const wire of storyWires) wire.el.remove();
  storyWires = [];
  state.shotUi.clear();
  state.myCommits = [];
  state.sel = { shots: new Set(), stickies: new Set(), scene: null };
  state.primary = null;
  state.removedBy = null;
  state.lastChange = null;
  state.deferred = null;
  insp.replyDrafts.clear();
  insp.newSticky = { text: '', kind: 'note', pin: 'shot' };
  resetInspector(null);
  state.project = name;
  state.viewCut = result.sequence?.cut || (saved?.cut && result.document.cuts?.some((c) => c.id === saved.cut) ? saved.cut : null);
  state.sequence = result.sequence;
  store.set('last-project', name);
  state.loading = false;
  applyServer(result.document, result.version, { self: true, initial: true });
  if (saved && Number.isFinite(saved.z)) { state.view = { x: saved.x, y: saved.y, z: clamp(saved.z, ZOOM_MIN, ZOOM_MAX) }; applyView(); }
  else {
    const bounds = worldBounds(null);
    if (bounds) frameBox(bounds, 1);
    else { state.view = { x: 40, y: 40, z: 1 }; applyView(); }
  }
  setStatus({ text: `Opened ${result.document.title || name}.` });
}

// ======================================================================== status bar and toasts

function setStatus({ text, who = null, at = null, ids = null, error = false }) {
  const el = els.statusLeft;
  state.lastChange = who ? { who, text, at, ids } : null;
  el.classList.toggle('error', !!error);
  el.classList.toggle('clickable', !!(ids && ids.length));
  el.replaceChildren();
  if (who) {
    el.append(h('span', { class: `who ${who.kind}`, text: who.name }), `: ${text}`, h('span', { class: 'when', text: at ? `, ${relTime(at)}` : '' }));
  } else el.textContent = text;
  el.title = el.textContent;
}
els.statusLeft.addEventListener('click', () => {
  const ids = state.lastChange?.ids?.filter((id) => state.layout?.shots.has(id) || state.layout?.stickies.has(id));
  if (ids?.length) frameBox(worldBounds(ids), 1);
});
function setHint(text) { els.statusHint.textContent = text; }

function toast(build, { kind = '', timeout = 7000 } = {}) {
  const el = h('div', { class: `toast ${kind}`, role: kind === 'conflict' ? 'alert' : 'status' });
  const close = iconButton('Dismiss', ICON_CLOSE, () => el.remove());
  build(el, close);
  els.toasts.append(el);
  while (els.toasts.children.length > 4) els.toasts.firstElementChild.remove();
  if (timeout) setTimeout(() => el.remove(), timeout);
  return el;
}

/** Errors show the server's message, hint and valid values, without blocking anything. */
function showError(error, what) {
  const message = `${what ? `${what}: ` : ''}${error.message}`;
  setStatus({ text: `${message}${error.hint ? `. ${error.hint}` : ''}`, error: true });
  toast((el, close) => {
    el.append(h('div', { class: 't-head' }, h('div', { class: 't-msg', text: message }), close));
    if (error.hint) el.append(h('div', { class: 't-hint', text: error.hint }));
    if (error.valid?.length) el.append(h('div', { class: 't-valid' }, 'Valid: ', error.valid.map((value) => h('code', { text: String(value) }))));
    const issues = (error.issues || []).filter((issue) => issue.field && issue.message && issue.message !== error.message);
    if (issues.length) el.append(h('ul', null, issues.slice(0, 6).map((issue) => h('li', { text: `${issue.field}: ${issue.message}` }))));
  });
}

/** UX 5 conflict bar for non-field writes: who changed it, what landed, re-apply or discard. */
function showConflict(error, others, ops, options) {
  const list = others.length ? others : error.intervening;
  const who = [...new Set(list.map((r) => eventAuthor(r.author).name))].join(', ') || 'Someone';
  setStatus({ text: `${who} changed this first. Showing the current state.`, error: true });
  toast((el, close) => {
    el.append(h('div', { class: 't-head' }, h('div', { class: 't-msg' }, h('strong', { text: who }), ' changed this first. The graph shows the current state.'), close));
    if (list.length) el.append(h('ul', null, list.slice(0, 6).map((r) => h('li', { text: `${eventAuthor(r.author).name}: ${r.summary}` }))));
    else el.append(h('div', { class: 't-hint', text: error.message }));
    if (ops) {
      el.append(h('div', { class: 'row' },
        h('button', { class: 'btn small primary', type: 'button', text: 'Re-apply on the current version', onclick: () => { el.remove(); commit(ops, { ...options, base: null }); } }),
        h('button', { class: 'btn small', type: 'button', text: 'Discard mine', onclick: () => el.remove() })));
    }
  }, { kind: 'conflict', timeout: 0 });
}

// ======================================================================== live updates

/** Replaces the page's copy with a server document and patches every view. */
function applyServer(doc, version, { self = false, meta = null, initial = false } = {}) {
  normalize(doc);
  state.applyEpoch++;
  if (!initial && !self && version === state.version) return;
  if (state.drag) { state.deferred = { doc, version, meta: self ? null : meta }; state.version = version; return; }
  const old = state.confirmed;
  const oldSignatures = state.model?.signatures || null;
  const previous = state.primary;
  state.confirmed = doc;
  state.doc = doc;
  state.version = version;
  state.remoteName = !self && meta ? eventAuthor(meta.author).name : null;
  rebuild();
  if (!initial && old && old.scenes.length === 0 && doc.scenes.length > 0) frameBox(worldBounds(null), 1);
  if (!self && previous?.type === 'shot' && !state.model.shots.has(previous.id)) {
    state.removedBy = state.remoteName || 'someone else';
    renderInspector();
  }
  if (!self && !initial) announceRemote(old, doc, meta, oldSignatures);
  state.remoteName = null;
  if (self && state.viewCut && !initial) refreshSequenceSoon();
}

const refreshSequenceSoon = debounce(async () => {
  if (!state.project || !state.viewCut) return;
  try {
    const result = await getProject(state.project, state.viewCut);
    if (result.version === state.version) { state.sequence = result.sequence; renderInspector(); }
  } catch { /* the next event refreshes it */ }
}, 250);

/** UX 5: ring and author chip on each changed node; status bar names the change; no focus moves. */
function announceRemote(old, doc, meta, oldSignatures) {
  if (!old || !meta) return;
  const who = eventAuthor(meta.author);
  const signatures = oldSignatures || buildModel(old).signatures;
  const changed = [];
  for (const [id, signature] of state.model.signatures) if (signatures.get(id) !== signature) changed.push(id);
  const before = new Map(old.stickies.map((s) => [s.id, JSON.stringify(s)]));
  const changedStickies = [];
  for (const sticky of doc.stickies) {
    if (before.get(sticky.id) === JSON.stringify(sticky)) continue;
    const root = sticky.reply_to ? state.model.stickies.get(sticky.reply_to) || sticky : sticky;
    changedStickies.push(root.id);
    const target = pinTarget(root.pin);
    if (target.shot && !changed.includes(target.shot)) changed.push(target.shot);
  }
  for (const id of changed) flash(nodeEls.get(id)?.el, who);
  for (const id of changedStickies) flash(stickyEls.get(id)?.el, who);
  setStatus({ who, text: meta.summary || 'changed the project', at: nowIso(), ids: [...changed, ...changedStickies] });
}
function flash(el, who) {
  if (!el) return;
  el.classList.remove('remote');
  void el.offsetWidth;
  el.classList.add('remote');
  setTimeout(() => el.classList.remove('remote'), 1200);
  el.querySelector('.author-chip')?.remove();
  const chip = h('span', { class: `author-chip${who.kind === 'human' ? ' human' : ''}`, text: who.name });
  el.append(chip);
  setTimeout(() => chip.remove(), 3000);
}

let events = null;
let offlineTimer = 0;
let lostConnection = false;

function setConn(value) {
  state.conn = value;
  els.conn.dataset.state = value;
  els.conn.textContent = { live: 'Live', reconnecting: 'Reconnecting', offline: 'Offline', connecting: 'Connecting' }[value];
}
function setOffline(offline) {
  state.offline = offline;
  els.banner.hidden = !offline;
  if (offline) setConn('offline');
}

function connectEvents() {
  events?.close();
  events = new EventSource('/api/events');
  events.addEventListener('open', () => {
    clearTimeout(offlineTimer);
    offlineTimer = 0;
    const wasLost = lostConnection;
    lostConnection = false;
    setOffline(false);
    setConn('live');
    if (wasLost) {
      refreshWorkspace();
      refreshProject();
      for (const rec of insp.fields.values()) if (rec.dirty) commitField(rec, document.activeElement === rec.el);
    }
  });
  events.addEventListener('error', () => {
    lostConnection = true;
    if (!state.offline) setConn('reconnecting');
    if (!offlineTimer && !state.offline) offlineTimer = setTimeout(() => { offlineTimer = 0; setOffline(true); }, OFFLINE_AFTER_MS);
    if (events.readyState === EventSource.CLOSED) setTimeout(connectEvents, 2000);
  });
  events.addEventListener('project', (event) => {
    let data;
    try { data = JSON.parse(event.data); } catch { return; }
    refreshWorkspaceSoon();
    if (!state.project || data.project !== state.project || data.version === state.version) return;
    refreshProject(data.author === 'human' ? null : { author: data.author, summary: data.summary });
  });
  events.addEventListener('workspace', async () => {
    const workspace = await refreshWorkspace();
    if (!workspace) return;
    if (state.project && !workspace.projects.some((p) => p.project === state.project)) {
      setStatus({ text: `${state.project} is no longer in the workspace.`, error: true });
      closeProject();
    }
    if (!state.project && workspace.projects.length) openProject(workspace.projects[0].project);
  });
  events.addEventListener('source', (event) => {
    let data;
    try { data = JSON.parse(event.data); } catch { return; }
    if (data.project === state.project) sourcesChanged();
  });
}
const sourcesChanged = debounce(() => { state.sourceEpoch++; insp.previewUrl = ''; insp.sigs.strip = ''; rebuild(); }, 300);

function closeProject() {
  for (const map of [nodeEls, frameEls, stickyEls, pillEls]) { for (const rec of map.values()) (rec.el || rec).remove(); map.clear(); }
  for (const wire of storyWires) wire.el.remove();
  storyWires = [];
  els.cutWires.replaceChildren();
  state.project = null; state.doc = null; state.confirmed = null; state.version = null; state.model = null; state.layout = null;
  state.primary = null; state.sel = { shots: new Set(), stickies: new Set(), scene: null };
  resetInspector(null);
  renderGraphEmpty();
  renderToolbar();
}

// ======================================================================== keyboard

const KEYMAP = [
  ['Space+drag, middle-drag', 'Pan'],
  ['Wheel, pinch, Cmd/Ctrl+wheel', 'Zoom at the pointer'],
  ['F', 'Frame the selection, or everything'],
  ['0', 'Zoom to 100%'],
  ['Left / Right', 'Previous or next shot in story order'],
  ['Up / Down', 'Nearest shot in the scene above or below'],
  ['Alt+Left / Alt+Right', 'Move the selected shot earlier or later'],
  ['Shift+click, Cmd/Ctrl+A', 'Add to the selection, select all'],
  ['A / Shift+A', 'Add shot, add scene'],
  ['N', 'New sticky (pinned to the selected shot)'],
  ['1 2 3 4', 'Status: draft, review, approved, changes'],
  ['[ ]', 'Previous or next panel'],
  ['Enter', 'Edit the title of the selected shot'],
  ['Delete, Backspace', 'Remove the selection'],
  ['Shift+T', 'Tidy back to auto-layout'],
  ['Alt while dragging', 'Only move, never reorder'],
  ['Cmd/Ctrl+Z', 'Undo my last change'],
  ['Cmd/Ctrl+O', 'Switch project'],
  ['Cmd/Ctrl+\\', 'Show or hide the inspector'],
  ['Esc', 'Cancel a drag or edit, close, then clear the selection'],
  ['?', 'This list'],
];
function openKeymap() {
  if (popover?.keymap) { closePopover(); return; }
  const panel = h('div', { class: 'keymap', role: 'dialog', 'aria-label': 'Keyboard shortcuts', tabindex: '-1' },
    h('h2', { text: 'Keys' }),
    h('table', null, h('tbody', null, KEYMAP.map(([keys, action]) => h('tr', null, h('td', { text: keys }), h('td', { text: action }))))));
  panel.addEventListener('keydown', (event) => { if (event.key === 'Escape' || event.key === '?') { event.preventDefault(); event.stopPropagation(); closePopover(); } });
  openPopover(panel, { center: true, anchor: els.keysButton, onClose: () => els.graph.focus({ preventScroll: true }) });
  popover.keymap = true;
  panel.focus({ preventScroll: true });
}
els.keysButton.addEventListener('click', openKeymap);

function toggleInspector() {
  const collapsed = els.app.classList.toggle('inspector-collapsed');
  store.set('inspector-collapsed', collapsed);
  if (!collapsed) { insp.previewUrl = ''; renderInspector(); }
}

document.addEventListener('keydown', (event) => {
  const mod = event.metaKey || event.ctrlKey;
  const key = event.key;
  if (mod && key.toLowerCase() === 'o') { event.preventDefault(); openSwitcher(); return; }
  if (mod && key === '\\') { event.preventDefault(); toggleInspector(); return; }
  if (state.drag) {
    if (key === 'Escape') { event.preventDefault(); gesture = null; cancelDrag(); }
    else if (key === 'Alt' && state.pointer) { state.pointer.alt = true; scheduleFrame(); }
    return;
  }
  if (isTextTarget(event.target)) return;
  if (popover) { if (key === 'Escape') { event.preventDefault(); closePopover(); } return; }
  if (!els.review.hidden) {
    if (key === 'Escape') { event.preventDefault(); closeReview(); }
    else if (key === 'ArrowLeft' || key === 'ArrowRight') { event.preventDefault(); stepPanel(key === 'ArrowLeft' ? -1 : 1); openReview(); }
    return;
  }
  if (key === '?') { event.preventDefault(); openKeymap(); return; }
  if (!state.doc) return;
  if (mod && key.toLowerCase() === 'z' && !event.shiftKey) { event.preventDefault(); undo(); return; }
  if (mod && key.toLowerCase() === 'a') {
    event.preventDefault();
    state.sel.shots = new Set(state.model.order);
    state.sel.stickies.clear();
    if (!state.primary && state.model.order.length) state.primary = { type: 'shot', id: state.model.order[0] };
    updateSelectionClasses();
    renderInspector();
    return;
  }
  if (mod) return;
  if (key === ' ') {
    event.preventDefault();
    if (!event.repeat) { state.space = true; els.graph.classList.add('space'); }
    return;
  }
  const shotSelected = state.primary?.type === 'shot' && state.model.shots.has(state.primary.id);
  switch (key) {
    case 'f': case 'F': frameSelectionOrAll(); break;
    case '0': {
      const rect = els.graph.getBoundingClientRect();
      zoomAt(rect.left + rect.width / 2, rect.top + rect.height / 2, 1 / state.view.z);
      break;
    }
    case 'ArrowLeft': case 'ArrowRight':
      if (event.altKey) nudgeOrder(key === 'ArrowLeft' ? -1 : 1); else moveSelection(key === 'ArrowLeft' ? 'left' : 'right');
      break;
    case 'ArrowUp': case 'ArrowDown': moveSelection(key === 'ArrowUp' ? 'up' : 'down'); break;
    case 'a': addShot(); break;
    case 'A': addScene(); break;
    case 'n': case 'N': newSticky(); break;
    case '1': case '2': case '3': case '4':
      if (state.sel.shots.size) setStatusFor([...state.sel.shots], STATUSES[Number(key) - 1]);
      break;
    case '[': stepPanel(-1); break;
    case ']': stepPanel(1); break;
    case 'Enter':
      if (shotSelected) {
        const title = insp.fields.get(`${state.primary.id}:title`);
        if (title) { title.el.focus({ preventScroll: true }); title.el.select(); }
      } else if (event.target.closest?.('.sticky-card')) selectOnly('sticky', event.target.closest('.sticky-card').dataset.sticky);
      break;
    case 'Delete': case 'Backspace': removeSelection(); break;
    case 'T': if (event.shiftKey) tidySelection(); break;
    case 'Escape':
      if (draftSticky) cancelFreeSticky();
      else clearSelection();
      break;
    default: return;
  }
  event.preventDefault();
});
document.addEventListener('keyup', (event) => {
  if (event.key === ' ') { state.space = false; els.graph.classList.remove('space'); }
  if (event.key === 'Alt' && state.drag && state.pointer) { state.pointer.alt = false; scheduleFrame(); }
});
window.addEventListener('blur', () => { state.space = false; els.graph.classList.remove('space'); });

// keyboard focus on a node selects it (Tab through the graph)
els.nodesLayer.addEventListener('focusin', (event) => {
  const node = event.target.closest?.('.node');
  if (node && !state.sel.shots.has(node.dataset.shot) && !gesture) selectOnly('shot', node.dataset.shot);
});

// ======================================================================== inspector resize and boot

els.resizer.addEventListener('pointerdown', (event) => {
  event.preventDefault();
  els.resizer.setPointerCapture(event.pointerId);
  els.resizer.classList.add('active');
  const move = (e) => {
    const width = clamp(window.innerWidth - e.clientX, 360, window.innerWidth * 0.5);
    els.inspector.style.width = `${Math.round(width)}px`;
  };
  const up = () => {
    els.resizer.classList.remove('active');
    els.resizer.removeEventListener('pointermove', move);
    els.resizer.removeEventListener('pointerup', up);
    store.set('inspector-width', els.inspector.offsetWidth);
    renderInspector();
  };
  els.resizer.addEventListener('pointermove', move);
  els.resizer.addEventListener('pointerup', up);
});
els.resizer.addEventListener('keydown', (event) => {
  if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
  event.preventDefault();
  event.stopPropagation();
  const width = clamp(els.inspector.offsetWidth + (event.key === 'ArrowLeft' ? 24 : -24), 360, window.innerWidth * 0.5);
  els.inspector.style.width = `${width}px`;
  store.set('inspector-width', width);
  renderInspector();
});
window.addEventListener('resize', debounce(() => { if (state.doc) renderInspector(); }, 200));

els.addShot.addEventListener('click', () => addShot());
els.addNote.addEventListener('click', () => newSticky());

setInterval(() => {
  const change = state.lastChange;
  if (change?.at) { const when = els.statusLeft.querySelector('.when'); if (when) when.textContent = `, ${relTime(change.at)}`; }
  for (const el of els.inspector.querySelectorAll('[data-time]')) el.textContent = relTime(el.dataset.time);
}, 5000);

async function boot() {
  const width = store.get('inspector-width');
  if (Number.isFinite(width)) els.inspector.style.width = `${width}px`;
  if (store.get('inspector-collapsed')) els.app.classList.add('inspector-collapsed');
  setConn('connecting');
  connectEvents();
  const workspace = await refreshWorkspace();
  if (!workspace) {
    setStatus({ text: 'Could not read the workspace. Retrying.', error: true });
    setTimeout(boot, 3000);
    return;
  }
  const last = store.get('last-project');
  const pick = workspace.projects.find((p) => p.project === last) || workspace.projects[0];
  if (pick) await openProject(pick.project);
  else { renderGraphEmpty(); renderToolbar(); setStatus({ text: 'No projects yet.' }); }
}
boot();
