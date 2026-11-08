// Entry point. Loads every built-in panel, command, badge and section (each registers itself), mounts
// the registered panels into the page's fixed regions, then connects and opens the last project.
// Interaction design: wiki/product-spec/plans/workbench-ux.md. HTTP contract: workbench-api.md.

import { commit, openProject, optimisticCommit, refreshWorkspace, undo } from './core/api.js';
import { installKeyboard, runCommand } from './core/commands.js';
import { $, els, h } from './core/dom.js';
import { connectEvents, startLive } from './core/live.js';
import { getPanels, guard, setContext } from './core/registry.js';
import { clearSelection, emit, notify, on, selectOnly, setConn, state, toggleSelect } from './core/store.js';
import { prefs } from './core/util.js';

import './panels/graph/render.js';
import './panels/review.js';
import './panels/stickies.js';
import './panels/inspector/index.js';
import './panels/inspector/sections.js';
import './panels/switcher.js';
import './panels/paths.js';
import './panels/toolbar.js';
import './panels/connection.js';
import './panels/status.js';
import './panels/conflict.js';
import './panels/keymap.js';
import './core/actions.js';

/** What every panel, command and section gets: read the store, change it only through these. */
const baseContext = {
  store: { state, on },
  selection: {
    get: () => state.sel,
    primary: () => state.primary,
    selectOnly, toggleSelect, clearSelection,
  },
  commit, undo, optimisticCommit,
  commands: { run: runCommand },
  emit,
};

/** Mounts each registered panel, in order, into its region. A failing panel shows its error in place. */
function mountPanels() {
  const panels = getPanels();
  for (const region of document.querySelectorAll('[data-region]')) {
    for (const panel of panels.filter((candidate) => candidate.region === region.dataset.region)) {
      const slot = h('div', { class: 'slot', dataset: { panel: panel.id } });
      region.append(slot);
      const owner = `Panel "${panel.title}"`;
      const guarded = (fn) => (payload) => guard(owner, slot, () => fn(payload));
      const ctx = { ...baseContext, store: { state, on: (event, fn) => on(event, guarded(fn)) } };
      const handle = guard(owner, slot, () => panel.mount(slot, ctx));
      if (handle?.update) on('doc', guarded(handle.update));
    }
  }
}

async function boot() {
  setConn('connecting');
  connectEvents();
  const workspace = await refreshWorkspace();
  if (!workspace) {
    notify.status({ text: 'Could not read the workspace. Retrying.', error: true });
    setTimeout(boot, 3000);
    return;
  }
  const last = prefs.get('last-project');
  const pick = workspace.projects.find((p) => p.project === last) || workspace.projects[0];
  if (pick) await openProject(pick.project);
  else notify.status({ text: 'No projects yet.' });
}

els.app = $('#app');
setContext(baseContext);
mountPanels();
installKeyboard();
startLive();
boot();
