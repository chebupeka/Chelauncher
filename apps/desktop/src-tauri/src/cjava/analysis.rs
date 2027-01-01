use super::Options;
use crate::{
    library_fs::component,
    tuning::{conflict, io, parse_video, read_bounded, regular},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chelauncher_domain::{
    Result,
    launch::{FrameStats, LaunchPlan},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, time::SystemTime};

/// Output from one game. All timing windows are sampled while focused in a
/// world. Zero available temperature samples means "unknown", never 0 °C.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Metrics {
    pub frames: u32,
    pub duration_ms: u32,
    p95_ms: u32,
    p99_ms: u32,
    over50_ms: u64,
    over100_ms: u64,
    pub windows: u32,
    pub low: u32,
    with_cpu: u32,
    with_gpu: u32,
    cpu_busy: u32,
    gpu_busy: u32,
    heap_pressure: u32,
    limited: u32,
    eco_samples: u32,
    heap_mib: u32,
    peak_heap: u32,
    peak_cpu: u8,
    peak_gpu: u8,
    hot: u8,
    base_chunks: u16,
    min_chunks: u16,
    changes: u32,
    start_cap: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    file: String,
    ms: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Recorded {
    at: i64,
    stamp: String,
    goal: u16,
    pub metrics: Metrics,
    pub next_cap: u16,
    mods: Vec<Entry>,
    advice: Vec<String>,
    host: bool,
}

impl Metrics {
    fn valid(&self) -> bool {
        self.frames < 1_000_000_000
            && self.duration_ms <= 31 * 86_400_000
            && self.windows <= self.duration_ms.saturating_add(1000) / 2000
            && self.low <= self.windows
            && self.eco_samples <= self.windows
            && self.limited <= self.windows
            && self.with_cpu <= self.low
            && self.with_gpu <= self.low
            && self.heap_pressure <= self.low
            && self.cpu_busy <= self.with_cpu
            && self.gpu_busy <= self.with_gpu
            && self.hot <= 1
            && self.peak_gpu <= 125
            && self.peak_cpu <= 125
            && self.base_chunks <= 256
            && self.start_cap <= 256
            && self.min_chunks <= 256
            && self.changes <= self.windows
            && self.over100_ms <= self.over50_ms
            && self.over50_ms <= u64::from(self.frames)
            && self.p95_ms <= self.p99_ms
            && self.p99_ms <= 5000
            && self.peak_heap <= self.heap_mib
            && self.heap_mib <= 1_048_576
            && (self.frames == 0
                || self.duration_ms > 0
                    && self.p95_ms > 0
                    && self.frames <= self.duration_ms.saturating_mul(30))
    }
    pub(super) fn stats(&self) -> Option<FrameStats> {
        if self.duration_ms < 10_000 || self.frames < 30 || !self.valid() {
            return None;
        }
        Some(FrameStats {
            frame_count: u64::from(self.frames),
            duration_ms: u64::from(self.duration_ms),
            average_fps: self.fps(),
            p95_ms: f64::from(self.p95_ms),
            p99_ms: f64::from(self.p99_ms),
            over50_ms: self.over50_ms,
            over100_ms: self.over100_ms,
        })
    }
    fn fps(&self) -> f64 {
        f64::from(self.frames) * 1000.0 / f64::from(self.duration_ms.max(1))
    }
    fn advice(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.hot == 1 {
            notes.push("temperature");
        }
        if self.eco_samples > 0 {
            notes.push("battery");
        }
        if self.windows < 10 {
            notes.push("short");
        } else if self.limited > self.windows / 3 {
            notes.push("limit");
        }
        if self.low >= 4 && self.low >= self.windows / 5 {
            let mut found = false;
            for (signal, count) in [
                ("memory", self.heap_pressure),
                ("gpu", self.gpu_busy),
                ("cpu", self.cpu_busy),
            ] {
                if count * 2 >= self.low {
                    notes.push(signal);
                    found = true;
                }
            }
            if !found {
                notes.push("unknown");
            }
        }
        if notes.is_empty() {
            notes.push("stable");
        }
        notes.into_iter().map(str::to_string).collect()
    }
    fn useful(&self) -> bool {
        self.duration_ms >= 30_000
            && self.windows >= 12
            && self.eco_samples == 0
            && self.hot == 0
            && self.limited == 0
            && self.base_chunks > 4
            && self.base_chunks <= 32
            && self.frames >= 120
    }
}

fn slow_mods(root: &Path) -> Vec<Entry> {
    let Ok(data) = read_bounded(&root.join("entrypoints.txt"), 384 * 1024) else {
        return vec![];
    };
    let mut mods = String::from_utf8_lossy(&data)
        .lines()
        .filter_map(|line| {
            let (encoded, delay) = line.split_once(' ')?;
            let file = String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?;
            let ms: u64 = delay.parse().ok()?;
            (component(&file)
                && file.to_lowercase().ends_with(".jar")
                && (1..=3_600_000).contains(&ms))
            .then_some(Entry { file, ms })
        })
        .collect::<Vec<_>>();
    mods.sort_by_key(|row| std::cmp::Reverse(row.ms));
    mods.truncate(8);
    mods
}

/// Only consecutive, comparable runs can move the initial distance. Heating,
/// battery and a lower deliberate frame cap suppress learning.
pub(super) fn initial(history: &[Recorded], stamp: &str, options: &Options) -> u16 {
    if !options.enabled(super::Feature::AutoTune) {
        return 0;
    }
    history
        .iter()
        .find(|r| {
            r.stamp == stamp && r.goal == options.goal && r.metrics.useful() && r.metrics.valid()
        })
        .filter(|r| r.next_cap == 0 || (4..=r.metrics.base_chunks).contains(&r.next_cap))
        .map_or(0, |r| r.next_cap)
}
fn next_cap(history: &[Recorded], stamp: &str, goal: u16, m: &Metrics) -> u16 {
    if !m.useful() {
        return m.start_cap;
    }
    let Some(prior) = history
        .iter()
        .find(|r| r.stamp == stamp && r.goal == goal && r.metrics.useful() && r.metrics.valid())
    else {
        return m.start_cap;
    };
    let previous = &prior.metrics;
    if previous.start_cap != m.start_cap || previous.base_chunks != m.base_chunks {
        return m.start_cap;
    }
    let current = if m.start_cap > 0 {
        m.start_cap.min(m.base_chunks)
    } else {
        m.base_chunks
    };
    let slow = |s: &Metrics| s.low * 3 >= s.windows && s.heap_pressure * 2 < s.low;
    let stable = |s: &Metrics| s.low * 16 < s.windows && s.fps() >= f64::from(goal) * 0.98;
    if slow(m) && slow(previous) {
        return current
            .saturating_sub(2)
            .max(4)
            .max(m.base_chunks.div_ceil(2));
    }
    if stable(m) && stable(previous) && current < m.base_chunks {
        return if current + 1 >= m.base_chunks {
            0
        } else {
            current + 1
        };
    }
    m.start_cap
}

pub(super) fn report(
    dir: &Path,
    history: &[Recorded],
    options: &Options,
    stamp: String,
    success: bool,
) -> Result<Recorded> {
    let metrics: Metrics = serde_json::from_slice(&read_bounded(&dir.join("summary.json"), 8192)?)
        .map_err(conflict)?;
    if !metrics.valid() {
        return Err(conflict("Замер не завершён."));
    }
    let mut advice = metrics.advice();
    let mods = slow_mods(dir);
    if mods.first().is_some_and(|entry| entry.ms >= 500) {
        advice.push("startup".into());
    }
    let host = read_bounded(&dir.join("host.txt"), 192).is_ok();
    let next = if options.enabled(super::Feature::AutoTune) && success && host {
        next_cap(history, &stamp, options.goal, &metrics)
    } else {
        0
    };
    Ok(Recorded {
        at: chrono::Utc::now().timestamp_millis(),
        stamp: if success && host {
            stamp
        } else {
            String::new()
        },
        goal: options.goal,
        metrics,
        next_cap: next,
        mods,
        advice,
        host,
    })
}

pub(super) fn context(
    plan: &LaunchPlan,
    version: &str,
    loader: &str,
) -> Result<(String, u16, bool)> {
    let path = plan.working_directory.join("options.txt");
    let video = if path.try_exists().map_err(io)? {
        parse_video(&String::from_utf8_lossy(&read_bounded(&path, 1024 * 1024)?))
    } else {
        BTreeMap::new()
    };
    let mods = plan.working_directory.join("mods");
    let mut files = BTreeMap::new();
    if mods.try_exists().map_err(io)? {
        if !fs::symlink_metadata(&mods).is_ok_and(|m| m.is_dir() && regular(&m)) {
            return Err(conflict("Недоступна папка модов."));
        }
        for item in fs::read_dir(mods).map_err(io)? {
            let item = item.map_err(io)?;
            let file = item.file_name().to_string_lossy().to_string();
            if !file.to_ascii_lowercase().ends_with(".jar") {
                continue;
            }
            let metadata = item.metadata().map_err(io)?;
            if metadata.is_file() && regular(&metadata) {
                let time = metadata
                    .modified()
                    .ok()
                    .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map(|t| t.as_millis());
                files.insert(file, (metadata.len(), time));
            }
        }
    }
    let heap = plan.jvm_args.iter().find(|arg| arg.starts_with("-Xmx"));
    let data = serde_json::to_vec(&(version, loader, &plan.java_executable, heap, &video, files))
        .map_err(conflict)?;
    let limit = video
        .get("maxFps")
        .and_then(|n| n.parse::<u16>().ok())
        .filter(|n| *n < 260)
        .unwrap_or_default();
    Ok((
        hex::encode(Sha256::digest(data)),
        limit,
        video.get("enableVsync").is_some_and(|v| v == "true"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Metrics {
        Metrics {
            frames: 1600,
            duration_ms: 40_000,
            p95_ms: 42,
            p99_ms: 70,
            windows: 19,
            low: 12,
            with_cpu: 12,
            with_gpu: 12,
            gpu_busy: 11,
            base_chunks: 14,
            min_chunks: 12,
            heap_mib: 4096,
            peak_heap: 3050,
            ..Metrics::default()
        }
    }
    fn recorded(metrics: Metrics) -> Recorded {
        Recorded {
            at: 50,
            stamp: "same".into(),
            goal: 60,
            metrics,
            next_cap: 0,
            mods: vec![],
            advice: vec![],
            host: true,
        }
    }
    #[test]
    fn learning_needs_two_uncapped_matching_games() {
        let m = sample();
        assert!(m.valid());
        assert_eq!(next_cap(&[], "same", 60, &m), 0);
        let history = [recorded(m.clone())];
        assert_eq!(next_cap(&history, "other", 60, &m), 0);
        assert_eq!(next_cap(&history, "same", 144, &m), 0);
        assert_eq!(next_cap(&history, "same", 60, &m), 12);
        for mut issue in [
            Metrics {
                eco_samples: 1,
                ..m.clone()
            },
            Metrics {
                hot: 1,
                ..m.clone()
            },
            Metrics {
                limited: 2,
                ..m.clone()
            },
        ] {
            assert_eq!(next_cap(&history, "same", 60, &issue), 0);
            issue.low = 1000;
            assert!(!issue.valid());
        }
        let better = Metrics {
            frames: 2400,
            low: 0,
            gpu_busy: 0,
            with_cpu: 0,
            with_gpu: 0,
            start_cap: 12,
            ..m
        };
        assert_eq!(next_cap(&history, "same", 60, &better), 12);
        assert_eq!(
            next_cap(&[recorded(better.clone())], "same", 60, &better),
            13
        );
    }
    #[test]
    fn diagnosis_requires_measurements() {
        let mut m = sample();
        assert_eq!(m.advice(), ["gpu"]);
        m.gpu_busy = 0;
        m.with_gpu = 0;
        assert_eq!(m.advice(), ["unknown"]);
        m.cpu_busy = 10;
        assert_eq!(m.advice(), ["cpu"]);
        m.cpu_busy = 1;
        m.heap_pressure = 8;
        assert_eq!(m.advice(), ["memory"]);
        m.hot = 1;
        assert_eq!(m.advice()[0], "temperature");
        m.over100_ms = 1000;
        assert!(m.stats().is_none());
    }
    #[test]
    fn accepts_only_valid_mod_timings() {
        let dir = tempfile::tempdir().unwrap();
        let text = [
            "one.jar 11",
            "two.jar 2500",
            "bad.exe 900",
            "../private.jar 3000",
            "three.jar 2000000000",
        ]
        .map(|v| {
            let (file, time) = v.split_once(' ').unwrap();
            format!("{} {time}", STANDARD.encode(file))
        })
        .join("\n");
        fs::write(dir.path().join("entrypoints.txt"), text).unwrap();
        let found = slow_mods(dir.path());
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[0],
            Entry {
                file: "two.jar".into(),
                ms: 2500
            }
        );
    }
}
