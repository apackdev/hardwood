# Measuring tools, as they were on 2026-12-14

SCRATCH, never to merge: what the measurer ran on its own machine for the readings in `docs/track.md` from W41 on.
Kept on a branch so the work can be picked up; nothing here is held by a check.

- `ab-sides4.py <out.json> <binary>... -- <row:blocks:per-block>...`: any number of builds of
  `hardwood-measure paired-side`, loaded at once and timed by turns, with instructions and cycles a side
  (`rusage.py`). The rows used: `step:240:64 app:50:240 appended:20:240`. `AB_DIR` is where the sides' files go.
  A side that is LMDB alone (`x-lmdb` in the track) is the program built from `origin/scratch/lmdb-alone`.
- `read-ab2.py <out.json>`: each side against the one before it, by pair, by block and by whole blocks.
- `counted-read.py <log>`: write calls of the data file a commit, by side and by row, from the lines a counting
  side prints (`origin/scratch/trial-calls-counted-16k` has the door's counter; `count.c` is LMDB's, a library
  put before the system's `pwrite` and `pwritev` with `DYLD_INSERT_LIBRARIES`).
- `profile-rows.sh`, `profile-side.sh`: one side sampled in each row with `sample`.
- `tree2.py <sample> <frame> [min] [depth]`, `flat.py <sample> <root> [top]`: a sample's call tree under a frame
  with Rust's names read, and where the processor was under a root by function.
- `pw2.c`: what a write call costs on this file system by its length and by whether its pages are clean.
