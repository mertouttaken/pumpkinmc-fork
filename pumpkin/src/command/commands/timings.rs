use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use pumpkin_config::BASIC_CONFIG;
use pumpkin_util::{
    math::vector2::Vector2,
    text::{TextComponent, color::NamedColor},
};

use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::ConsumedArgs,
        tree::{CommandTree, builder::literal},
    },
    server::Server,
};

#[derive(Clone, Copy)]
enum Mode {
    Report,
    Entities,
    Chunks,
    On,
    Off,
    Reset,
    Save,
}

struct Executor(Mode);

#[derive(Default)]
struct WorldSummary {
    players: usize,
    loaded_chunks: usize,
    watched_chunks: usize,
    cached_packets: usize,
    total_entities: usize,
    mobs: usize,
    active_mobs: usize,
    items: usize,
    xp_orbs: usize,
    containers: usize,
    hoppers: usize,
    furnaces: usize,
    spawners: usize,
    entity_counts: HashMap<&'static str, (usize, usize)>,
    chunk_loads: HashMap<Vector2<i32>, ChunkLoad>,
}

#[derive(Default, Clone, Copy)]
struct ChunkLoad {
    entities: usize,
    mobs: usize,
    items: usize,
    xp_orbs: usize,
    containers: usize,
    spawners: usize,
}

impl ChunkLoad {
    fn score(self) -> usize {
        self.entities * 2 + self.containers * 3 + self.spawners * 8
    }
}

fn bar(pct: f64) -> String {
    let filled = ((pct / 10.0).round() as usize).min(10);
    let mut s = String::with_capacity(12);
    s.push('[');
    for i in 0..10 {
        s.push(if i < filled { '#' } else { '-' });
    }
    s.push(']');
    s
}

fn tps_color(tps: Option<f64>, target: f32) -> NamedColor {
    match tps {
        Some(v) if v >= f64::from(target) * 0.975 => NamedColor::Green,
        Some(v) if v >= f64::from(target) * 0.85 => NamedColor::Yellow,
        Some(_) => NamedColor::Red,
        None => NamedColor::Gray,
    }
}

async fn collect_world_summary(server: &Server) -> WorldSummary {
    let mut summary = WorldSummary::default();
    let worlds = server.worlds.read().await.clone();
    for world in &worlds {
        let players: Vec<_> = world.players.read().await.values().cloned().collect();
        let player_positions = crate::entity::tracker::ActivationPlayers::new(
            players.iter().map(|p| p.position()).collect(),
        );
        let tick = world.level_time.lock().await.world_age;

        summary.players += players.len();
        for entry in world.level.loaded_chunks.iter() {
            summary.loaded_chunks += 1;
            if world.level.is_chunk_watched(entry.key()) {
                summary.watched_chunks += 1;
            }
        }
        summary.cached_packets += world.chunk_packet_cache_len();

        {
            let entities = world.entities.read().await;
            summary.total_entities += entities.len();
            for entity in entities.values() {
                let base = entity.get_entity();
                let name = base.entity_type.resource_name;
                let chunk = base.chunk_pos.load();
                let load = summary.chunk_loads.entry(chunk).or_default();
                load.entities += 1;
                let is_active =
                    crate::entity::tracker::active(entity.as_ref(), tick, &player_positions);
                let counter = summary.entity_counts.entry(name).or_default();
                counter.0 += 1;
                if is_active {
                    counter.1 += 1;
                }
                if entity.dropped_item().is_some() {
                    summary.items += 1;
                    load.items += 1;
                } else if entity.exp_orb().is_some() {
                    summary.xp_orbs += 1;
                    load.xp_orbs += 1;
                } else if entity.mob().is_some() {
                    summary.mobs += 1;
                    load.mobs += 1;
                    if is_active {
                        summary.active_mobs += 1;
                    }
                }
            }
        }
        {
            let containers = world.open_containers.read().await;
            summary.containers += containers.len();
            for c in containers.values() {
                if let Some(block) = c.get_block() {
                    if block.name == "hopper" {
                        summary.hoppers += 1;
                    } else if matches!(block.name, "furnace" | "smoker" | "blast_furnace") {
                        summary.furnaces += 1;
                    }
                }
                if let Some(loc) = c.get_location() {
                    let chunk = loc.chunk_and_chunk_relative_position().0;
                    summary.chunk_loads.entry(chunk).or_default().containers += 1;
                }
            }
        }
        {
            let spawners = world.spawners.lock().await;
            summary.spawners += spawners.len();
            for pos in spawners.keys() {
                let chunk = pos.chunk_and_chunk_relative_position().0;
                summary.chunk_loads.entry(chunk).or_default().spawners += 1;
            }
        }
    }
    summary
}

