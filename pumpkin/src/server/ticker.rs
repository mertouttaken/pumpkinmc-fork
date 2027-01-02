use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use tokio::time::sleep_until;

use crate::SHOULD_STOP;

use super::Server;

const WINDOWS: [u64; 3] = [60, 300, 900];
const SHORT_WINDOWS: [u64; 3] = [5, 10, 15];

#[derive(Default)]
pub(crate) struct TickMetrics {
    started_at: Option<Instant>,
    seconds: VecDeque<TickSecond>,
}

#[derive(Default)]
struct TickSecond {
    index: u64,
    ticks: u64,
    total_work: Duration,
    longest_tick: Duration,
}

pub(crate) struct TickReport {
    pub tps: [Option<f64>; 3],
    pub short_tps: [Option<f64>; 4],
    pub mspt: Option<(f64, f64)>,
    pub recent_ticks: u64,
    pub measured_seconds: u64,
}

impl TickMetrics {
    fn record(&mut self, started_at: Instant, finished_at: Instant, work: Duration) {
        let index = (finished_at - started_at).as_secs();
        self.started_at = Some(started_at);

        let oldest = index.saturating_sub(WINDOWS[2]);
        while self
            .seconds
            .front()
            .is_some_and(|sample| sample.index < oldest)
        {
            self.seconds.pop_front();
        }
        if self
            .seconds
            .back()
            .is_none_or(|sample| sample.index != index)
        {
            self.seconds.push_back(TickSecond {
                index,
                ..TickSecond::default()
            });
        }
        let sample = self.seconds.back_mut().unwrap();
        sample.ticks += 1;
        sample.total_work += work;
        sample.longest_tick = sample.longest_tick.max(work);
    }

    pub fn report(&self, now: Instant) -> TickReport {
        let elapsed = self.started_at.map_or(0, |start| (now - start).as_secs());
        let mut totals = [0; WINDOWS.len()];
        let mut short = [0; SHORT_WINDOWS.len()];
        let mut work = Duration::ZERO;
        let mut peak = Duration::ZERO;

        // Use completed seconds so the current partial bucket cannot skew the rate.
        for sample in self.seconds.iter().filter(|sample| sample.index < elapsed) {
            let age = elapsed - sample.index;
            for (total, window) in totals.iter_mut().zip(WINDOWS) {
                if age <= window {
                    *total += sample.ticks;
                }
            }
            if age <= WINDOWS[0] {
                for (total, window) in short.iter_mut().zip(SHORT_WINDOWS) {
                    if age <= window {
                        *total += sample.ticks;
                    }
                }
                work += sample.total_work;
                peak = peak.max(sample.longest_tick);
            }
        }

        let rate = |ticks: u64, window: u64| {
            (elapsed > 0).then(|| ticks as f64 / elapsed.min(window) as f64)
        };
        let tps = std::array::from_fn(|i| rate(totals[i], WINDOWS[i]));
        let [five, ten, fifteen] = std::array::from_fn(|i| rate(short[i], SHORT_WINDOWS[i]));
        TickReport {
            tps,
            short_tps: [five, ten, fifteen, tps[0]],
            mspt: (totals[0] > 0).then(|| {
                (
                    work.as_secs_f64() * 1000.0 / totals[0] as f64,
                    peak.as_secs_f64() * 1000.0,
                )
            }),
            recent_ticks: totals[0],
            measured_seconds: elapsed.min(WINDOWS[2]),
        }
    }
}

pub struct TickControl {
    pub tick_rate: f32,
    pub frozen: bool,
    pub step_ticks: i32,
    pub sprint_ticks: i32,
}

impl Default for TickControl {
    fn default() -> Self {
        Self {
            tick_rate: pumpkin_config::BASIC_CONFIG.tps,
            frozen: false,
            step_ticks: 0,
            sprint_ticks: 0,
        }
    }
}

pub struct Ticker {
    tick_interval: Duration,
}

impl Ticker {
    #[must_use]
    pub fn new(tps: f32) -> Self {
        assert!(
            tps.is_finite() && tps > 0.0,
            "TPS must be positive and finite"
        );
        Self {
            tick_interval: Duration::from_secs_f64(1.0 / f64::from(tps))
                .max(Duration::from_micros(100)),
        }
    }

    fn next_deadline(&self, deadline: Instant, started: Instant) -> Instant {
        // Keep the original cadence across late wakes. Drop the backlog after a stall.
        if started.duration_since(deadline) >= self.tick_interval {
            started + self.tick_interval
        } else {
            deadline + self.tick_interval
        }
    }

    /// IMPORTANT: Run this in a new thread/tokio task.
    pub async fn run(&mut self, server: &Server) {
        let started_at = Instant::now();
        let mut deadline = started_at;
        while !SHOULD_STOP.load(std::sync::atomic::Ordering::Relaxed) {
            let (rate, sprinting) = {
                let ctl = server
                    .tick_control
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                (ctl.tick_rate, ctl.sprint_ticks > 0)
            };
            if rate.is_finite() && rate > 0.0 {
                self.tick_interval =
                    Duration::from_secs_f64(1.0 / f64::from(rate)).max(Duration::from_micros(100));
            }
            if !sprinting && deadline > Instant::now() {
                sleep_until(deadline.into()).await;
                continue;
            }
            let now = Instant::now();
            deadline = if sprinting {
                now
            } else {
                self.next_deadline(deadline, now)
            };
            let run_simulation = {
                let mut ctl = server
                    .tick_control
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if ctl.sprint_ticks > 0 {
                    ctl.sprint_ticks -= 1;
                    true
                } else if !ctl.frozen {
                    true
                } else if ctl.step_ticks > 0 {
                    ctl.step_ticks -= 1;
                    true
                } else {
                    false
                }
            };
            if run_simulation {
                server.tick().await;
                if sprinting {
                    tokio::task::yield_now().await;
                }
            }
            let finished_at = Instant::now();
            let work = finished_at - now;
            let total_ns = self.tick_interval.as_nanos().min(i64::MAX as u128) as i64;
            let work_ns = work.as_nanos().min(i64::MAX as u128) as i64;
            let idle_ns = total_ns.saturating_sub(work_ns);
            // A frozen loop still services the connection. Only simulation steps count as ticks.
            if run_simulation {
                server
                    .tick_metrics
                    .lock()
                    .unwrap()
                    .record(started_at, finished_at, work);
                server.timings.record_tick(work);
            }
            server
                .broadcast_debug_sample([total_ns, work_ns, 0, idle_ns])
                .await;
        }
        log::debug!("Ticker stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_wakes_do_not_accumulate() {
        let ticker = Ticker::new(20.0);
        let start = Instant::now();
        let mut deadline = start;
        for _ in 0..1200 {
            deadline = ticker.next_deadline(deadline, deadline + Duration::from_millis(11));
        }
        assert_eq!(deadline - start, Duration::from_secs(60));
    }

    #[test]
    fn stall_does_not_trigger_a_burst() {
        let ticker = Ticker::new(20.0);
        let start = Instant::now();
        let resumed = start + Duration::from_secs(2);
        assert_eq!(
            ticker.next_deadline(start, resumed) - resumed,
            Duration::from_millis(50)
        );
    }
}
