//! Test-only fuzzing on stable (no cargo-fuzz here): seeded mutations of sample inputs, every
//! panic caught, shrunk and printed as a byte string. `FUZZ_SECS=600` turns a quick run
//! (`FUZZ_ITERS`, default 3000) into a timed one; `FUZZ_SLOW=1` also flags inputs that take over 2 s.
//! (`prop` always runs the case count it is given.)

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    pub fn f32_in(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() % 1_000_001) as f32 / 1_000_000.0 * (hi - lo)
    }
    /// Mostly ordinary, sometimes extreme.
    pub fn wild_f32(&mut self) -> f32 {
        const ODD: [f32; 10] = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            f32::MAX,
            f32::MIN,
            1e-30,
            1e9,
            f32::INFINITY,
            f32::NAN,
        ];
        match self.below(10) {
            0 => ODD[self.below(ODD.len())],
            1..=3 => self.f32_in(-1e5, 1e5),
            _ => self.f32_in(-3000.0, 3000.0),
        }
    }
    pub fn wild_i32(&mut self) -> i32 {
        const ODD: [i32; 7] = [0, 1, -1, i32::MAX, i32::MIN, 65535, -65536];
        match self.below(6) {
            0 => ODD[self.below(ODD.len())],
            _ => self.below(8000) as i32 - 4000,
        }
    }
    pub fn wild_u32(&mut self) -> u32 {
        const ODD: [u32; 6] = [0, 1, 2, u32::MAX, u32::MAX / 2, 65536];
        match self.below(6) {
            0 => ODD[self.below(ODD.len())],
            _ => self.below(8000) as u32,
        }
    }
}

const NUMS: [&[u8]; 9] = [
    b"\0\0\0\0",
    b"\0\0\0\x01",
    b"\xff\xff\xff\xff",
    b"\x7f\xff\xff\xff",
    b"\x80\0\0\0",
    b"\0\0\0\x08",
    b"\0\0\0\x10",
    b"\xff\xff\xff\xff\xff\xff\xff\xff",
    b"\0\0\0\0\0\0\0\x01",
];
const TEXT: [&str; 18] = [
    "\u{202e}",
    "مرحبا",
    "\u{0}",
    "\"",
    "'",
    "[",
    "]]",
    "{",
    "}",
    "\n",
    "#",
    "=",
    "\\u{FFFF}",
    "9999999999999999999999",
    "-1",
    "1e400",
    "\u{1F600}",
    "𝕏\u{0301}\u{0301}",
];

pub fn mutate(rng: &mut Rng, seed: &[u8], dict: &[&[u8]]) -> Vec<u8> {
    let mut v = seed.to_vec();
    for _ in 0..1 + rng.below(6) {
        let n = v.len();
        match rng.below(9) {
            0 if n > 0 => {
                let i = rng.below(n);
                v[i] ^= 1 << rng.below(8);
            }
            1 if n > 0 => {
                let i = rng.below(n);
                v[i] = rng.next() as u8;
            }
            2 => {
                let i = rng.below(n + 1);
                let k = rng.below(16);
                let bytes: Vec<u8> = (0..k).map(|_| rng.next() as u8).collect();
                v.splice(i..i, bytes);
            }
            3 if n > 0 => {
                let a = rng.below(n);
                let b = (a + 1 + rng.below(64)).min(n);
                v.drain(a..b);
            }
            4 if n > 0 => {
                let a = rng.below(n);
                let b = (a + 1 + rng.below(256)).min(n);
                let chunk = v[a..b].to_vec();
                let i = rng.below(v.len() + 1);
                for _ in 0..1 + rng.below(4) {
                    v.splice(i..i, chunk.iter().copied());
                }
            }
            5 => {
                let t = NUMS[rng.below(NUMS.len())];
                if n >= t.len() {
                    let i = rng.below(n - t.len() + 1);
                    v[i..i + t.len()].copy_from_slice(t);
                }
            }
            6 => {
                let t = TEXT[rng.below(TEXT.len())].as_bytes();
                let i = rng.below(n + 1);
                v.splice(i..i, t.iter().copied());
            }
            7 if !dict.is_empty() => {
                let t = dict[rng.below(dict.len())];
                let i = rng.below(n + 1);
                v.splice(i..i, t.iter().copied());
            }
            8 if n > 0 => v.truncate(rng.below(n)),
            _ => {}
        }
    }
    v.truncate(1 << 20);
    v
}

