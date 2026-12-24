use std::time::{Duration, Instant};

const SHARED_MACHINE: u32 = 4;

pub fn best(runs: usize, mut run: impl FnMut()) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..runs {
        let clock = Instant::now();
        run();
        best = best.min(clock.elapsed());
    }
    best
}

pub fn is_within(name: &str, took: Duration, limit: Duration) -> bool {
    let is_shared = std::env::var_os("CI").is_some();
    let limit = limit * if is_shared { SHARED_MACHINE } else { 1 };
    println!("speed: {name} {took:.2?} (limit {limit:.0?})");
    took <= limit
}