fn format_full_text_report(
    server: &Server,
    summary: &WorldSummary,
    snap: &crate::server::timings::TimingsSnapshot,
    tick_report: &crate::server::ticker::TickReport,
) -> String {
    let target = BASIC_CONFIG.tps;
    let budget = if target.is_finite() && target > 0.0 {
        1000.0 / f64::from(target)
    } else {
        50.0
    };
    let rates = tick_report
        .tps
        .map(|rate| rate.map_or("-".to_owned(), |v| format!("{v:.2}")));
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let _ = server;

    let mut out = String::with_capacity(2048);
    out.push_str("=== Pumpkin Timings / Spark Raporu ===\n");
    out.push_str(&format!(
        "Olcum suresi: {} sn | Toplam tick: {} | Detayli entity profili: {}\n",
        snap.elapsed_secs,
        snap.total_ticks,
        if snap.detailed_enabled {
            "ACIK"
        } else {
            "KAPALI"
        }
    ));
    out.push_str(&format!(
        "TPS (1 / 5 / 15 dk): {} / {} / {} | Hedef: {:.2} | CPU cekirdek: {}\n",
        rates[0], rates[1], rates[2], target, cores
    ));
    if let Some(mspt) = &snap.mspt {
        let load_pct = (mspt.avg_ms / budget) * 100.0;
        out.push_str(&format!(
            "MSPT (son {} tick): min={:.2}ms | ort={:.2}ms ({:.1}%) | p50={:.2}ms | p95={:.2}ms | p99={:.2}ms | max={:.2}ms\n",
            mspt.sample_count,
            mspt.min_ms,
            mspt.avg_ms,
            load_pct,
            mspt.p50_ms,
            mspt.p95_ms,
            mspt.p99_ms,
            mspt.max_ms
        ));
    }
    out.push_str(&format!(
        "Lag sicramalari: >50ms={} | >100ms={}\n",
        snap.spikes_50ms, snap.spikes_100ms
    ));
    out.push_str(&format!(
        "Dunya: oyuncu={} | chunk={}/{} (cache={}) | entity={} (mob={} aktif={}, esya={}, xp={}) | konteyner={} (huni={}, firin={}) | spawner={}\n\n",
        summary.players,
        summary.watched_chunks,
        summary.loaded_chunks,
        summary.cached_packets,
        summary.total_entities,
        summary.mobs,
        summary.active_mobs,
        summary.items,
        summary.xp_orbs,
        summary.containers,
        summary.hoppers,
        summary.furnaces,
        summary.spawners
    ));

    out.push_str("-- Tick Faz Dagilimi --\n");
    for p in &snap.phases {
        out.push_str(&format!(
            "{:<28} {:>6.3} ms/t | max {:>6.2} ms | {:>5.1}% {} ({} cagri)\n",
            p.phase.label(),
            p.avg_ms_per_tick,
            p.max_ms,
            p.share_pct,
            bar(p.share_pct),
            p.calls
        ));
    }

    out.push_str("\n-- En Agir Entity Turleri --\n");
    for e in snap.entities.iter().take(20) {
        let (live, active) = summary.entity_counts.get(e.name).copied().unwrap_or((0, 0));
        out.push_str(&format!(
            "{:<22} {:>6.3} ms/t | {:>6.1} us/cagri | max {:>6.2} ms | {:>5.1}% | canli={} (aktif={}, {} cagri)\n",
            e.name, e.avg_ms_per_tick, e.avg_us_per_call, e.max_ms, e.share_pct, live, active, e.calls
        ));
    }

    let mut chunks: Vec<_> = summary.chunk_loads.iter().collect();
    chunks.sort_by_key(|(_, load)| std::cmp::Reverse(load.score()));
    out.push_str("\n-- En Agir 20 Chunk --\n");
    for (pos, load) in chunks.into_iter().take(20) {
        out.push_str(&format!(
            "Chunk ({:>5}, {:>5}) [x={}, z={}]: entity={} (mob={}, esya={}, xp={}) | konteyner={} | spawner={}\n",
            pos.x,
            pos.z,
            pos.x * 16 + 8,
            pos.z * 16 + 8,
            load.entities,
            load.mobs,
            load.items,
            load.xp_orbs,
            load.containers,
            load.spawners
        ));
    }
    out
}

