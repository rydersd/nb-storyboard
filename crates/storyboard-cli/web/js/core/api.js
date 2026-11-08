// HTTP: fetch wrappers and the error shape, ordered writes (commit, undo), project loading.
// Contract: wiki/product-spec/plans/workbench-api.md.

import { applyLocal } from './model.js';
import { applyServer, beginProject, emit, endProject, notify, popMyCommit, pushMyCommit, revertDraft, setDraft, setLoading, setSequence, setViewCut, setWorkspace, state } from './store.js';
import { debounce, enc, eventAuthor, fnv, nowIso, prefs } from './util.js';

export class ApiFailure extends Error {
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

export async function api(path, options) {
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
export const getWorkspace = () => api('/api/workspace');
export const getProject = (project, cut) => api(`/api/project?project=${enc(project)}${cut ? `&cut=${enc(cut)}` : ''}`);
export const postJson = (path, body) => api(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });

let writeChain = Promise.resolve();

/**
 * Commits ops through the server, one at a time and in order. `base` is the version the person's
 * edit started from (focus or drag start); a 409 caused only by my own earlier commits re-applies
 * silently, any other 409 goes to `onConflict` or the conflict bar.
 */
export function commit(ops, options = {}) {
  if (!ops.length) return Promise.resolve(null);
  if (state.offline) {
    notify.status({ text: 'Offline: edits are paused until storyboard is back.', error: true });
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
        pushMyCommit(result.summary);
        if (applyServer(result.document, result.version, { self: true }) && state.viewCut) refreshSequenceSoon();
        if (!options.quiet) notify.status({ who: eventAuthor('human'), text: options.label || result.summary, at: nowIso(), ids: result.ids });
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
          else notify.conflict(error, fromOthers, ops, options);
        } else {
          if (options.onError) options.onError(error);
          notify.error(error, options.what);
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
export function optimisticCommit(ops, options = {}) {
  const draft = structuredClone(state.doc);
  let applied = true;
  for (const op of ops) applied = applyLocal(draft, op) && applied;
  if (applied) setDraft(draft);
  return commit(ops, {
    ...options,
    onFail: (error) => {
      revertDraft();
      options.onFail?.(error);
    },
  });
}

export async function undo() {
  if (!state.project) return;
  if (state.offline) { notify.status({ text: 'Offline: undo is paused.', error: true }); return; }
  const project = state.project;
  const run = async () => {
    try {
      const result = await postJson('/api/undo', { project, base_version: state.version });
      if (state.project !== project) return;
      const named = popMyCommit();
      if (applyServer(result.document, result.version, { self: true }) && state.viewCut) refreshSequenceSoon();
      notify.status({ who: eventAuthor('human'), text: named ? `undid ${named}` : result.summary, at: nowIso() });
    } catch (error) {
      if (!(error instanceof ApiFailure)) throw error;
      if (error.kind === 'not_found') notify.status({ text: 'Nothing of yours to undo.' });
      else if (error.kind === 'conflict') {
        await refreshProject();
        notify.conflict(error, error.intervening.filter((r) => eventAuthor(r.author).kind !== 'human'), null, {});
      } else notify.error(error, 'Undo');
    }
  };
  const promise = writeChain.then(run, run);
  writeChain = promise.catch(() => null);
}

let refreshInFlight = null;
let refreshAgain = false;
let pendingMeta = null;
/** Refetches the open project (and the viewed cut's sequence). Stale answers are dropped. */
export async function refreshProject(meta = null) {
  if (!state.project) return;
  if (meta) pendingMeta = meta;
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
      setSequence(result.sequence);
      const pending = pendingMeta;
      pendingMeta = null;
      applyServer(result.document, result.version, { self: false, meta: pending });
    } catch (error) {
      if (error instanceof ApiFailure && error.kind !== 'network') {
        if (state.viewCut && /cut/i.test(error.message)) { setViewCut(null); refreshAgain = true; }
        else notify.error(error, 'Loading the project');
      }
    } finally {
      refreshInFlight = null;
      if (refreshAgain) { refreshAgain = false; refreshProject(); }
    }
  })();
  return refreshInFlight;
}

export const refreshSequenceSoon = debounce(async () => {
  if (!state.project || !state.viewCut) return;
  try {
    const result = await getProject(state.project, state.viewCut);
    if (result.version === state.version) { setSequence(result.sequence); emit('inspector'); }
  } catch { /* the next event refreshes it */ }
}, 250);

export function panelUrl(shotId, takeId, panel, width, mode = 'stage') {
  const doc = state.doc;
  const key = fnv(JSON.stringify(panel) + JSON.stringify(doc.format) + state.sourceEpoch);
  return `/api/panel.png?project=${enc(state.project)}&shot=${enc(shotId)}&take=${enc(takeId)}&panel=${enc(panel.id)}&width=${Math.round(width)}&mode=${mode}&k=${key}`;
}

export async function refreshWorkspace() {
  try {
    setWorkspace(await getWorkspace());
    return state.workspace;
  } catch (error) {
    if (error instanceof ApiFailure && error.kind !== 'network') notify.error(error, 'Reading the workspace');
    return null;
  }
}
export const refreshWorkspaceSoon = debounce(refreshWorkspace, 400);

/**
 * Opens a project. 'beforeProjectChange' lets views finish edits; 'projectDrop' drops the old
 * project from the page entirely; 'projectOpened' restores its view.
 */
export async function openProject(name) {
  emit('beforeProjectChange');
  const saved = prefs.get(`view:${name}`);
  setLoading(true);
  let result;
  try {
    result = await getProject(name, saved?.cut || null);
  } catch (error) {
    if (saved?.cut) { try { result = await getProject(name, null); } catch { result = null; } }
    if (!result) {
      setLoading(false);
      if (error instanceof ApiFailure) notify.error(error, 'Opening the project');
      return;
    }
  }
  emit('projectDrop');
  beginProject(name, result, saved);
  prefs.set('last-project', name);
  applyServer(result.document, result.version, { self: true, initial: true });
  emit('projectOpened', { saved });
  notify.status({ text: `Opened ${result.document.title || name}.` });
}

export function closeProject() {
  emit('projectDrop');
  endProject();
  emit('projectClosed');
}
