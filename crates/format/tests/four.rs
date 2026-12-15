//! How many times the hash's compression function runs over bytes of many chunks, counted (`docs/track.md`, W49).
//! The count is the program's, every thread's together, so this is one test alone in its program, and a build with
//! checks, which is the build that keeps the count.

#![cfg(debug_assertions)]

use hardwood_format::hash::{Blake3, CHUNK, blocks_compressed, passes};

/// What `work` asks of the compression function: the blocks it is given, and the times it runs.
fn asked(work: impl FnOnce()) -> (usize, usize) {
    let before = (blocks_compressed(), passes());
    work();
    (blocks_compressed() - before.0, passes() - before.1)
}

/// Whole chunks with more after them are compressed four to a run of the function, a block of each at once: sixteen
/// runs for four chunks where sixty-four. What joins two subtrees, and the last chunk, which may be the root, are a
/// block a run as before. The blocks compressed are as many as they were.
#[test]
fn whole_chunks_with_more_after_them_are_compressed_four_to_a_run() {
    for fours in [1, 4, 16] {
        let chunks = 4 * fours;
        let (blocks, runs) = asked(|| _ = Blake3::of(&vec![7; chunks * CHUNK + 1]));
        // The last chunk's one block, and a join for each chunk before it: there is one join fewer than chunks.
        let alone = 1 + chunks;
        assert_eq!(blocks, 16 * chunks + alone, "{chunks} chunks and a byte: sixteen blocks a chunk and {alone} more");
        assert_eq!(runs, 16 * fours + alone, "{chunks} chunks and a byte: sixteen runs for each four and {alone} more");
    }
    // Four chunks and no more are not: the fourth may be the root's, and is not closed until more comes.
    let (blocks, runs) = asked(|| _ = Blake3::of(&vec![7; 4 * CHUNK]));
    assert_eq!((blocks, runs), (16 * 4 + 3, 16 * 4 + 3), "four chunks and nothing after them");
    // Bytes that begin within a chunk go four to a run from the first chunk that begins in them.
    let (blocks, runs) = asked(|| {
        let mut hash = Blake3::new();
        hash.update(&[7; 100]);
        hash.update(&vec![7; 5 * CHUNK]);
        _ = hash.finish();
    });
    // Six chunks, the last of 100 bytes in two blocks, and five joins: the first chunk alone, then four, then the last.
    assert_eq!((blocks, runs), (16 * 5 + 2 + 5, 16 + 16 + 2 + 5), "a chunk begun, then five chunks");
}
