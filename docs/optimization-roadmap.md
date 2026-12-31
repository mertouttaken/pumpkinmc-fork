# Pumpkin 1.21.4 optimization handoff

**Gemini, start at phase 4 on master.** This plan is independent of the missing-vanilla feature phases. Phases 4–10 are investigation targets, not confirmed bottlenecks. Read memory.md and any current repository instructions first. Use Graphify to locate callers, then verify them against HEAD. Keep the owner's updates in Turkish and Git messages in English.

## Operating rules

- Preserve Java 1.21.4 protocol 769, plugin events, gameplay, config defaults and world compatibility. Keep tick rates, RNG calls and order, simulation distances, entity counts and packet contents intact. Never fake TPS or reduce workload by disabling mechanics.
- Owner requested code review and compilation only. No tests, benchmarks, game or server launches, deployment or restart without a new request. Leave server files and saves alone. No measured speedup yet. The 100x aspiration is not a verified result.
- Work one phase at a time. Check existing optimizations before editing. Document the old cost, proposed change, invalidation conditions and edge cases. If no safe improvement is found, record the reason and move on. Avoid speculative rewrites.
- Use the existing Windows GNU build environment under D:/pumpkinmc-fork/build. From D:/pumpkinmc-fork/source run rustfmt on changed Rust files only (edition 2024, skip_children=true), git diff --check and cargo +stable-x86_64-pc-windows-gnu check --locked --offline --package pumpkin. Keep the lockfile and existing toolchain settings. The previous check had an unused tauri-winres warning.
- Record files, checks, remaining risks and commit in this document. Stage only your work. Commit and push to origin/master in English per owner workflow. Never force push. Report runtime validation as pending.

## Completed in source

- [x] **1 — Registry and entity queries** (166afb901). Shared state tables and support masks, species and item ID indexes, cheaper proximity queries. Keep indexes consistent on replacement and removal. Item component and stack checks remain mandatory.
- [x] **2 — Chunk encoding, light queries and random ticks** (55cff4e20). Validated thread-local palette hints, diamond-shaped light search and registry-specific random tick lookup. Preserve the 256/257 palette transition, first-seen order and handler registration invalidation. Both phases passed cargo check. No gameplay or performance runs.
- [x] **3 — Entity tracking and viewer updates** (df3717f06). Files: `pumpkin/src/entity/tracker.rs`, `pumpkin/src/world/mod.rs`, `pumpkin/src/entity/player.rs`, `pumpkin/src/entity/mod.rs`. Replaced per-entity viewer `HashMap`s with sorted `Vec<(usize, Weak<Player>)>` + `AtomicUsize` viewer counts, cached static `EntityType` tracking/activation classes (config values still read live), reused flat CSR spatial grids and per-tick `PlayerSnap` scratch buffers (`TrackerScratch` / `ActivationGuard`, releasing locks before `.await` and clearing player `Arc`s on drop), matched active viewers via `ptr::eq` before falling back to `Weak::upgrade()`, pre-filtered visible recipients in `publish_spawn` and `send_mobs`, avoided holding `world.read()` across awaits in `look_at`/`sync_motion`, and streamlined metadata storage/replay and `forget_all`. Checks: `rustfmt --edition 2024 --config skip_children=true`, `git diff --check`, `cargo +stable-x86_64-pc-windows-gnu check --locked --offline --package pumpkin` (0 code warnings; pre-existing `tauri-winres` manifest warning only), plus independent read-only subagent review (0 critical/high; 1 medium + 2 low edge cases fixed and re-checked). Remaining risks: live gameplay/runtime validation pending for late joins, teleports, dimension changes, disconnects, spectating/riding across grid cells, and scratch high-water-mark capacity under population spikes.

## Remaining phases

### 4 — Mob movement, AI and collisions

- [ ] Inspect pumpkin/src/entity/ai/path/mod.rs (loaded_state, resolve_loaded_into), entity/ai/goal/target_goal.rs and entity/animals.rs under pumpkin/src.
- The single-chunk collision path and shape buffer reuse already exist. Look for repeated section reads within one locked snapshot and redundant distance calculations. Keep current candidate order and tie handling.
- Preserve gravity, knockback, target eligibility, attack cooldowns, step heights, partial blocks and unloaded chunk behavior. Check negative coordinates and cross-chunk movement in code.

### 5 — Chunk streaming and lighting

- [ ] Follow pumpkin/src/world/chunker.rs through chunk delivery, pumpkin/src/world/lighting.rs and World::flush_block_updates. Check pumpkin-protocol/src/client/play/chunk_data.rs before changing serialization.
- Identify repeated neighborhood reads and duplicate pending work for the same chunk revision. Share only immutable, recipient-independent data. Include neighbor changes and block entities in invalidation.
- Preserve watch/unwatch transitions, chunk send events, light borders, acknowledgements, cancellation, unload/reload and packet order. Never reuse encrypted output across clients.

### 6 — Hoppers, furnaces and inventory transfers

- [ ] Inspect pumpkin/src/block/storage.rs (tick_loaded_hoppers) and pumpkin/src/block/blocks/furnace.rs (tick_furnaces).
- Look for repeated scans of idle containers and unnecessary stack copies. Consider scheduling by next eligible tick only if all wake paths are known. Include adjacent inventory changes, loose items, minecarts, fuel, redstone and chunk reloads.
- Keep cooldowns, transfer order, slot rules, item components, comparator effects, viewer sync and plugin cancellation. Avoid duplicate or lost transfers.

### 7 — Natural spawning and spawners

- [ ] Review pumpkin/src/block/spawner.rs and World::can_admit. Distinguish same-type counts from collision checks against all live mobs. Reuse existing indexes where predicates match.
- Keep final admission checks and insertion under the same lock. Preserve per-chunk caps, player range, spawn category, light checks, delays and RNG order. Do not change spawner defaults or custom NBT.

### 8 — Scheduled blocks, redstone and fluids

- [ ] Inspect pumpkin-world/src/level/block_ticks.rs and World::tick_scheduled_block_ticks. Identify redundant due-queue traversal or allocation. Do not merge distinct neighbor notifications.
- Preserve tick priority, insertion order, duplicate handling, zero/one delay semantics, both indexes and remaining delays across save/unload. Review pistons, observers and fluid chains.

### 9 — Packet fan-out and backpressure

- [ ] Trace World::broadcast_packet_all, broadcast_packet_except and viewer sends into the connection writer. Check which serialization is already shared. Reduce duplicate encoding only for identical recipient-independent payloads.
- Preserve connection state, compression thresholds, encryption, ordering, per-player filtering, queue limits and anti-crash checks. Closed channels must release pending work without losing valid packets for other players.

### 10 — Saving and recovery

- [ ] Inspect World::save_world and pumpkin-world/src/data/checkpoint.rs. Look for redundant snapshot copies, long lock holds and unchanged data written repeatedly.
- Preserve shutdown barriers, atomic replacement, dirty generations and retries. A concurrent edit during disk I/O must remain dirty. Never mark a checkpoint clean before verification. No live save migration.

## Owner validation later

When separately authorized, compare the same world, seed, player count, route and configuration against a recorded baseline. Use /timings report, entities and chunks. Compare p50/p95/p99 MSPT, spikes, memory and phase costs under idle, mob-heavy, traversal and hopper loads. Record vanilla behavior separately. Never extrapolate a local improvement to whole-server speed.
