use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

const MAX_TICK_SAMPLES: usize = 1200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum TimingsPhase {
    FlushBlocksAndLight = 0,
    ScheduledTicks = 1,
    RandomTicks = 2,
    Spawners = 3,
    ChunkGc = 4,
    Hoppers = 5,
    Furnaces = 6,
    DevicesAndBrewing = 7,
    WeatherAndWorld = 8,
    Players = 9,
    EntityTracking = 10,
    PressurePlates = 11,
    NaturalSpawns = 12,
    Entities = 13,
}

impl TimingsPhase {
    pub(crate) const COUNT: usize = 14;

    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::FlushBlocksAndLight,
        Self::ScheduledTicks,
        Self::RandomTicks,
        Self::Spawners,
        Self::ChunkGc,
        Self::Hoppers,
        Self::Furnaces,
        Self::DevicesAndBrewing,
        Self::WeatherAndWorld,
        Self::Players,
        Self::EntityTracking,
        Self::PressurePlates,
        Self::NaturalSpawns,
        Self::Entities,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::FlushBlocksAndLight => "Blok/Isik Paketleri",
            Self::ScheduledTicks => "Zamanli Blok/Redstone/Sivi",
            Self::RandomTicks => "Rastgele Blok/Tarim",
            Self::Spawners => "Spawnerlar",
            Self::ChunkGc => "Chunk GC",
            Self::Hoppers => "Huniler (Hopper)",
            Self::Furnaces => "Firinlar",
            Self::DevicesAndBrewing => "Etkilesimli Blok/Iksir",
            Self::WeatherAndWorld => "Hava/Beacon/Koy",
            Self::Players => "Oyuncu Tick",
            Self::EntityTracking => "Entity Izleyici",
            Self::PressurePlates => "Basinc Plakalari",
            Self::NaturalSpawns => "Dogal Mob Dogmasi",
            Self::Entities => "Entity & Mob AI",
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct EntityTiming {
    pub(crate) total_ns: u64,
    pub(crate) max_ns: u64,
    pub(crate) calls: u64,
}

struct TimingsSamples {
    started_at: Instant,
    recent_tick_ns: VecDeque<u64>,
    entity_types: HashMap<&'static str, EntityTiming>,
}

impl Default for TimingsSamples {
    fn default() -> Self {
        Self {
            started_at: Instant::now(),
            recent_tick_ns: VecDeque::with_capacity(MAX_TICK_SAMPLES),
            entity_types: HashMap::new(),
        }
    }
}

pub(crate) struct PhaseSnapshot {
    pub(crate) phase: TimingsPhase,
    pub(crate) avg_ms_per_tick: f64,
    pub(crate) max_ms: f64,
    pub(crate) share_pct: f64,
    pub(crate) calls: u64,
}

pub(crate) struct EntityTimingSnapshot {
    pub(crate) name: &'static str,
    pub(crate) avg_ms_per_tick: f64,
    pub(crate) avg_us_per_call: f64,
    pub(crate) max_ms: f64,
    pub(crate) share_pct: f64,
    pub(crate) calls: u64,
}

pub(crate) struct MsptPercentiles {
    pub(crate) min_ms: f64,
    pub(crate) avg_ms: f64,
    pub(crate) p50_ms: f64,
    pub(crate) p95_ms: f64,
    pub(crate) p99_ms: f64,
    pub(crate) max_ms: f64,
    pub(crate) sample_count: usize,
}

pub(crate) struct TimingsSnapshot {
    pub(crate) elapsed_secs: u64,
    pub(crate) total_ticks: u64,
    pub(crate) spikes_50ms: u64,
    pub(crate) spikes_100ms: u64,
    pub(crate) detailed_enabled: bool,
    pub(crate) mspt: Option<MsptPercentiles>,
    pub(crate) phases: Vec<PhaseSnapshot>,
    pub(crate) entities: Vec<EntityTimingSnapshot>,
}

pub(crate) struct TimingsProfiler {
    detailed_entities: AtomicBool,
    total_ticks: AtomicU64,
    spikes_50ms: AtomicU64,
    spikes_100ms: AtomicU64,
    phase_total_ns: [AtomicU64; TimingsPhase::COUNT],
    phase_max_ns: [AtomicU64; TimingsPhase::COUNT],
    phase_calls: [AtomicU64; TimingsPhase::COUNT],
    samples: Mutex<TimingsSamples>,
}

impl Default for TimingsProfiler {
    fn default() -> Self {
        Self {
            detailed_entities: AtomicBool::new(true),
            total_ticks: AtomicU64::new(0),
            spikes_50ms: AtomicU64::new(0),
            spikes_100ms: AtomicU64::new(0),
            phase_total_ns: std::array::from_fn(|_| AtomicU64::new(0)),
            phase_max_ns: std::array::from_fn(|_| AtomicU64::new(0)),
            phase_calls: std::array::from_fn(|_| AtomicU64::new(0)),
            samples: Mutex::new(TimingsSamples::default()),
        }
    }
}

impl TimingsProfiler {
    #[inline]
    pub(crate) fn detailed_enabled(&self) -> bool {
        self.detailed_entities.load(Relaxed)
    }

    pub(crate) fn set_detailed(&self, enabled: bool) {
        self.detailed_entities.store(enabled, Relaxed);
    }

    #[inline]
    pub(crate) fn record_phase(&self, phase: TimingsPhase, elapsed: Duration) {
        let idx = phase as usize;
        let ns = elapsed.as_nanos().min(u128::from(u64::MAX)) as u64;
        self.phase_total_ns[idx].fetch_add(ns, Relaxed);
        self.phase_max_ns[idx].fetch_max(ns, Relaxed);
        self.phase_calls[idx].fetch_add(1, Relaxed);
    }

