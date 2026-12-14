//! What every page begins with.
//!
//! | bytes | holds |
//! | --- | --- |
//! | 0 | the kind of page |
//! | 1 | zero, but for a leaf's bit 0: every value of the leaf is in its cell ([`crate::leaf`]) |
//! | 2..4 | how many entries it has |
//! | 4..8 | CRC32C of the whole page, these four bytes taken as zero |
//! | 8..16 | its stamp: the sequence number of the commit that wrote it |
//!
//! The checksum is of the page as it lies, so it tells a page that was torn or has rotted from a whole one. It
//! cannot tell a page left at its earlier content, which is whole: that is what the parent's copy of the checksum
//! and the stamp is for.

use crate::hash::crc32c;
use crate::seq::Seq;
use crate::{Malformed, first, u32_at, u64_at};

/// What kind of page one is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Keys and what is under them.
    Leaf,
    /// Separators and the pages they lead to.
    Branch,
    /// Where a value appended to lies ([`crate::head`]).
    Head,
    /// What a commit changed of the file's space ([`crate::space`]).
    Space,
}

impl Kind {
    const fn byte(self) -> u8 {
        match self {
            Kind::Leaf => 1,
            Kind::Branch => 2,
            Kind::Head => 3,
            Kind::Space => 4,
        }
    }
}

/// A page's header.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Header {
    /// What kind of page it is.
    pub kind: Kind,
    /// How many entries it has.
    pub entries: u16,
    /// The sequence number of the commit that wrote it.
    pub stamp: Seq,
}

impl Header {
    /// How many bytes it is.
    pub const BYTES: usize = 16;

    /// Write it at the head of `page`, with no checksum yet: [`seal`] gives it one once the page is whole.
    ///
    /// # Errors
    ///
    /// [`Malformed::TooShort`] if `page` is shorter than a header.
    pub fn write(self, page: &mut [u8]) -> Result<(), Malformed> {
        let has = page.len();
        let head =
            page.first_chunk_mut::<{ Header::BYTES }>().ok_or(Malformed::TooShort { needs: Header::BYTES, has })?;
        head[0] = self.kind.byte();
        head[1] = 0;
        head[2..4].copy_from_slice(&self.entries.to_le_bytes());
        head[4..8].copy_from_slice(&[0; 4]);
        head[8..16].copy_from_slice(&self.stamp.to_bytes());
        Ok(())
    }

    /// The header of `page`, its checksum not looked at: [`check`] is what holds the page to it.
    ///
    /// # Errors
    ///
    /// Too few bytes, a kind there is not, or a byte that is kept zero and is not.
    pub fn read(page: &[u8]) -> Result<Header, Malformed> {
        let head = first::<{ Header::BYTES }>(page)?;
        let kind = match head[0] {
            1 => Kind::Leaf,
            2 => Kind::Branch,
            3 => Kind::Head,
            4 => Kind::Space,
            other => return Err(Malformed::PageKind(other)),
        };
        // A leaf says in bit 0 whether every value of it lies in its cell (W29); every other bit, and the byte of any
        // other kind of page, is kept zero.
        let flags = if kind == Kind::Leaf { crate::leaf::EVERY_VALUE_HERE } else { 0 };
        if head[1] & !flags != 0 {
            return Err(Malformed::Reserved);
        }
        let entries = u16::from_le_bytes([head[2], head[3]]);
        Ok(Header { kind, entries, stamp: Seq::from_bytes(u64_at(head, 8).to_le_bytes()) })
    }
}

/// The checksum of `page` as it lies, with the four bytes that carry it taken as zero.
///
/// # Errors
///
/// [`Malformed::TooShort`] if `page` is shorter than a header.
pub fn checksum(page: &[u8]) -> Result<u32, Malformed> {
    checksum_by(page, crc32c)
}

/// [`checksum`], with CRC32C taken by `sum`: a function that gives what [`crc32c`] gives, on every input.
///
/// # Errors
///
/// As [`checksum`].
pub fn checksum_by(page: &[u8], sum: impl Fn(u32, &[u8]) -> u32) -> Result<u32, Malformed> {
    first::<{ Header::BYTES }>(page)?;
    let before = sum(0, &page[..4]);
    Ok(sum(sum(before, &[0; 4]), &page[8..]))
}

/// Give `page` its checksum. It is the last thing done to a page before it is written.
///
/// # Errors
///
/// [`Malformed::TooShort`] if `page` is shorter than a header.
pub fn seal(page: &mut [u8]) -> Result<u32, Malformed> {
    seal_by(page, crc32c)
}

/// [`seal`], with CRC32C taken by `sum`: a function that gives what [`crc32c`] gives, on every input.
///
/// # Errors
///
/// As [`seal`].
pub fn seal_by(page: &mut [u8], sum: impl Fn(u32, &[u8]) -> u32) -> Result<u32, Malformed> {
    let sum = checksum_by(page, sum)?;
    page[4..8].copy_from_slice(&sum.to_le_bytes());
    Ok(sum)
}

/// Give `header` the checksum of the page it heads, whose bytes after it are `rest`: what [`seal_by`] gives the page
/// of the two joined, and leaves at its head. The header is sealed where it lies, beside the page and not in it, so
/// a page whose header alone changes is written as the two, and no copy of it is made to seal (W47).
pub fn seal_beside_by(header: &mut [u8; Header::BYTES], rest: &[u8], sum: impl Fn(u32, &[u8]) -> u32) -> u32 {
    let before = sum(sum(sum(0, &header[..4]), &[0; 4]), &header[8..]);
    let sum = sum(before, rest);
    header[4..8].copy_from_slice(&sum.to_le_bytes());
    sum
}

