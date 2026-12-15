//! Scratch: a million small rows and twenty thousand long ones put into an empty store five ways, each made durable.
#[cfg(unix)]
fn main() {
    use std::time::Instant;
    use hardwood::{Db, Error};
    use hardwood_measure::lmdb::Env;
    let root = std::path::PathBuf::from(std::env::args().nth(1).expect("a directory"));
    for (what, rows, len) in [("small 110 B", 1_000_000u64, 110usize), ("long 20 KB", 20_000, 20_000)] {
        let value = |n: u64, into: &mut [u8]| {
            let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            for b in into.chunks_mut(8) {
                x ^= x << 13; x ^= x >> 7; x ^= x << 17;
                let l = b.len();
                b.copy_from_slice(&x.to_le_bytes()[..l]);
            }
        };
        let mut v = vec![0u8; len];
        for round in 0..3 {
            for shuffled in [false, true] {
                // An odd multiplier modulo a power of two is a permutation; keys are then not dense, which is alike on both.
                let key = |n: u64| if shuffled { (n.wrapping_mul(0x9E37_79B9_7F4A_7C15)).to_be_bytes() } else { n.to_be_bytes() };
                let order = if shuffled { "shuffled" } else { "sorted" };
                for way in ["lmdb one write", "lmdb 1000 a commit", "door one write", "door 1000 a commit", "door load"] {
                    if way == "door load" && shuffled { continue; }
                    let dir = root.join("db");
                    let _ = std::fs::remove_dir_all(&dir);
                    std::fs::create_dir_all(&dir).unwrap();
                    let batch = if way.contains("1000") { 1000 } else { rows };
                    let took;
                    if way.starts_with("lmdb") {
                        let env = Env::open(&dir).unwrap();
                        let began = Instant::now();
                        let mut n = 0;
                        while n < rows {
                            let mut w = env.write().unwrap();
                            for i in n..(n + batch).min(rows) { value(i, &mut v); w.put(env.rows(), &key(i), &v).unwrap(); }
                            w.commit().unwrap();
                            n += batch;
                        }
                        env.sync().unwrap();
                        took = began.elapsed();
                    } else {
                        let db = Db::open(&dir).unwrap();
                        let began = Instant::now();
                        if way == "door load" {
                            let mut l = db.load();
                            for i in 0..rows { value(i, &mut v); l.put(&key(i), &v).unwrap(); }
                            let l = l.seal().unwrap();
                            db.write(|tx| tx.plant(b"rows", &l)).unwrap();
                        } else {
                            let mut n = 0;
                            while n < rows {
                                db.write(|tx| -> Result<(), Error> {
                                    for i in n..(n + batch).min(rows) { value(i, &mut v); tx.put(b"rows", &key(i), &v)?; }
                                    Ok(())
                                }).unwrap();
                                n += batch;
                            }
                        }
                        db.wait_durable(db.committed()).unwrap();
                        took = began.elapsed();
                        let (count, _) = db.read(|s| s.count(b"rows")).unwrap();
                        assert_eq!(count, rows);
                    }
                    println!("{what}; {order}; {way}; round {round}; {:.2} s", took.as_secs_f64());
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(root.join("db"));
}
#[cfg(not(unix))]
fn main() {}
