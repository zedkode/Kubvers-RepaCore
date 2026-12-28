use indicatif::{ProgressBar, ProgressStyle};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Terminal progress line; silent when stderr is not a terminal.
pub struct Progress {
    bar: ProgressBar,
    last: Mutex<Instant>,
}

impl Progress {
    pub fn new(total: u64) -> Self {
        let bar = ProgressBar::new(total);
        if let Ok(style) = ProgressStyle::with_template(
            "{percent:>3}% {bar:24} {decimal_bytes}/{decimal_total_bytes} {decimal_bytes_per_sec} {elapsed}<{eta} {msg}",
        ) {
            bar.set_style(style);
        }
        bar.enable_steady_tick(Duration::from_millis(500));
        Self { bar, last: Mutex::new(Instant::now()) }
    }

    pub fn message(&self, m: &'static str) {
        self.bar.set_message(m);
    }

    /// `stored` is the size of the archive so far, 0 when unknown.
    pub fn show(&self, done: u64, stored: u64, algorithm: &str, duplicate: u64, unique: u64) {
        // Whoever comes while another thread draws has nothing newer to show.
        let Ok(mut last) = self.last.try_lock() else { return };
        if last.elapsed() < Duration::from_millis(150) {
            return;
        }
        *last = Instant::now();
        self.bar.set_position(done);
        let ratio = if stored > 0 { format!("ratio {:.3} ", done as f64 / stored as f64) } else { String::new() };
        let blocks = if unique > 0 { format!("dup {duplicate} uniq {unique} ") } else { String::new() };
        self.bar.set_message(format!("{algorithm} {ratio}{blocks}RAM {} MB", rss_mb()));
    }

    pub fn finish(&self) {
        self.bar.finish_and_clear();
    }
}

fn rss_mb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages: u64 = status.split(' ').nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
    pages * 4096 / 1_000_000
}
