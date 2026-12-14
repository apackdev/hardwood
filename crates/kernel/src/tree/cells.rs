//! Keys searched where a page has them: a leaf's cells, or a branch's entries, each key the page's prefix, what the cell
//! holds of it and, for a long one, its rest. A read searches a page of the store this way, and a write a leaf it holds
//! as its page's bytes, so a key is found by the one function in both (W5; R8 moves the read's walks onto it).

use core::cmp::Ordering;

use hardwood_format::Malformed;
use hardwood_format::leaf::{Leaf, Part, Spill};

/// Of `len` keys in order, where the one `order` is told of is ordered against `key`, where `key` is, or where it would
/// go: as `binary_search` gives it. Each look halves what is left, so it ends.
pub(super) fn search<E>(
    len: usize,
    mut order: impl FnMut(usize) -> Result<Ordering, E>,
) -> Result<Result<usize, usize>, E> {
    let (mut low, mut high) = (0, len);
    while low < high {
        let middle = low + (high - low) / 2;
        match order(middle)? {
            Ordering::Less => low = middle + 1,
            Ordering::Greater => high = middle,
            Ordering::Equal => return Ok(Ok(middle)),
        }
    }
    Ok(Err(low))
}

/// [`search`] for a key that none of the first `from` keys is at or past: where it is, or where it would go. It
/// looks at the key at `from`, then two on, then four on from there, and halves what is left once it is past the
/// key: one that is a few keys on is found in a few looks, the key at `from` in one, and none in more than twice
/// what [`search`] takes.
pub(super) fn search_from<E>(
    len: usize,
    from: usize,
    mut order: impl FnMut(usize) -> Result<Ordering, E>,
) -> Result<Result<usize, usize>, E> {
    let (mut low, mut high, mut step) = (from, len, 1);
    while low + step <= len {
        let at = low + step - 1;
        match order(at)? {
            Ordering::Less => {
                low = at + 1;
                step *= 2;
            }
            Ordering::Greater => {
                high = at;
                break;
            }
            Ordering::Equal => return Ok(Ok(at)),
        }
    }
    while low < high {
        let middle = low + (high - low) / 2;
        match order(middle)? {
            Ordering::Less => low = middle + 1,
            Ordering::Greater => high = middle,
            Ordering::Equal => return Ok(Ok(middle)),
        }
    }
    Ok(Err(low))
}

/// Of `len` keys in order, how many come before a key, or before it or at it with `or_at`: each is ordered against
/// that key by `order`. It is where the key would go among them, searched for as [`search`] does.
pub(super) fn below<E>(
    len: usize,
    or_at: bool,
    mut order: impl FnMut(usize) -> Result<Ordering, E>,
) -> Result<usize, E> {
    let found = search(len, |nth| {
        Ok(match order(nth)? {
            Ordering::Equal if or_at => Ordering::Less,
            Ordering::Equal => Ordering::Greater,
            order => order,
        })
    })?;
    Ok(found.unwrap_or_else(|at| at))
}

