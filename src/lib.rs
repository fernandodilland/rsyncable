//! Compressed files that change little when their content changes little, so rsync does not have to copy
//! them whole again, and restic or borg store less.
//!
//! If you add a line at the beginning of a file and compress it again, almost all of the compressed file is
//! different. `gzip --rsyncable` and `pigz -R` avoid it: they close a block at places that depend on the
//! content, so after a change the blocks are soon the same again. This does it with the compressor that you
//! already use, and the result is a normal file.
//!
//! ```
//! use rsyncable::Rsyncable;
//!
//! # fn main() -> std::io::Result<()> {
//! # let (file, mut dump) = (Vec::new(), &b"some data"[..]);
//! let gzip = flate2::write::GzEncoder::new(file, flate2::Compression::default());
//! let mut out = Rsyncable::new(gzip);
//! std::io::copy(&mut dump, &mut out)?;
//! out.into_inner().finish()?;
//! # Ok(())
//! # }
//! ```
//!
//! # Which compressors
//!
//! It works with any [`Write`] that closes a block when it is told to [`flush`](Write::flush), but how much is
//! the same depends on the compressor:
//!
//! - `flate2`: use its `zlib` or `zlib-rs` features, and `zlib` for restic or borg. With `rust_backend`, which is
//!   the default, much less is the same.
//! - `lz4_flex`: use linked blocks, or the file is much larger.
//! - `zstd`: closing a block is not enough. Start another frame at each cut, which [`Cuts`] finds:
//!
//! ```
//! # use std::io::Write;
//! # fn main() -> std::io::Result<()> {
//! # let (file, mut data) = (Vec::new(), &b"some data"[..]);
//! let mut cuts = rsyncable::Cuts::every(1 << 17);
//! let mut zstd = zstd::Encoder::new(file, 3)?;
//! while let Some(length) = cuts.next(data) {
//!     zstd.write_all(&data[..length])?;
//!     zstd = zstd::Encoder::new(zstd.finish()?, 3)?;
//!     data = &data[length..];
//! }
//! zstd.write_all(data)?;
//! zstd.finish()?;
//! # Ok(())
//! # }
//! ```
//!
//! Use always the same compressor, version, level and distance between cuts. The cuts will not change in any
//! 1.x version.
//!
//! # Method
//!
//! A. Tridgell, "Efficient Algorithms for Sorting and Synchronization", 1999, section 4.4.2. The places are
//! chosen with the Gear hash of W. Xia and others, "`FastCDC`: a Fast and Efficient Content-Defined Chunking
//! Approach for Data Deduplication", USENIX ATC 2016, with a table made with `SplitMix64`.

use std::io::{self, Write};

/// How many bytes there are between two cuts, on average, if [`every`](Rsyncable::every) does not change it.
const EVERY: usize = 8_192;

/// A writer that cuts what goes to a compressor at places that depend on the content.
///
/// See the [crate documentation](crate) for an example.
#[derive(Clone, Debug)]
pub struct Rsyncable<W> {
    inner: W,
    cuts: Cuts,
    /// There is a cut here, but the compressor does not know yet.
    is_cut: bool,
}

impl<W: Write> Rsyncable<W> {
    /// Writes to this compressor, and cuts every 8 KiB on average.
    pub const fn new(compressor: W) -> Self {
        Self {
            inner: compressor,
            cuts: Cuts::every(EVERY),
            is_cut: false,
        }
    }

    /// Cuts every so many bytes on average, before compressing.
    ///
    /// With fewer bytes, less changes in the file after each edit, but it is larger. The least is 64 bytes and
    /// the most is 256 MiB.
    ///
    /// Call it before writing anything, and always with the same number: files with other cuts have
    /// nothing in common.
    #[must_use]
    pub fn every(self, bytes: usize) -> Self {
        Self {
            cuts: Cuts::every(bytes),
            ..self
        }
    }

    /// The compressor.
    pub const fn get_ref(&self) -> &W {
        &self.inner
    }

