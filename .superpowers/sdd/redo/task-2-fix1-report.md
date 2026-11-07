# Task 2-fix1 report

## Built

- Memoised raw cut expansions and identically transformed nested cut clips. Compilation now has a `100000`-unit work budget independent of emitted item count.
- Detects reachable cut cycles before enforcing nesting depth; validation reports `Cycle` errors.
- Keeps warnings in one compilation-wide collector, deduped by clip field/message, capped at 256 retained warnings plus one suppression summary.
- Preserves independent compile limits in validation after an earlier invalid clip reference by compiling a reference-safe projection.
- Added `CompiledItem.clip` (`None` in story order) and `Sample.panel`; panel sampling selects the last panel whose seconds timestamp is at or before the item's frame offset.
- Replaced the formatter sentinel with a structural JSON writer, so an unknown field named `__nb_storyboard_compact_stroke_points__` survives unchanged while real stroke points remain compact.

## RED evidence

- `cargo test -p storyboard-core --test model_validate model_keeps_unknown_compaction_marker_key -- --exact`: failed before implementation because the unknown marker key was rewritten as `points`.
- `cargo test -p storyboard-core --test compile compile_sample_reports_non_zero_offset_panel_and_clip -- --exact`: failed to compile before implementation because `CompiledItem.clip` and `Sample.panel` did not exist.
- RED-only commit: `ddc5d94 test(storyboard-core): RED for task 2 fix`.

## GREEN evidence

- Focused `cargo test -p storyboard-core --test compile`: 19 passed.
- Focused `cargo test -p storyboard-core --test model_validate`: 38 passed without all features.
- `cargo test --workspace --all-features`: 19 compile integration tests + 39 model/validation integration tests passed; 0 unit/doc-test failures.
- `cargo clippy --workspace --all-features --all-targets -- -D warnings`: passed.
- `cargo fmt --check`: passed.

## Mutation evidence (scratch copies under ignored `target/mutation-scratch`)

| Mutation | Focused test | Result |
| --- | --- | --- |
| Removed both cycle checks | `compile_cycle_is_error` | Failed: got nesting-depth `Limit`, expected exact `Cycle`. |
| Ignored clip `take` | `compile_clip_take_overrides_the_selected_take` | Failed: got `take-2`, expected explicit `take-1`. |
| Dropped item sample offset | `compile_sample_reports_non_zero_offset_panel_and_clip` | Failed: got offset `7`, expected `12`. |
| Rejected `>= 10h` | `compile_duration_limit_accepts_ten_hours_and_rejects_ten_hours_plus_one_second` | Failed: 10 hours returned a duration `Limit`. |
| Removed `compile_story` from validation | `validate_reports_story_duration_limit` | Failed: no `story.compile` 10-hour issue. |
| Changed frame conversion to `floor` | `compile_rounds_shot_duration_to_nearest_frame` | Failed: got 1 frame, expected 2. |

## Files changed

- `crates/storyboard-core/src/compile.rs`
- `crates/storyboard-core/src/validate.rs`
- `crates/storyboard-core/src/model.rs`
- `crates/storyboard-core/tests/compile.rs`
- `crates/storyboard-core/tests/model_validate.rs` (RED commit)

## Spec-gap rulings

- The specification sets the functional limits but not numeric caps for compiler work or warnings. This implementation uses 100000 work units and 256 retained warnings; either terminates before unbounded resource use.
- For an item produced through nested clips, `CompiledItem.clip` is the outer clip that placed that item in its containing compiled cut. Story-order items carry `None`.
- No spec text defines a sentinel-safe formatting mechanism. Structural field-path formatting was selected so unknown keys cannot collide with an internal marker.
