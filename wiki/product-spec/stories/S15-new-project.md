# S15: Create a project from the workbench

Status: proposed (awaiting owner approval)

Epic: [E2 the workbench](E2-workbench.md). Source: [workbench UX plan](../plans/workbench-ux.md), section 10, 2026-11-07.

## Story

A person creates a new project from the project switcher without the CLI.

## Acceptance

1. The switcher offers New project: title, fps and format, with the same defaults and validation as `storyboard new`.
2. The project is created inside the served workspace only; names that collide are refused with a hint.
3. It opens on creation and appears in the index.
