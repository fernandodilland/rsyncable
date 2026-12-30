//! Compresses two versions of a file in several ways, and says how much of the second one was already in
//! the first one.
//!
//! `cargo run --release --example edits [old file] [new file]`

use std::collections::HashSet;
use std::io::{self, Write};
use std::{env, fs};

use flate2::{Compression, write::GzEncoder};
use lz4_flex::frame::{BlockMode, FrameEncoder, FrameInfo};
use rsyncable::{Cuts, Rsyncable};

/// The bytes of the new file that rsync would not send again, with blocks of 4 KiB.
fn already_there(old: &[u8], new: &[u8]) -> usize {
    const BLOCK: usize = 4_096;
    let blocks: HashSet<&[u8]> = old
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .map(|block| &block[..])
        .collect();
    let starts: HashSet<&[u8]> = blocks.iter().map(|block| &block[..8]).collect();
    let (mut found, mut at) = (0, 0);
    while let Some(block) = new.get(at..at + BLOCK) {
        if starts.contains(&block[..8]) && blocks.contains(block) {
            found += BLOCK;
            at += BLOCK;
        } else {
            at += 1;
        }
    }
    found
}

type Compress = fn(&[u8], bool) -> io::Result<Vec<u8>>;

fn gzip(data: &[u8], has_cuts: bool) -> io::Result<Vec<u8>> {
    write(
        GzEncoder::new(Vec::new(), Compression::default()),
        data,
        has_cuts,
    )?
    .finish()
}

fn gzip_9(data: &[u8], has_cuts: bool) -> io::Result<Vec<u8>> {
    write(
        GzEncoder::new(Vec::new(), Compression::best()),
        data,
        has_cuts,
    )?
    .finish()
}

/// Each block can use the ones before, or small blocks would take much more.
fn lz4(data: &[u8], has_cuts: bool) -> io::Result<Vec<u8>> {
    let linked = FrameInfo::new().block_mode(BlockMode::Linked);
    Ok(write(
        FrameEncoder::with_frame_info(linked, Vec::new()),
        data,
        has_cuts,
    )?
    .finish()?)
}

fn write<W: Write>(mut compressor: W, data: &[u8], has_cuts: bool) -> io::Result<W> {
    if has_cuts {
        let mut out = Rsyncable::new(compressor);
        out.write_all(data)?;
        return Ok(out.into_inner());
    }
    compressor.write_all(data)?;
    Ok(compressor)
}

/// It looks megabytes back, so here each cut starts another frame. The file is still a normal one.
fn zstd(mut data: &[u8], has_cuts: bool) -> io::Result<Vec<u8>> {
    let mut zstd = zstd::Encoder::new(Vec::new(), 3)?;
    let mut cuts = Cuts::every(1 << 17);
    while let Some(length) = cuts.next(data).filter(|_| has_cuts) {
        zstd.write_all(&data[..length])?;
        zstd = zstd::Encoder::new(zstd.finish()?, 3)?;
        data = &data[length..];
    }
    zstd.write_all(data)?;
    zstd.finish()
}

fn main() -> io::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let (old, new) = if let [old, new] = &args[..] {
        (fs::read(old)?, fs::read(new)?)
    } else {
        // A list of orders, and later one more at the beginning.
        let order = |id: u64| {
            let number = id.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
            format!(
                "({id}, 'customer {}', {}.{:02}),\n",
                number % 5_000,
                number % 977,
                number % 100
            )
        };
        let old: String = (2..200_000).map(order).collect();
        (old.clone().into_bytes(), (order(1) + &old).into_bytes())
    };
    println!("{:8}  {:>16}  {:>13}", "", "size", "already there");
    let ways: [(&str, Compress); 4] = [
        ("gzip", gzip),
        ("gzip 9", gzip_9),
        ("lz4", lz4),
        ("zstd", zstd),
    ];
    for (name, compress) in ways {
        for has_cuts in [false, true] {
            let [old, new] = [compress(&old, has_cuts)?, compress(&new, has_cuts)?];
            let same = already_there(&old, &new) * 1_000 / new.len();
            println!(
                "{name:8}  {:>10} bytes  {:>9}.{} %  {}",
                new.len(),
                same / 10,
                same % 10,
                if has_cuts { "with cuts" } else { "" },
            );
        }
    }
    Ok(())
}
