Written before the run, 2026-12-13. The measure with each store in passes of its own (measure/passes) against the
measure as master has it (b23f562, the two by turns commit by commit), and LMDB alone (the new measure with the door's
passes skipped), on one macos-latest runner in one run: old new alone alone new old. The door is master's, young pages in.

1. LMDB in the new turns is LMDB alone. Each of LMDB's six medians in each new turn is 0.7 to 1.4 of the mean of the
   two alone turns' for that row. Its reply appended to, made durable, is 18 to 30 s in the new and the alone turns.
2. LMDB in the old turns: its reply appended to made durable is no less than 0.9 of its new turns' mean. By how much
   more I do not say: beside the young door it has read 19.55, 80.24 and 20.86 s.
3. The door, nothing synced, new turns: step 1.6 to 2.1 ms, the app's reply 420 to 600 ms, the reply appended to 9 to
   12 s; each within 15% of the old turns' mean on this run.
4. The door, made durable, new turns: step 1.5 to 2.8 ms, the app's reply 0.75 to 0.95 s, the reply appended to 8.5 to
   12 s; none slower than the old turns' mean by more than a tenth, and up to 30% faster, its sync no longer carrying
   what LMDB just wrote.
5. The door of LMDB's, new turns: step nothing synced 1.0 to 1.3, the app's reply 2.3 to 3.6, the reply appended to
   2.8 to 3.6: speed.step-and-reply stays open on the same three rows. Made durable: step 0.15 to 0.5, the app's reply
   0.17 to 0.47, the reply appended to 0.3 to 0.65.
6. By pass (the scratch lines): in every row and for each store, the median of the pass that follows the other store's
   pass is 0.75 to 1.33 of the pass that follows its own. If the rest between passes does not do it, this is where it
   shows.
7. The door's checkpoints after the load: 0 to 3 over the rows, as on master; the rests take none.

READ, run 49065624935, 2026-12-13. The run was cut at its 120 minutes (my scratch workflow's timeout, which I did not
raise: a turn is 33 to 40 minutes, 30 of them the load), so three turns of six: old, new, alone. One of each.
  door / LMDB                 old               new               alone (LMDB)
  step, nothing synced        1.93 / 1.51 ms    1.21 / 1.60 ms    1.75 ms
  step, durable               2.02 / 6.01 ms    1.49 / 4.74 ms    7.83 ms
  app's reply, nothing synced 555.63 / 173.90   442.61 / 149.65   149.42 ms
  app's reply, durable        713 ms / 1.90 s   666 ms / 1.91 s   1.91 s
  appended, nothing synced    8.60 / 2.76 s     8.16 / 2.66 s     3.66 s
  appended, durable           9.56 / 19.38 s    9.24 / 17.10 s    20.45 s
1. LMDB new of alone: 0.91, 0.61, 1.00, 1.00, 0.73, 0.84. Five of six in 0.7 to 1.4; the step made durable under it
   (4.74 against 7.83 ms). Appended durable 17.10 s new (under the 18 by 0.9) and 20.45 alone. LMDB in passes is nowhere
   slower than LMDB alone: the claim holds, two of the ranges missed low.
2. HELD: old 19.38 s against new 17.10. On this run the measure by turns did not slow LMDB's durable reply beside the
   young door.
3. MISSED for the step: 1.21 ms where 1.6 to 2.1, 37% under the old turn's 1.93. No checkpoint fell in the step rows,
   so it is not the rest paying a checkpoint's sync. By pass the door's step is 1.40 then 1.04 ms and LMDB's 2.22 then
   1.10 (alone: 2.06 then 1.34): each store's first pass after the load is slow, and run by turns each step follows
   the other store's. App's reply 442.61 ms: in the range, 20% under old (missed the 15%). Appended 8.16 s: under the
   9 (so is old's 8.60), 5% under old.
4. Step 1.49 ms (a hair under the 1.5), 26% under old: held as no slower, up to 30% faster. App's 666 ms: under the
   0.75 (old 713 too), 7% under old. Appended 9.24 s: held, 3% under old.
5. Step nothing synced 0.76: MISSED, under LMDB's on this turn, where 1.0 to 1.3. But LMDB's row median mixes its slow
   first pass with its second: on the second half, 1.04 against 1.10, 0.95. App's 2.96 and appended 3.07 held. Durable
   0.31, 0.35, 0.54 held.
6. MISSED in the first row and on three passes of three replies. Door, the pass after LMDB's over the pass after its
   own: 1.34, 1.04, 0.99, 0.78, 1.02, 0.96. LMDB, the pass after the door's over the pass after its own: 0.50, 0.96,
   2.54, 0.56, 1.03, 0.95; alone, the same two passes with no door between: 0.65, 0.83, 1.16, 1.24, 0.91, 0.96. The
   first row is the load's cold start, in the alone turn too. The app's reply rows are medians of three and LMDB's
   move both ways (2.54 and 0.56): not read as the door's doing from one turn.
7. HELD: after the load, none in the four step and app rows, one in each appended row, one in the exemplar.

SECOND RUN. Written 2026-12-13 before it and after reading the first (49065624935, above: three turns). The measure
now runs the first row once whole and does not keep it. Turns: new alone old new, old being master's measure at
b23f562 as before. These are written having seen the first run's figures.

A. With the first row warmed, each store's two passes of the step with nothing synced are 0.8 to 1.25 of each other:
   both stores in both new turns, and LMDB's in the alone turn. In the first run they were 0.50 (LMDB), 1.34 (door) and
   0.65 (LMDB alone).
B. The step, nothing synced, new turns: the door 1.0 to 1.3 ms, LMDB 1.0 to 1.5 ms, the door 0.8 to 1.15 of LMDB's. I
   do not say which side of 1.0. Old turn: the door 1.7 to 2.1 ms, 1.1 to 1.35 of LMDB's.
C. The replies, nothing synced, new turns: the app's 400 to 520 ms on the door, 2.6 to 3.4 of LMDB's; appended to 7.5
   to 9 s, 2.8 to 3.4.
D. Made durable, new turns: the step 1.3 to 1.8 ms, 0.2 to 0.4 of LMDB's; the app's reply 600 to 760 ms, 0.3 to 0.45;
   appended to 8.5 to 10.5 s, 0.42 to 0.62.
E. LMDB in each new turn is 0.7 to 1.3 of the alone turn's in every row but the step made durable, where 0.55 to 1.4.
F. By pass, the four reply rows of the two new turns, eight in all: LMDB's pass after the door's is 0.6 to 1.7 of its
   pass after its own in seven or more. In the first run: 2.54, 0.56, 1.03, 0.95, and alone 1.16, 1.24, 0.91, 0.96. If
   two or more of the eight are outside and on one side, the door's pass slows or speeds LMDB's after it and the rest
   between passes is not enough.
G. Checkpoints after the load, new turns: none in the step and app rows, 0 to 2 in each appended row.