/// How many of `keys` come first and are `before` something, where those that are lie together at the front, as keys
/// in order before a separator do. It looks one key on, then two more, then four, and halves what is left: a few
/// keys before it of many cost a few looks, and many cost no more than twice a search of them all.
pub(super) fn run_before<K, E>(keys: &[K], mut before: impl FnMut(&K) -> Result<bool, E>) -> Result<usize, E> {
    let (mut low, mut step) = (0, 1);
    while low + step <= keys.len() && before(&keys[low + step - 1])? {
        low += step;
        step *= 2;
    }
    let mut high = (low + step - 1).min(keys.len());
    while low < high {
        let middle = low + (high - low) / 2;
        if before(&keys[middle])? {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    Ok(low)
}

/// The first eight bytes of `bytes` as a number, with zeros where it ends before eight: the numbers of two runs of
/// bytes are ordered as the runs are wherever the numbers differ, and where they are one number only all the bytes
/// tell the two apart (W41). Nothing is called to make it: a run shorter than eight is read as its first four
/// bytes and its last four, which lie over one another, or as its first byte, its middle one and its last.
pub(super) fn head(bytes: &[u8]) -> u64 {
    let len = bytes.len();
    if let Some(eight) = bytes.first_chunk::<8>() {
        u64::from_be_bytes(*eight)
    } else if let (Some(first), Some(last)) = (bytes.first_chunk::<4>(), bytes.last_chunk::<4>()) {
        u64::from(u32::from_be_bytes(*first)) << 32 | u64::from(u32::from_be_bytes(*last)) << (8 * (8 - len))
    } else if let (Some(first), Some(last)) = (bytes.first(), bytes.last()) {
        let at = |nth: usize| 56 - 8 * nth;
        u64::from(*first) << 56 | u64::from(bytes[len / 2]) << at(len / 2) | u64::from(*last) << at(len - 1)
    } else {
        0
    }
}

/// How two runs of bytes of one length are ordered, as their bytes are, with nothing called for the first
/// thirty-two of them: eight at a time as numbers, the first two that differ deciding, and what is left under eight
/// as [`head`] makes a number of it. A key is told from a key of its page within a few bytes past the page's
/// prefix, and a call to the library to find that out waits longer than the compare does (W42). Past thirty-two
/// bytes alike the rest is the library's, which is quicker over a long run.
///
/// It is where each look is, and not a call: a release build has no pass that would put it there (W40's first miss
/// again, read in W42's profile, where it was 4.8 parts in 100 of a reply appended to by itself).
#[inline(always)]
pub(super) fn order_alike(one: &[u8], other: &[u8]) -> Ordering {
    debug_assert_eq!(one.len(), other.len(), "the two are of one length");
    let (mut one, mut other) = (one, other);
    for _ in 0..4 {
        let (Some((first, rest)), Some((second, left))) =
            (one.split_first_chunk::<8>(), other.split_first_chunk::<8>())
        else {
            return head(one).cmp(&head(other));
        };
        let (first, second) = (u64::from_be_bytes(*first), u64::from_be_bytes(*second));
        if first != second {
            return first.cmp(&second);
        }
        (one, other) = (rest, left);
    }
    one.cmp(other)
}

/// A key searched for, set against the prefix every key of a page begins with: once for the page, whatever number
/// of its keys the search then looks at (W40).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Past<'k> {
    /// The key begins with the prefix, and this is what is left of it: each key of the page is ordered against the
    /// key by what its cell holds past the prefix against this.
    Rest(&'k [u8]),
    /// The key does not begin with the prefix, so every key of the page is ordered against it alike: before it, or
    /// after it.
    Every(Ordering),
}

/// `key` set against a page's `prefix`, which `ordered` counts: what [`order_past`] orders each key of the page by.
pub(super) fn past<'k>(prefix: &[u8], key: &'k [u8], ordered: &mut u64) -> Past<'k> {
    *ordered += 1;
    let common = prefix.len().min(key.len());
    match order_alike(&prefix[..common], &key[..common]) {
        // The key is the beginning of the prefix and no more: every key of the page goes on past it.
        Ordering::Equal if key.len() < prefix.len() => Past::Every(Ordering::Greater),
        Ordering::Equal => Past::Rest(&key[prefix.len()..]),
        order => Past::Every(order),
    }
}

/// How a key as a page has it, after the page's prefix, is ordered against the key `past` was made of
/// ([`past`]). Its rest, if it goes on elsewhere, is asked of `rest` only if all before it is the key's.
pub(super) fn order_past<E, R: AsRef<[u8]>>(
    past: &Past<'_>,
    part: &Part<'_>,
    rest: impl FnOnce(&Spill) -> Result<R, E>,
) -> Result<Ordering, E> {
    let left = match past {
        Past::Rest(left) => *left,
        Past::Every(order) => return Ok(*order),
    };
    let held = part.here;
    let common = held.len().min(left.len());
    let left = match order_alike(&held[..common], &left[..common]) {
        Ordering::Equal if left.len() < held.len() => return Ok(Ordering::Greater),
        Ordering::Equal => &left[held.len()..],
        order => return Ok(order),
    };
    match &part.rest {
        None if left.is_empty() => Ok(Ordering::Equal),
        None => Ok(Ordering::Less),
        Some(spill) => Ok(rest(spill)?.as_ref().cmp(left)),
    }
}