#[async_trait]
impl CommandExecutor for Executor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        _args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        match self.0 {
            Mode::On => {
                server.timings.set_detailed(true);
                sender
                    .send_message(
                        TextComponent::text(
                            "Timings detayli entity profilleyici ACILDI. (/timings report)",
                        )
                        .color_named(NamedColor::Green),
                    )
                    .await;
                return Ok(());
            }
            Mode::Off => {
                server.timings.set_detailed(false);
                sender
                    .send_message(
                        TextComponent::text(
                            "Timings detayli entity profilleyici KAPATILDI (faz olcumu hafif modda devam eder).",
                        )
                        .color_named(NamedColor::Yellow),
                    )
                    .await;
                return Ok(());
            }
            Mode::Reset => {
                server.timings.reset();
                sender
                    .send_message(
                        TextComponent::text(
                            "Timings sayaclari sifirlandi. Yeni olcum penceresi basladi.",
                        )
                        .color_named(NamedColor::Green),
                    )
                    .await;
                return Ok(());
            }
            Mode::Save => {
                let tick_report = server.tick_metrics.lock().unwrap().report(Instant::now());
                let snap = server.timings.snapshot();
                let summary = collect_world_summary(server).await;
                let report = format_full_text_report(server, &summary, &snap, &tick_report);
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let path = PathBuf::from("timings").join(format!("timings-{ts}.txt"));
                let write_path = path.clone();
                let res = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                    if let Some(parent) = write_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    pumpkin_world::data::write_bytes_atomic(&write_path, report.as_bytes())
                })
                .await
                .map_err(|e| CommandError::GeneralCommandIssue(format!("Kayit hatasi: {e}")))?;
                match res {
                    Ok(()) => {
                        sender
                            .send_message(
                                TextComponent::text(format!(
                                    "Detayli timings raporu kaydedildi: {}",
                                    path.display()
                                ))
                                .color_named(NamedColor::Green),
                            )
                            .await;
                    }
                    Err(err) => {
                        return Err(CommandError::GeneralCommandIssue(format!(
                            "Timings raporu yazilamadi: {err}"
                        )));
                    }
                }
                return Ok(());
            }
            Mode::Entities => {
                let snap = server.timings.snapshot();
                let summary = collect_world_summary(server).await;
                sender
                    .send_message(
                        TextComponent::text(format!(
                            "=== Timings: Entity Profili (toplam={}, aktif mob={}/{}, profil={}) ===",
                            summary.total_entities,
                            summary.active_mobs,
                            summary.mobs,
                            if snap.detailed_enabled { "ACIK" } else { "KAPALI" }
                        ))
                        .color_named(NamedColor::Gold),
                    )
                    .await;
                if snap.entities.is_empty() {
                    let mut counts: Vec<_> = summary.entity_counts.into_iter().collect();
                    counts.sort_by_key(|(_, (total, _))| std::cmp::Reverse(*total));
                    for (name, (total, active)) in counts.into_iter().take(12) {
                        sender
                            .send_message(
                                TextComponent::text(format!(
                                    " {name}: {total} canli ({active} aktif)"
                                ))
                                .color_named(NamedColor::Gray),
                            )
                            .await;
                    }
                } else {
                    for e in snap.entities.iter().take(12) {
                        let (live, active) =
                            summary.entity_counts.get(e.name).copied().unwrap_or((0, 0));
                        let color = if e.share_pct >= 25.0 {
                            NamedColor::Red
                        } else if e.share_pct >= 10.0 {
                            NamedColor::Yellow
                        } else {
                            NamedColor::Green
                        };
                        sender
                            .send_message(
                                TextComponent::text(format!(
                                    " {:<18} {:.3}ms/t ({:.1}%) | {:.1}us | max {:.2}ms | {}/{} aktif",
                                    e.name,
                                    e.avg_ms_per_tick,
                                    e.share_pct,
                                    e.avg_us_per_call,
                                    e.max_ms,
                                    active,
                                    live
                                ))
                                .color_named(color),
                            )
                            .await;
                    }
                }
                return Ok(());
            }
            Mode::Chunks => {
                let summary = collect_world_summary(server).await;
                let mut chunks: Vec<_> = summary.chunk_loads.into_iter().collect();
                chunks.sort_by_key(|(_, load)| std::cmp::Reverse(load.score()));
                sender
                    .send_message(
                        TextComponent::text(format!(
                            "=== Timings: En Agir 10 Chunk (yuklu={}, izlenen={}) ===",
                            summary.loaded_chunks, summary.watched_chunks
                        ))
                        .color_named(NamedColor::Gold),
                    )
                    .await;
                if chunks.is_empty() {
                    sender
                        .send_message(
                            TextComponent::text(" Yuklu aktif entity/konteyner iceren chunk yok.")
                                .color_named(NamedColor::Gray),
                        )
                        .await;
                    return Ok(());
                }
                for (i, (pos, load)) in chunks.into_iter().take(10).enumerate() {
                    let color = if load.entities >= 80 || load.spawners >= 8 {
                        NamedColor::Red
                    } else if load.entities >= 30 || load.containers >= 20 {
                        NamedColor::Yellow
                    } else {
                        NamedColor::Green
                    };
                    sender
                        .send_message(
                            TextComponent::text(format!(
                                " #{:<2} ({},{}) [x={}, z={}]: {} ent ({} mob, {} esya, {} xp) | {} kont | {} spw",
                                i + 1,
                                pos.x,
                                pos.z,
                                pos.x * 16 + 8,
                                pos.z * 16 + 8,
                                load.entities,
                                load.mobs,
                                load.items,
                                load.xp_orbs,
                                load.containers,
                                load.spawners
                            ))
                            .color_named(color),
                        )
                        .await;
                }
                return Ok(());
            }
            Mode::Report => {}
        }

        let tick_report = server.tick_metrics.lock().unwrap().report(Instant::now());
        let snap = server.timings.snapshot();
        let summary = collect_world_summary(server).await;
        let target = BASIC_CONFIG.tps;
        let budget = if target.is_finite() && target > 0.0 {
            1000.0 / f64::from(target)
        } else {
            50.0
        };
        let rates = tick_report
            .tps
            .map(|rate| rate.map_or("-".to_owned(), |v| format!("{v:.2}")));
        let cores = std::thread::available_parallelism().map_or(1, usize::from);

        sender
            .send_message(
                TextComponent::text(format!(
                    "=== Pumpkin Timings ({} sn | {} tick | {} cekirdek) ===",
                    snap.elapsed_secs, snap.total_ticks, cores
                ))
                .color_named(NamedColor::Gold),
            )
            .await;
        sender
            .send_message(
                TextComponent::text(format!(
                    "TPS (1/5/15 dk): {} / {} / {}  |  Hedef: {:.1}",
                    rates[0], rates[1], rates[2], target
                ))
                .color_named(tps_color(tick_report.tps[0], target)),
            )
            .await;

        if let Some(mspt) = &snap.mspt {
            let load_pct = (mspt.avg_ms / budget) * 100.0;
            let color = if mspt.p95_ms < budget * 0.7 {
                NamedColor::Green
            } else if mspt.p95_ms < budget {
                NamedColor::Yellow
            } else {
                NamedColor::Red
            };
            sender
                .send_message(
                    TextComponent::text(format!(
                        "MSPT ({} t): min {:.2} | ort {:.2} ({:.1}%) | p50 {:.2} | p95 {:.2} | p99 {:.2} | max {:.2} ms",
                        mspt.sample_count,
                        mspt.min_ms,
                        mspt.avg_ms,
                        load_pct,
                        mspt.p50_ms,
                        mspt.p95_ms,
                        mspt.p99_ms,
                        mspt.max_ms
                    ))
                    .color_named(color),
                )
                .await;
        }
        sender
            .send_message(
                TextComponent::text(format!(
                    "Sicramalar: >50ms: {} | >100ms: {}  |  Chunk: {}/{} (cache: {})",
                    snap.spikes_50ms,
                    snap.spikes_100ms,
                    summary.watched_chunks,
                    summary.loaded_chunks,
                    summary.cached_packets
                ))
                .color_named(NamedColor::Aqua),
            )
            .await;
        sender
            .send_message(
                TextComponent::text(format!(
                    "Varlik: {} ({} mob/{} aktif, {} esya, {} xp) | Konteyner: {} ({} huni, {} firin) | Spawner: {}",
                    summary.total_entities,
                    summary.mobs,
                    summary.active_mobs,
                    summary.items,
                    summary.xp_orbs,
                    summary.containers,
                    summary.hoppers,
                    summary.furnaces,
                    summary.spawners
                ))
                .color_named(NamedColor::Gray),
            )
            .await;

        sender
            .send_message(
                TextComponent::text("--- Tick Faz Dagilimi (en agir 8 faz) ---")
                    .color_named(NamedColor::Gold),
            )
            .await;
        for p in snap.phases.iter().take(8) {
            if p.calls == 0 {
                continue;
            }
            let color = if p.share_pct >= 35.0 {
                NamedColor::Red
            } else if p.share_pct >= 15.0 {
                NamedColor::Yellow
            } else {
                NamedColor::Green
            };
            sender
                .send_message(
                    TextComponent::text(format!(
                        " {:<26} {:.3}ms/t | max {:.2}ms | {:>4.1}% {}",
                        p.phase.label(),
                        p.avg_ms_per_tick,
                        p.max_ms,
                        p.share_pct,
                        bar(p.share_pct)
                    ))
                    .color_named(color),
                )
                .await;
        }
        sender
            .send_message(
                TextComponent::text(
                    "Alt komutlar: /timings <report|entities|chunks|on|off|reset|save>",
                )
                .color_named(NamedColor::DarkGray),
            )
            .await;
        Ok(())
    }
}

pub fn init_command_tree() -> CommandTree {
    CommandTree::new(
        ["timings"],
        "Spark-style live TPS, MSPT percentiles, tick phases, entity and chunk profiler.",
    )
    .execute(Executor(Mode::Report))
    .then(literal("report").execute(Executor(Mode::Report)))
    .then(literal("entities").execute(Executor(Mode::Entities)))
    .then(literal("chunks").execute(Executor(Mode::Chunks)))
    .then(literal("on").execute(Executor(Mode::On)))
    .then(literal("off").execute(Executor(Mode::Off)))
    .then(literal("reset").execute(Executor(Mode::Reset)))
    .then(literal("save").execute(Executor(Mode::Save)))
}
