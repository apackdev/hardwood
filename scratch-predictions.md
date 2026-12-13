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
