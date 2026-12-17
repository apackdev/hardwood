//! Scratch: run `any_files` over seeds and say which panic, each message once.
use hardwood_checks::Drawn;
use hardwood_checks::files::any_files;
use std::collections::BTreeMap;
use std::panic;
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
    for seed in from..to {
        let mut drawn = Drawn::new(seed);
        let sealed = !drawn.once_in(8);
        let mut bytes = vec![drawn.below(3) as u8 | u8::from(!sealed) << 2];
        for _ in 0..[1, 1, 2, 3, 8][drawn.below(5) as usize] {
            let after = u8::from(drawn.once_in(10)) << 3;
            bytes.push(drawn.below(8) as u8 | after);
            bytes.extend((0..5).map(|_| drawn.number() as u8));
        }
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
        if one.elapsed() > slowest.0 {
            slowest = (one.elapsed(), seed);
        }
    }
    println!("{} seeds in {:?}; slowest {:?}", to - from, began.elapsed(), slowest);
    for (why, (seed, n)) in seen {
        println!("{n:6} first {seed}: {why}");
    }
}