/// The header of `page`, if the page is whole: its checksum is its bytes'.
///
/// # Errors
///
/// A checksum that is not the bytes', before anything the bytes say is believed; then as [`Header::read`].
pub fn check(page: &[u8]) -> Result<Header, Malformed> {
    check_by(page, crc32c)
}

/// [`check`], with CRC32C taken by `sum`: a function that gives what [`crc32c`] gives, on every input.
///
/// # Errors
///
/// As [`check`].
pub fn check_by(page: &[u8], sum: impl Fn(u32, &[u8]) -> u32) -> Result<Header, Malformed> {
    let computed = checksum_by(page, sum)?;
    let carried = u32_at(page, 4);
    if carried != computed {
        return Err(Malformed::Checksum { carried, computed });
    }
    Header::read(page)
}

#[cfg(test)]
mod tests {
    use super::{Header, Kind, check, checksum, seal, seal_beside_by};
    use crate::Malformed;
    use crate::hash::crc32c;
    use crate::seq::Seq;

    /// A branch page of three entries that the ninth commit of the second epoch wrote, and four bytes after its
    /// header.
    const GOLDEN: [u8; 20] = [
        2, // a branch
        0, // kept zero
        3, 0, // three entries
        0x00, 0x00, 0x00, 0x00, // its checksum, filled in below
        9, 0, 0, 0, 2, 0, 0, 0, // place 9 of epoch 2
        0xDE, 0xAD, 0xBE, 0xEF, // what follows the header
    ];

    fn golden() -> [u8; 20] {
        let mut page = GOLDEN;
        page[4..8].copy_from_slice(&SUM.to_le_bytes());
        page
    }

    /// The checksum of that page.
    const SUM: u32 = 0x5729_7A7F;

    #[test]
    fn the_bytes_of_a_page_s_header() {
        let header = Header { kind: Kind::Branch, entries: 3, stamp: Seq::new(2, 9) };
        let mut page = [0xFF; 20];
        page[16..].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        header.write(&mut page).expect("it is long enough");
        assert_eq!(page, GOLDEN);
        assert_eq!(seal(&mut page), Ok(SUM));
        assert_eq!(page, golden());
        assert_eq!(check(&page), Ok(header));
        assert_eq!(Header::read(&page), Ok(header));
    }

    /// A header sealed beside its page is the header the page sealed has, and the sum is the page's: whatever stood
    /// where the header's sum goes, which is taken as zero, and of a page that is a header and nothing after it.
    #[test]
    fn a_header_sealed_beside_its_page_is_the_page_s_sealed() {
        let whole = golden();
        for stood in [[0; 4], [0xFF; 4], SUM.to_le_bytes()] {
            let mut header: [u8; 16] = GOLDEN[..16].try_into().expect("sixteen of them");
            header[4..8].copy_from_slice(&stood);
            assert_eq!(seal_beside_by(&mut header, &GOLDEN[16..], crc32c), SUM);
            assert_eq!(header, whole[..16]);
        }
        // Each byte of the header but its sum's, and each after it, is summed: one changed is another sum.
        for bit in (0..GOLDEN.len() * 8).filter(|bit| !(4..8).contains(&(bit / 8))) {
            let mut page = GOLDEN;
            page[bit / 8] ^= 1 << (bit % 8);
            let mut header: [u8; 16] = page[..16].try_into().expect("sixteen of them");
            assert_ne!(seal_beside_by(&mut header, &page[16..], crc32c), SUM, "bit {bit}");
        }
        let mut alone: [u8; 16] = GOLDEN[..16].try_into().expect("sixteen of them");
        let mut page = alone;
        assert_eq!(seal_beside_by(&mut alone, &[], crc32c), seal(&mut page).expect("it is a header long"));
        assert_eq!(alone, page);
    }

    #[test]
    fn a_page_with_any_bit_changed_is_not_whole() {
        for bit in 0..GOLDEN.len() * 8 {
            let mut page = golden();
            page[bit / 8] ^= 1 << (bit % 8);
            assert!(matches!(check(&page), Err(Malformed::Checksum { .. })), "bit {bit}");
        }
    }

    #[test]
    fn a_whole_page_that_says_what_no_page_says_is_refused_for_it() {
        let mut odd = golden();
        odd[0] = 7;
        seal(&mut odd).expect("it is long enough");
        assert_eq!(check(&odd), Err(Malformed::PageKind(7)));
        let mut odd = golden();
        odd[1] = 1;
        seal(&mut odd).expect("it is long enough");
        assert_eq!(check(&odd), Err(Malformed::Reserved));
        assert_eq!(check(&golden()[..15]), Err(Malformed::TooShort { needs: 16, has: 15 }));
        assert_eq!(checksum(&[]), Err(Malformed::TooShort { needs: 16, has: 0 }));
    }

    #[test]
    fn a_leaf_is_kind_one() {
        let mut page = [0; 16];
        Header { kind: Kind::Leaf, entries: 0, stamp: Seq::NONE }.write(&mut page).expect("it is long enough");
        assert_eq!(page[0], 1);
        assert_eq!(Header::read(&page).map(|header| header.kind), Ok(Kind::Leaf));
    }
}