    pub(crate) fn record_tick(&self, work: Duration) {
        let ns = work.as_nanos().min(u128::from(u64::MAX)) as u64;
        self.total_ticks.fetch_add(1, Relaxed);
        if ns >= 50_000_000 {
            self.spikes_50ms.fetch_add(1, Relaxed);
        }
        if ns >= 100_000_000 {
            self.spikes_100ms.fetch_add(1, Relaxed);
        }
        let mut guard = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        if guard.recent_tick_ns.len() >= MAX_TICK_SAMPLES {
            guard.recent_tick_ns.pop_front();
        }
        guard.recent_tick_ns.push_back(ns);
    }

    pub(crate) fn record_entity_batch(&self, batch: HashMap<&'static str, (u64, u64, u64)>) {
        if batch.is_empty() {
            return;
        }
        let mut guard = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        for (name, (total_ns, max_ns, calls)) in batch {
            let entry = guard.entity_types.entry(name).or_default();
            entry.total_ns = entry.total_ns.saturating_add(total_ns);
            entry.max_ns = entry.max_ns.max(max_ns);
            entry.calls = entry.calls.saturating_add(calls);
        }
    }

    pub(crate) fn reset(&self) {
        self.total_ticks.store(0, Relaxed);
        self.spikes_50ms.store(0, Relaxed);
        self.spikes_100ms.store(0, Relaxed);
        for i in 0..TimingsPhase::COUNT {
            self.phase_total_ns[i].store(0, Relaxed);
            self.phase_max_ns[i].store(0, Relaxed);
            self.phase_calls[i].store(0, Relaxed);
        }
        let mut guard = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        guard.started_at = Instant::now();
        guard.recent_tick_ns.clear();
        guard.entity_types.clear();
    }

    pub(crate) fn snapshot(&self) -> TimingsSnapshot {
        let total_ticks = self.total_ticks.load(Relaxed);
        let denom = total_ticks.max(1) as f64;
        let spikes_50ms = self.spikes_50ms.load(Relaxed);
        let spikes_100ms = self.spikes_100ms.load(Relaxed);
        let detailed_enabled = self.detailed_entities.load(Relaxed);

        let mut phase_totals = [0u64; TimingsPhase::COUNT];
        let mut phase_sum_ns = 0u128;
        for i in 0..TimingsPhase::COUNT {
            let t = self.phase_total_ns[i].load(Relaxed);
            phase_totals[i] = t;
            phase_sum_ns += u128::from(t);
        }
        let phase_sum = (phase_sum_ns.max(1)) as f64;

        let mut phases: Vec<PhaseSnapshot> = TimingsPhase::ALL
            .into_iter()
            .map(|phase| {
                let i = phase as usize;
                let total_ns = phase_totals[i];
                let max_ns = self.phase_max_ns[i].load(Relaxed);
                let calls = self.phase_calls[i].load(Relaxed);
                PhaseSnapshot {
                    phase,
                    avg_ms_per_tick: (total_ns as f64 / 1_000_000.0) / denom,
                    max_ms: max_ns as f64 / 1_000_000.0,
                    share_pct: (total_ns as f64 / phase_sum) * 100.0,
                    calls,
                }
            })
            .collect();
        phases.sort_by(|a, b| b.avg_ms_per_tick.total_cmp(&a.avg_ms_per_tick));

        let (elapsed_secs, mspt, entity_map) = {
            let guard = self.samples.lock().unwrap_or_else(|e| e.into_inner());
            let elapsed_secs = guard.started_at.elapsed().as_secs();
            let mspt = if guard.recent_tick_ns.is_empty() {
                None
            } else {
                let mut sorted: Vec<u64> = guard.recent_tick_ns.iter().copied().collect();
                sorted.sort_unstable();
                let n = sorted.len();
                let sum: u128 = sorted.iter().map(|&v| u128::from(v)).sum();
                let pct = |p: f64| -> f64 {
                    let idx = (((n - 1) as f64) * p).round() as usize;
                    sorted[idx.min(n - 1)] as f64 / 1_000_000.0
                };
                Some(MsptPercentiles {
                    min_ms: sorted[0] as f64 / 1_000_000.0,
                    avg_ms: (sum as f64 / n as f64) / 1_000_000.0,
                    p50_ms: pct(0.50),
                    p95_ms: pct(0.95),
                    p99_ms: pct(0.99),
                    max_ms: sorted[n - 1] as f64 / 1_000_000.0,
                    sample_count: n,
                })
            };
            (elapsed_secs, mspt, guard.entity_types.clone())
        };

        let entity_sum_ns: u128 = entity_map.values().map(|v| u128::from(v.total_ns)).sum();
        let entity_sum = entity_sum_ns.max(1) as f64;
        let mut entities: Vec<EntityTimingSnapshot> = entity_map
            .into_iter()
            .map(|(name, stats)| EntityTimingSnapshot {
                name,
                avg_ms_per_tick: (stats.total_ns as f64 / 1_000_000.0) / denom,
                avg_us_per_call: (stats.total_ns as f64 / 1_000.0) / stats.calls.max(1) as f64,
                max_ms: stats.max_ns as f64 / 1_000_000.0,
                share_pct: (stats.total_ns as f64 / entity_sum) * 100.0,
                calls: stats.calls,
            })
            .collect();
        entities.sort_by(|a, b| b.avg_ms_per_tick.total_cmp(&a.avg_ms_per_tick));

        TimingsSnapshot {
            elapsed_secs,
            total_ticks,
            spikes_50ms,
            spikes_100ms,
            detailed_enabled,
            mspt,
            phases,
            entities,
        }
    }
}
