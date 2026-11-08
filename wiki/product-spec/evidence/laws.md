# Law mutation evidence

Task 8-fix2 re-ran every mutation from `rev-8b-result.md` against the recursive
project generator. Each mutation was applied locally, killed by the named law,
and reverted before the next row. `PROPTEST_RNG_SEED` values identify the
reproduction run; deterministic cases do not need a seed.

The shared generator produces 1–5 scenes, 1–4 shots per scene, 1–3 takes per
shot, 1–3 panels per take, and 0–4 layers selected from image, text, solid, and
box kinds. It adds stickies pinned at every supported level plus replies, 0–3
acyclic cuts whose clips use shot and earlier-cut sources, unknown fields, and
random ids. Operations select generated ids, with a 1-in-17 missing-id case.
Core and store property laws consume this same generator. Four cases per
property keep the debug law binaries bounded; the focused clean run executed
core in 4.98 s and store in 4.92 s (9.90 s test time total, below two minutes).

| # | Law / test | Mutation | Failing case | Result |
| --- | --- | --- | --- | --- |
| 1 | Inverse — `law_inverse` | Restoring a removed scene drops its nested shots. | Seed `801`; digest `5f75c8c5bb82b3d56a8d1f6b451de8aad9da360be1a882bd2d25abeaeaf54d55`. The generated `remove_scene` case contained a nested shot, which disappeared after inverse application. | killed |
| 2 | Validity — `law_validity_commit_rejects_invalid_result` | Remove result validation from `apply`. | Deterministic invalid `AddScene { id: "bad/id" }` landed. | killed |
| 3 | Drawable — `law_drawable` | Panic when an image source is missing. | Seed `803`; digest `dc9618c71b063843628f4d299b143add38f19df953881636f8644200b74879b2`. A generated missing image source panicked instead of producing a warning. | killed |
| 4 | Drawable — `law_drawable` | Only find the first panel of each take. | Seed `804`; digest `3235ac9cc6ed918353ba647b66bd554da12d18f0dbe151df01b7e333d92f9d01`. A generated second panel was rejected as unknown. | killed |
| 5 | No lost work — `law_no_lost_work_external_edit_has_real_footprints` | Give external edits an empty footprint. | Deterministic overlapping stale scene edit landed instead of conflicting. | killed |
| 6 | Order independence — `law_order_independence` | Make `disjoint` always return true. | Seed `806`; digest `4a7a346d40aa6b30eb0afb8d1722aac30905fae9cdef0ee3d1f4e6c2ed20a148`. Two writes to the generated scene title were classified as disjoint. | killed |
| 7 | Unbroken history — `law_unbroken_history_recovers_each_crash_point` | Make pending-commit recovery a no-op. | Deterministic `after_rename` crash lost the landed commit's original author. | killed |
| 8 | Honest authorship — `law_honest_authorship` | Omit `ReplySticky` from `sticky_authors`. | Seed `808`, `other_agent = true`; an agent reply landed under another author. | killed |
| 9 | Containment — `law_containment` | Let destination creation follow symlinks. | Seed `809`, segment `pD8iTlQ`; import wrote through a generated `sources/` symlink. | killed |
| 10 | Determinism — `law_determinism` | Collect story shots in a `HashSet` before compilation. | Seed `810`; digest `86a5e9cf87804c3750b845b5a79151429f1c9efecb52cb896952f0458599d248`. Repeated compilation returned different item orders. | killed |
| 11 | Format round trip — `law_round_trip_keeps_sticky_unknown_fields` | Mark `Sticky.extra` with `serde(skip)`. | Deterministic `future_direct_sticky = {"nested":[1,2,3]}` became null/missing. | killed |
| 12 | Determinism — `law_determinism_cyclic_compile_terminates` | Spin while compiling an active cyclic cut. | Deterministic worker exceeded the two-second deadline and was killed by the parent. | killed |
| 13 | Containment — `law_containment_cache_put_creates_missing_cache` | Require `.cache` to exist before `cache_put`. | Deterministic fresh directory failed with `No such file or directory`. | killed |
| 14 | No lost work — `law_store_sequences_commit_undo_and_concurrent` | Find the first matching history version instead of the newest. | Seed `814`; generated commit/undo history falsely conflicted on a disjoint concurrent commit. | killed |
| 15 | No lost work — single- and multi-step undo overlap laws | Remove the undo overlap guard. | Seed `815`; `alice_title = "pD8iTlQ"`, `bob_title = "7vaJ8"`; both one-step and two-step undo overwrote Bob's later overlapping value. | killed |
| 16 | No lost work — `law_no_lost_work_checks_every_intervening_commit` | Check only the newest intervening commit during stale rebase. | Seed `816`; four intervening commits, overlap selector `8535313051937429936`. An earlier overlap was missed and the stale write landed. | killed |

The two former survivors are now direct law failures: undo is checked in both
single- and multi-step histories, and stale rebases place the overlap at every
position across two to four intervening commits. The mutation run left no
production changes behind.
