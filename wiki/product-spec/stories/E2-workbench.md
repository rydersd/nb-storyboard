# E2: The workbench

Status: S9 specced (owner approved 2026-11-07); S10 to S20 proposed (awaiting owner approval)

The browser interface where a person art-directs and resequences a project while an agent edits the same project from its own terminal. See [the specification](../spec.md), section "Deferred to the UI plan", the [UX plan](../plans/workbench-ux.md) and the [HTTP API](../plans/workbench-api.md).

## Stories

| Story | What | Status |
|---|---|---|
| [S9](S9-workbench.md) | The workbench: graph, inspector, stickies, live updates, conflicts | specced |
| [S10](S10-cut-editing.md) | Edit cuts and clips in the graph | proposed |
| [S11](S11-layer-editing.md) | Edit layers on the panel preview | proposed |
| [S12](S12-source-browser.md) | Browse sources and place images | proposed |
| [S13](S13-reorder-panels-takes-scenes.md) | Reorder panels, takes and scenes by drag | proposed |
| [S14](S14-history-view.md) | See the change history | proposed |
| [S15](S15-new-project.md) | Create a project from the workbench | proposed |
| [S16](S16-search-filter.md) | Search and filter shots | proposed |
| [S17](S17-redo.md) | Redo (needs a spec amendment first) | proposed |
| [S18](S18-stills-flipthrough.md) | Flip through the sequence as stills (needs a ruling against S9's non-goal) | proposed |
| [S19](S19-panel-layout.md) | Arrange the workbench in panels | proposed |
| [S20](S20-extension-points.md) | Extension points (needs a ruling on where extensions load from) | proposed |

## Not yet stories

Small items from the UX plan, to fold into a story when one touches them: per-agent colours when several agents write at once; screen-reader access to the graph beyond the keyboard map; browser fallback fonts.

## Non-goals

A chat box, drawing or painting tools, video playback, Windows packaging (S7 phase 2).