    /// The compressor. What is written to it directly does not count for the cuts.
    pub const fn get_mut(&mut self) -> &mut W {
        &mut self.inner
    }

    /// Returns the compressor, to finish the file.
    pub fn into_inner(self) -> W {
        self.inner
    }
}

impl<W: Write> Write for Rsyncable<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        // It waits until there is more data, because an error now has to mean that nothing was written. This
        // way there is also no cut at the end of the file.
        if self.is_cut {
            self.flush()?;
        }
        let mut cuts = self.cuts.clone();
        let cut = cuts.next(data);
        let length = cut.unwrap_or(data.len());
        let written = self.inner.write(&data[..length])?;
        if written == length {
            (self.cuts, self.is_cut) = (cuts, cut.is_some());
        } else {
            // There is no cut before the end of what was sent.
            self.cuts.next(&data[..written]);
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()?;
        self.is_cut = false;
        Ok(())
    }
}

/// Only finds where to cut, to do something else there.
///
/// For example, to start another part of the file, or to use a compressor that is not a [`Write`].
///
/// ```
/// use rsyncable::Cuts;
///
/// let mut cuts = Cuts::every(64);
/// let mut data: &[u8] = &[0; 1_000];
/// let mut parts = Vec::new();
/// while let Some(length) = cuts.next(data) {
///     parts.push(length);
///     data = &data[length..];
/// }
/// // There is no cut in the rest.
/// assert_eq!(parts, [26, 21, 512]);
/// assert_eq!(data.len(), 441);
/// ```
#[derive(Clone, Debug)]
pub struct Cuts {
    /// It depends only on the last 64 bytes.
    hash: u64,
    /// The bytes since the last cut.
    length: usize,
    every: usize,
}

impl Cuts {
    /// Cuts every so many bytes on average.
    ///
    /// The least is 64 bytes and the most is 256 MiB. There are never two cuts closer than a quarter of this,
    /// or farther than eight times this.
    #[must_use]
    pub const fn every(bytes: usize) -> Self {
        let every = if bytes < 64 {
            64
        } else if bytes > 1 << 28 {
            // Eight times this still fits in a `usize` of 32 bits.
            1 << 28
        } else {
            bytes
        };
        Self {
            hash: 0,
            length: 0,
            every,
        }
    }

    /// How many of these bytes there are until the next cut, or `None` if there is no cut in them.
    ///
    /// Then it wants the bytes after the cut, or the ones after all these. It does not matter in how many
    /// parts they arrive.
    pub fn next(&mut self, data: &[u8]) -> Option<usize> {
        let most = self.every * 8;
        // The first quarter has no cuts, so the average is in the other three. The highest bits are the ones
        // that depend on more bytes.
        let least = self.every / 4;
        let limit = u64::MAX / (self.every - least) as u64;

        let start = (least - 1).saturating_sub(self.length).min(data.len());
        let end = (most - self.length).min(data.len());
        // Before the first place for a cut, only the last 64 bytes matter.
        let before = data[start.saturating_sub(64)..start].iter().copied();
        let mut hash = before.fold(self.hash, add);
        for (index, &byte) in data[start..end].iter().enumerate() {
            hash = add(hash, byte);
            if hash <= limit {
                (self.hash, self.length) = (hash, 0);
                return Some(start + index + 1);
            }
        }
        self.hash = hash;
        self.length += end;
        if self.length < most {
            return None;
        }
        self.length = 0;
        Some(end)
    }
}

/// Adds a byte, and forgets the one that was 64 bytes before.
fn add(hash: u64, byte: u8) -> u64 {
    (hash << 1).wrapping_add(TABLE[usize::from(byte)])
}

/// A random number for each byte.
const TABLE: [u64; 256] = {
    let mut table = [0; 256];
    let mut state: u64 = 0;
    let mut byte = 0;
    while byte < 256 {
        // SplitMix64.
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut number = state;
        number = (number ^ (number >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        number = (number ^ (number >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        table[byte] = number ^ (number >> 31);
        byte += 1;
    }
    table
};
