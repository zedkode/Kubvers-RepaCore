//! Limits a run must stay within.

use clap::Args;
use std::io::{Seek, SeekFrom, Write};
use std::time::{Duration, Instant};

#[derive(Args, Clone)]
pub struct Resources {
    /// Worker threads (default: a quarter of the online processors)
    #[arg(long)]
    pub threads: Option<usize>,
    /// Memory budget, e.g. 2G; mapped files are not counted, the system can drop them at any time
    #[arg(long, value_parser = parse_size, default_value = "4G")]
    pub memory_limit: u64,
    /// After this time the rest of the file is coded with the fastest settings, e.g. 10m
    #[arg(long, value_parser = parse_duration)]
    pub max_runtime: Option<Duration>,
    /// Bytes written per second, e.g. 50M; also gives this process the lowest disk priority
    #[arg(long, value_parser = parse_rate)]
    pub io_limit: Option<u64>,
}

impl Resources {
    pub fn threads(&self) -> usize {
        let online = std::thread::available_parallelism().map_or(1, |n| n.get());
        self.threads.unwrap_or(online.div_ceil(4)).clamp(1, online)
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.max_runtime.map(|d| Instant::now() + d)
    }

    /// Wraps a writer so that it respects `--io-limit`.
    pub fn throttle<W>(&self, inner: W) -> Throttled<W> {
        if self.io_limit.is_some() {
            // ioprio_set(IOPRIO_WHO_PROCESS, self, class idle); failure only means normal priority.
            // SAFETY: plain system call without pointers, for the calling process only.
            unsafe { libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13) };
        }
        Throttled { inner, limit: self.io_limit, start: Instant::now(), written: 0 }
    }
}

pub struct Throttled<W> {
    inner: W,
    limit: Option<u64>,
    start: Instant,
    written: u64,
}

impl<W: Write> Write for Throttled<W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let Some(limit) = self.limit else { return self.inner.write(b) };
        // At most a tenth of a second's worth at once.
        let n = self.inner.write(&b[..b.len().min((limit / 10).max(1) as usize)])?;
        self.written += n as u64;
        let due = Duration::from_secs_f64(self.written as f64 / limit as f64);
        std::thread::sleep(due.saturating_sub(self.start.elapsed()));
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl<W: Seek> Seek for Throttled<W> {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(p)
    }
}

pub fn parse_size(s: &str) -> Result<u64, String> {
    let (num, mul) = match s.trim().to_ascii_uppercase().strip_suffix(['K', 'M', 'G']) {
        Some(n) => (
            n.to_string(),
            match s.trim().chars().last() {
                Some('k' | 'K') => 1 << 10,
                Some('m' | 'M') => 1 << 20,
                _ => 1 << 30,
            },
        ),
        None => (s.trim().to_string(), 1),
    };
    num.parse::<u64>().ok().and_then(|n| n.checked_mul(mul)).ok_or_else(|| format!("bad size: {s}"))
}

fn parse_rate(s: &str) -> Result<u64, String> {
    parse_size(s).and_then(|n| if n < 1024 { Err("less than 1K per second".into()) } else { Ok(n) })
}

pub fn parse_duration(s: &str) -> Result<Duration, String> {
    let (n, unit) = match s.trim().char_indices().last() {
        Some((i, 's')) => (&s.trim()[..i], 1),
        Some((i, 'm')) => (&s.trim()[..i], 60),
        Some((i, 'h')) => (&s.trim()[..i], 3600),
        _ => (s.trim(), 1),
    };
    n.parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(unit))
        .map(Duration::from_secs)
        .ok_or_else(|| format!("bad duration: {s}"))
}