/// Where `key` is among a leaf's cells, or where it would go, a long key's rest asked of `rest`.
pub(super) fn find<E: From<Malformed>, R: AsRef<[u8]>>(
    leaf: &Leaf<'_>,
    key: &[u8],
    mut rest: impl FnMut(&Spill) -> Result<R, E>,
    ordered: &mut u64,
) -> Result<Result<usize, usize>, E> {
    let past = past(leaf.prefix(), key, ordered);
    search(leaf.len(), |nth| order_past(&past, &leaf.key(nth)?, &mut rest))
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use core::cmp::Ordering;

    use hardwood_format::PageNumber;
    use hardwood_format::leaf::{Part, Spill};

    use super::{Past, head, order_alike, order_past, past, run_before, search_from};

    /// Two runs of bytes of one length are ordered as their bytes are: every pair of runs of up to four bytes of
    /// three values, and runs of every length up to forty-four alike but for one byte, at every place it can be,
    /// more or less by one or by the greatest a byte can be, and alike altogether.
    #[test]
    fn two_runs_of_one_length_are_ordered_as_their_bytes_are() {
        let mut ordered = 0_u64;
        for len in 0..=4_u32 {
            let runs: Vec<Vec<u8>> = (0..3_u32.pow(len))
                .map(|digits| (0..len).map(|at| [0, 0x7f, 0xff][(digits / 3_u32.pow(at) % 3) as usize]).collect())
                .collect();
            for one in &runs {
                for other in &runs {
                    assert_eq!(order_alike(one, other), one.cmp(other), "{one:?} against {other:?}");
                    ordered += 1;
                }
            }
        }
        for len in 0..=44_usize {
            let one: Vec<u8> = (0..len).map(|at| 0x40 + (at % 7) as u8).collect();
            assert_eq!(order_alike(&one, &one), Ordering::Equal, "{len} bytes alike");
            for at in 0..len {
                for by in [1, 0x3f, 0xbf] {
                    let mut other = one.clone();
                    other[at] = other[at].wrapping_add(by);
                    // What follows the byte that differs is the other way about, and decides nothing.
                    other[at + 1..].iter_mut().for_each(|byte| *byte = if by == 0xbf { 0 } else { 0xff });
                    assert_eq!(order_alike(&one, &other), one.cmp(&other), "{len} bytes, at {at}, by {by}");
                    assert_eq!(order_alike(&other, &one), other.cmp(&one), "{len} bytes, at {at}, by {by}");
                    ordered += 2;
                }
            }
        }
        assert!(ordered > 13_000, "{ordered}");
    }

    /// Two runs of bytes whose numbers differ are ordered as the numbers are, and two with one number begin alike
    /// for eight bytes or end before eight with nothing but zeros between them: every run of up to ten bytes of a
    /// zero and a one, and some with the greatest byte, each against each.
    #[test]
    fn the_number_of_a_run_of_bytes_orders_it_wherever_two_numbers_differ() {
        let mut runs: Vec<Vec<u8>> = Vec::from([Vec::new()]);
        for len in 1..=10_u32 {
            for bits in 0..(1_u32 << len) {
                runs.push((0..len).map(|at| (bits >> at & 1) as u8).collect());
            }
        }
        for len in 0..=9 {
            runs.push(vec![0xff; len]);
            runs.push([vec![0; len], vec![0xff]].concat());
        }
        let (mut told, mut alike) = (0_u64, 0_u64);
        for one in &runs {
            for other in &runs {
                match head(one).cmp(&head(other)) {
                    Ordering::Equal => {
                        let zeros = |run: &[u8]| run.iter().rev().skip_while(|byte| **byte == 0).count().min(8);
                        let begins = |run: &Vec<u8>| run[..zeros(&run[..run.len().min(8)])].to_vec();
                        assert_eq!(begins(one), begins(other), "{one:?} and {other:?}");
                        alike += 1;
                    }
                    order => {
                        assert_eq!(one.cmp(other), order, "{one:?} against {other:?}");
                        told += 1;
                    }
                }
            }
        }
        assert_eq!(head(b"\x01\x02\x03\x04\x05\x06\x07\x08\x09"), 0x0102_0304_0506_0708);
        assert_eq!(head(b"\x01\x02"), 0x0102_0000_0000_0000);
        assert!(told > 3_000_000 && alike > 10_000, "{told} told apart and {alike} not");
    }

    /// A key of a page, its prefix, what its cell holds and its rest elsewhere, is ordered against a key searched for
    /// as the bytes of the three one after another are, whether the prefix was set against the key once for many
    /// keys of the page or for each: every prefix, cell and rest of up to two bytes of two values, against every
    /// key of up to five. The key is ordered against the prefix once, and the rest is asked for only where all
    /// before it is the key's.
    #[test]
    fn a_key_set_against_a_prefix_once_orders_each_key_of_the_page_as_its_bytes_do() {
        let mut strings: Vec<Vec<u8>> = Vec::from([Vec::new()]);
        for len in 1..=5_u32 {
            for bits in 0..(1_u32 << len) {
                strings.push((0..len).map(|at| if bits >> at & 1 == 0 { b'a' } else { b'b' }).collect());
            }
        }
        let short: Vec<&Vec<u8>> = strings.iter().filter(|bytes| bytes.len() <= 2).collect();
        let spill = Spill { page: PageNumber::new(9).expect("a page"), len: 1, hash: [0; 16], head: false };
        let mut checked = 0_u64;
        for prefix in &short {
            for key in &strings {
                let mut ordered = 0;
                let set = past(prefix, key, &mut ordered);
                assert_eq!(ordered, 1, "counted once");
                match set {
                    Past::Rest(left) => assert_eq!([prefix.as_slice(), left].concat(), **key),
                    Past::Every(_) => assert!(!key.starts_with(prefix)),
                }
                for here in &short {
                    for rest in &short {
                        let part = Part { here, rest: (!rest.is_empty()).then_some(spill) };
                        let whole = [prefix.as_slice(), here.as_slice(), rest.as_slice()].concat();
                        let mut asked = false;
                        let order = order_past(&set, &part, |_| {
                            asked = true;
                            Ok::<_, ()>(rest.as_slice())
                        });
                        assert_eq!(order, Ok(whole.cmp(key)), "{prefix:?} {here:?} {rest:?} against {key:?}");
                        let before = [prefix.as_slice(), here.as_slice()].concat();
                        let is_the_key_s = key.starts_with(&before);
                        assert_eq!(asked, !rest.is_empty() && is_the_key_s, "{prefix:?} {here:?} against {key:?}");
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 7 * 63 * 7 * 7);
        // A rest that is refused is the answer.
        let part = Part { here: b"a", rest: Some(spill) };
        assert_eq!(order_past(&past(b"", b"ab", &mut 0), &part, |_| Err::<&[u8], _>("refused")), Err("refused"));
        assert_eq!(order_past(&Past::Every(Ordering::Less), &part, |_| Err::<&[u8], _>("refused")), Ok(Ordering::Less));
    }

    /// Of every number of keys up to three hundred, with every number of them before: the run is as many as are
    /// before, and it is found in no more looks than twice the bits of that many and one, so that one key before
    /// of three hundred costs three looks and not nine, and all three hundred cost seventeen and not three hundred.
    #[test]
    fn a_run_of_keys_is_found_in_looks_that_grow_with_its_bits() {
        for len in 0..=300_usize {
            let keys: Vec<usize> = (0..len).collect();
            for run in 0..=len {
                let mut looks = 0;
                let found = run_before(&keys, |key| {
                    looks += 1;
                    Ok::<bool, ()>(*key < run)
                });
                let most = 2 * (usize::BITS - (run + 1).leading_zeros()) + 1;
                assert_eq!(found, Ok(run), "{run} of {len}");
                assert!(looks <= most, "{run} of {len}: {looks} looks, more than {most}");
            }
        }
        // A look that is refused is the answer, from the first key looked at and from one of the halving.
        assert_eq!(run_before(&[1, 2, 3], |_| Err::<bool, _>("refused")), Err("refused"));
        let refused = run_before(&[1, 2, 3, 4, 5, 6, 7], |key| if *key == 5 { Err("refused") } else { Ok(*key < 6) });
        assert_eq!(refused, Err("refused"));
    }

    /// Of every number of keys up to a hundred and fifty, the even numbers, searched from every place for every
    /// number that none of the keys before that place is at or past, those that are keys and those between: the
    /// answer is a search's of them all, and it is found in no more looks than twice the bits of how far on it
    /// is and one, so that the key at the place searched from, and one that would go there, cost one look.
    #[test]
    fn a_search_from_a_place_answers_as_a_search_and_looks_as_far_on_as_the_key_is() {
        for len in 0..=150_usize {
            let keys: Vec<usize> = (0..len).map(|nth| 2 * nth).collect();
            for from in 0..=len {
                // The least key none before `from` is at or past: one past the key before it.
                for key in (2 * from).saturating_sub(1)..=2 * len + 1 {
                    let mut looks = 0;
                    let found = search_from(len, from, |at| {
                        looks += 1;
                        Ok::<_, ()>(keys[at].cmp(&key))
                    });
                    let whole = keys.binary_search(&key);
                    assert_eq!(found, Ok(whole), "{key} of {len} from {from}");
                    let on = whole.unwrap_or_else(|at| at) - from;
                    let most = 2 * (usize::BITS - (on + 1).leading_zeros()) + 1;
                    assert!(looks <= most, "{key} of {len} from {from}: {looks} looks, {on} on, more than {most}");
                    assert!(on > 0 || looks <= 1, "{key} of {len} from {from}: {looks} looks for the place itself");
                }
            }
        }
        // A key the looks on land at is found by them, the last key of all too: at the place, two on, six on,
        // fourteen on, in one look, two, three, four.
        for from in 0..5_usize {
            for landed in 0..6_u32 {
                let len = from + (2 << landed) - 1;
                let mut looks = 0;
                let found = search_from(len, from, |at| {
                    looks += 1;
                    Ok::<_, ()>(at.cmp(&(len - 1)))
                });
                assert_eq!((found, looks), (Ok(Ok(len - 1)), landed + 1), "the last of {len} from {from}");
            }
        }
        // A look that is refused is the answer: one of the looks further on, and one of the halving.
        let refused = search_from(9, 2, |at| if at == 4 { Err("refused") } else { Ok(at.cmp(&7)) });
        assert_eq!(refused, Err("refused"));
        let refused = search_from(9, 0, |at| if at == 1 { Err("refused") } else { Ok(at.cmp(&1)) });
        assert_eq!(refused, Err("refused"));
    }
}
