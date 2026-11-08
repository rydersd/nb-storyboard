# Law mutation evidence

Task 8-fix1 ran each mutation locally against the named law test, recorded the
failure, and then restored the production code. Property seeds are included
where proptest supplied one; deterministic cases have no seed.

| Law | Test | Mutation | Failing case | Result |
| --- | --- | --- | --- | --- |
| Inverse | `law_inverse` | The inverse of scene insertion restores the scene but drops its shots. | Seed `6ec7a38bfebe5b339e63e609d9f5d7cf328c9a63d6c86d13e3e8c4116175d5e9`; shrunk to `salt = "a"`, human author, normal order, selector `[0]`, batch depth 1. The restored removable scene had no shots. | killed |
| Validity | `law_validity_commit_rejects_invalid_result` | Remove validation from `apply`. | Deterministic commit of `AddScene { id: "bad/id" }` landed instead of being rejected. | killed |
| Drawable | `law_drawable` | Panic when an image source is missing; separately reject every panel except the first. | Missing-image seed `ccdc6fccebcef0db2ab65f0b5d66b1841e7675f0aaab61b294a44c3c08862135` shrank to title `"a"`, color `#000000`, normal order. The multi-panel mutation seed `99f6146a23b51d73e463de2400a618822f173ff32824abd0437a950376e94e5f` shrank to title `"0"`, color `#000000`, normal order and failed on `panel-2`. | killed |
| No lost work | `law_no_lost_work_external_edit_has_real_footprints`, `law_no_lost_work`, `law_store_sequences_commit_undo_and_concurrent` | Give hand edits an empty footprint; separately make `disjoint` always true. | The deterministic stale same-scene commit overwrote a hand edit. The disjoint mutation seed `925fd8ab3e35646c84ac66d7015f2597f8715bbbdbc14bda15d5a03d5a9593ee` shrank to first `"A"`, second `"A"`, overlap true. Generated undo then exposed a repeated-version history lookup that falsely conflicted and was repaired to use the latest matching version. | killed |
| Order independence | `law_order_independence` | Make `disjoint` always true. | Seed `b80abe836906f2fa090faf7b90ba5cd9e85fc7a1085c5ad1ed0a125452725d09`; shrunk to left `" "`, right `"0"`. Two writes to `scene-1/title` were incorrectly classified as disjoint. | killed |
| Unbroken history | `law_unbroken_history_recovers_each_crash_point` | Make `recover_pending_commit` a no-op. | Deterministic `after_rename` crash reopened the landed bytes as an external edit and lost the crash worker's stored author; the same test covers every crash hook. | killed |
| Honest authorship | `law_honest_authorship` | Omit `ReplySticky` from `sticky_authors`. | Shrunk to `other_agent = false`; an agent reply landed under the human author. | killed |
| Containment | `law_containment`, `law_containment_cache_put_creates_missing_cache` | Let `ensure_destination_parent` follow symlinks; separately require `.cache` to exist before `cache_put`. | Symlink seed shrank to segment `"0"`, empty payload and wrote outside `sources/`. A deterministic fresh project failed `cache_put` with `No such file or directory`; a `.cache` symlink remains rejected. | killed |
| Determinism | `law_determinism`, `law_determinism_cyclic_compile_terminates` | Spin forever when cut traversal encounters an active cut. | The deterministic cyclic-cut worker exceeded the two-second bound and was killed by the parent test. Repeated compile and render output are also compared byte-for-byte. | killed |
| Format round trip | `law_round_trip`, `law_round_trip_keeps_sticky_unknown_fields` | Mark `Sticky.extra` with `serde(skip)`. | Deterministic typed sticky extra `future_direct_sticky = {"nested":[1,2,3]}` serialized as null/missing instead of round-tripping. | killed |