fn slow_check() -> bool {
    std::env::var_os("FUZZ_SLOW").is_some()
}

fn fails(f: &dyn Fn(&[u8]), input: &[u8]) -> Option<String> {
    let t = Instant::now();
    match catch_unwind(AssertUnwindSafe(|| f(input))) {
        Err(e) => Some(
            e.downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "panic".into()),
        ),
        // opt-in: a loaded machine must not fail a run (`FUZZ_SLOW=1` flags inputs over 2 s)
        Ok(()) if slow_check() && t.elapsed() > Duration::from_secs(2) => {
            Some(format!("slow: {:?}", t.elapsed()))
        }
        Ok(()) => None,
    }
}

/// Greedy shrink: drop chunks while it still fails.
fn shrink(f: &dyn Fn(&[u8]), mut v: Vec<u8>) -> Vec<u8> {
    let mut chunk = v.len() / 2;
    while chunk > 0 {
        let mut i = 0;
        while i + chunk <= v.len() {
            let mut w = v.clone();
            w.drain(i..i + chunk);
            if fails(f, &w).is_some() {
                v = w;
            } else {
                i += chunk;
            }
        }
        chunk /= 2;
    }
    v
}

thread_local!(static FUZZING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// The caught panics of a run would flood the output: silenced on fuzzing threads only (one
/// hook for the process, installed once: taking and restoring it per test races).
fn quiet() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !FUZZING.with(|f| f.get()) {
                default(info);
            }
        }));
    });
    FUZZING.with(|f| f.set(true));
}

fn budget() -> (u64, Option<Duration>) {
    let secs = std::env::var("FUZZ_SECS").ok().and_then(|s| s.parse().ok());
    let iters = std::env::var("FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3000);
    (
        if secs.is_some() { u64::MAX } else { iters },
        secs.map(Duration::from_secs),
    )
}

/// Fuzzes `f` from `seeds`; panics with the shrunk failing input.
pub fn fuzz(name: &str, seeds: &[&[u8]], dict: &[&[u8]], f: impl Fn(&[u8])) {
    let (iters, time) = budget();
    let start = Instant::now();
    quiet();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ name.len() as u64);
    let mut pool: Vec<Vec<u8>> = seeds.iter().map(|s| s.to_vec()).collect();
    pool.push(Vec::new());
    let mut found = None;
    for i in 0..iters {
        if time.is_some_and(|t| start.elapsed() > t) {
            break;
        }
        let base = &pool[rng.below(pool.len())];
        let input = mutate(&mut rng, base, dict);
        if let Some(why) = fails(&f, &input) {
            found = Some((why, input));
            break;
        }
        // keep some mutants so mutations stack
        if i % 7 == 0 && pool.len() < 256 && input.len() < 64 << 10 {
            pool.push(input);
        }
    }
    let found = found.map(|(why, input)| (why, shrink(&f, input)));
    if let Some((why, input)) = found {
        let msg = format!(
            "{name}: {why}\ninput ({} bytes): b\"{}\"",
            input.len(),
            input.escape_ascii()
        );
        FUZZING.with(|f| f.set(false));
        panic!("{msg}");
    }
}

/// Property loop: `f(rng)` must not panic; returns the failing case index and message.
pub fn prop(name: &str, cases: u64, f: impl Fn(&mut Rng)) {
    let (_, time) = budget();
    let n = if time.is_some() { u64::MAX } else { cases };
    let start = Instant::now();
    quiet();
    for case in 0..n {
        if time.is_some_and(|t| start.elapsed() > t) {
            break;
        }
        let seed = 0xA5A5_0000 + case;
        let r = catch_unwind(AssertUnwindSafe(|| f(&mut Rng(seed))));
        if let Err(e) = r {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            FUZZING.with(|f| f.set(false));
            panic!("{name}: seed Rng({seed:#x}) failed: {msg}");
        }
    }
}
