//! The page gathered so far, in blocks of rows: the newest stay as they are, older ones are
//! packed without loss (a screen's pixels shrink 5 to 30 times), so a page of 100,000 rows fits.
//! Nothing is copied as it grows; the whole picture is made once, by `Stitcher::finish`.

use std::io::{Read as _, Write as _};

/// Rows in a block.
const BLOCK: usize = 128;
/// The newest rows, never packed: a page up to here costs no packing at all.
const RAW: usize = 10_000;

enum Block {
    Raw(Vec<u8>),
    /// zlib, level 1; always a full block.
    Packed(Vec<u8>),
}

/// Rows of `stride` bytes.
pub struct Page {
    stride: usize,
    blocks: Vec<Block>,
    rows: usize,
}

impl Page {
    pub fn new(stride: usize) -> Page {
        Page {
            stride,
            blocks: Vec::new(),
            rows: 0,
        }
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// `rows` (whole ones) added at the end.
    pub fn extend(&mut self, mut rows: &[u8]) {
        let full = BLOCK * self.stride;
        while !rows.is_empty() {
            if self.rows.is_multiple_of(BLOCK) {
                self.blocks.push(Block::Raw(Vec::with_capacity(full)));
            }
            let Some(Block::Raw(last)) = self.blocks.last_mut() else {
                unreachable!("the block being filled is never packed");
            };
            let (now, later) = rows.split_at(rows.len().min(full - last.len()));
            last.extend_from_slice(now);
            self.rows += now.len() / self.stride;
            rows = later;
        }
        // (from the newest old one back: the ones before it are packed)
        let old = (self.rows / BLOCK).saturating_sub(RAW / BLOCK);
        for block in self.blocks[..old].iter_mut().rev() {
            let Block::Raw(raw) = block else { break };
            *block = Block::Packed(pack(raw));
        }
    }

    /// Only the first `rows` stay.
    pub fn truncate(&mut self, rows: usize) {
        if rows >= self.rows {
            return;
        }
        self.rows = rows;
        self.blocks.truncate(rows.div_ceil(BLOCK));
        if !rows.is_multiple_of(BLOCK)
            && let Some(last) = self.blocks.last_mut()
        {
            let mut raw = std::mem::replace(last, Block::Raw(Vec::new())).open(self.stride);
            raw.truncate(rows % BLOCK * self.stride);
            *last = Block::Raw(raw);
        }
    }

    /// Each row from `from` up to `to`, in order.
    pub fn each(&self, from: usize, to: usize, mut row: impl FnMut(&[u8])) {
        for i in from / BLOCK..to.min(self.rows).div_ceil(BLOCK) {
            let opened;
            let raw = match &self.blocks[i] {
                Block::Raw(raw) => raw,
                Block::Packed(z) => {
                    opened = unpack(z, BLOCK * self.stride);
                    &opened
                }
            };
            for (k, r) in raw.chunks_exact(self.stride).enumerate() {
                if (from..to).contains(&(i * BLOCK + k)) {
                    row(r);
                }
            }
        }
    }

    /// The blocks' pixels in order, each freed as the next is asked for.
    pub fn into_blocks(self) -> impl DoubleEndedIterator<Item = Vec<u8>> {
        let stride = self.stride;
        self.blocks.into_iter().map(move |b| b.open(stride))
    }

    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        let kept = |b: &Block| match b {
            Block::Raw(v) | Block::Packed(v) => v.capacity(),
        };
        self.blocks.iter().map(kept).sum()
    }
}

impl Block {
    fn open(self, stride: usize) -> Vec<u8> {
        match self {
            Block::Raw(raw) => raw,
            Block::Packed(z) => unpack(&z, BLOCK * stride),
        }
    }
}

fn pack(raw: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let packed = z.write_all(raw).and_then(|()| z.finish());
    let mut packed = packed.expect("writing to memory");
    packed.shrink_to_fit();
    packed
}

fn unpack(z: &[u8], len: usize) -> Vec<u8> {
    let mut raw = vec![0; len];
    (flate2::read::ZlibDecoder::new(z).read_exact(&mut raw)).expect("a block we packed");
    raw
}

/// A page past what stays raw, cut back into its packed part, grown again: the rows given, from
/// far less memory.
#[test]
fn old_rows_are_packed_and_come_back_the_same() {
    let stride = 64 * 4;
    let rows = |from: usize, to: usize| -> Vec<u8> {
        let row = |y: usize| (0..stride).map(move |x| ((y / 3) * 7 + x / 40) as u8);
        (from..to).flat_map(row).collect()
    };
    let mut page = Page::new(stride);
    for y in (0..30_000).step_by(37) {
        page.extend(&rows(y, y + 37));
    }
    let last = page.rows();
    assert!(page.bytes() < last * stride / 2, "{} bytes", page.bytes());
    let mut seen = Vec::new();
    page.each(9_000, 9_300, |r| seen.extend_from_slice(r));
    assert!(seen == rows(9_000, 9_300), "packed rows read back");
    page.truncate(5_001);
    page.extend(&rows(5_001, 17_000));
    assert_eq!(page.rows(), 17_000);
    let all: Vec<u8> = page.into_blocks().flatten().collect();
    assert!(all == rows(0, 17_000));
}
