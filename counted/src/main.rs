//! Scratch: run `any_files` over seeds and say which panic, each message once.
use hardwood_checks::Drawn;
use hardwood_checks::files::any_files;
use std::collections::BTreeMap;
use std::panic;
use std::alloc::{GlobalAlloc, Layout as Room, System};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ONE: AtomicUsize = AtomicUsize::new(0);
static SEED: AtomicU64 = AtomicU64::new(0);
// SAFETY: scratch, the system's with a count beside it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, room: Room) -> *mut u8 {
        let live = LIVE.fetch_add(room.size(), Relaxed) + room.size();
        PEAK.fetch_max(live, Relaxed);
        ONE.fetch_max(room.size(), Relaxed);
        if live > 600 << 20 {
            LIVE.store(0, Relaxed);
            eprintln!("seed {} has {live} bytes, asking {}", SEED.load(Relaxed), room.size());
            eprintln!("{}", std::backtrace::Backtrace::force_capture());
            std::process::abort();
        }
        unsafe { System.alloc(room) }
    }
    unsafe fn dealloc(&self, at: *mut u8, room: Room) {
        LIVE.fetch_sub(room.size(), Relaxed);
        unsafe { System.dealloc(at, room) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;
fn main() {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<u64>().unwrap());
    let (from, to) = (args.next().unwrap(), args.next().unwrap());
    let at = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let keep = at.clone();
    panic::set_hook(Box::new(move |info| {
        let mut first = keep.lock().unwrap();
        if first.is_empty() {
            *first = format!("{info}").replace('\n', " ").chars().take(260).collect();
        }
    }));
    let mut seen: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let began = std::time::Instant::now();
    let mut slowest = (std::time::Duration::ZERO, 0);
    any_files(&[0]);
    let (mut most, mut widest) = ((0, 0), (0, 0));
    for seed in from..to {
        SEED.store(seed, Relaxed);
        let before = LIVE.load(Relaxed);
        PEAK.store(before, Relaxed);
        ONE.store(0, Relaxed);
        let mut drawn = Drawn::new(seed);
        let sealed = !drawn.once_in(8);
        let mut bytes = vec![drawn.below(3) as u8 | u8::from(!sealed) << 2];
        for _ in 0..[1, 1, 2, 3, 8][drawn.below(5) as usize] {
            let after = u8::from(drawn.once_in(10)) << 3;
            bytes.push(drawn.below(8) as u8 | after);
            bytes.extend((0..5).map(|_| drawn.number() as u8));
        }
        if to - from == 1 { eprintln!("{bytes:?}"); }
        at.lock().unwrap().clear();
        let one = std::time::Instant::now();
        if panic::catch_unwind(|| any_files(&bytes)).is_err() {
            let why = at.lock().unwrap().clone();
            let key = why.split("left:").next().unwrap().to_string();
            if !seen.contains_key(&key) {
                println!("{seed}: {key}");
            }
            let e = seen.entry(key).or_insert((seed, 0));
            e.1 += 1;
        }
        most = most.max((PEAK.load(Relaxed).saturating_sub(before), seed));
        widest = widest.max((ONE.load(Relaxed), seed));
        if one.elapsed() > slowest.0 {
            slowest = (one.elapsed(), seed);
        }
    }
    println!("{} seeds in {:?}; slowest {:?}; most {most:?}; widest {widest:?}", to - from, began.elapsed(), slowest);
    for (why, (seed, n)) in seen {
        println!("{n:6} first {seed}: {why}");
    }
}
