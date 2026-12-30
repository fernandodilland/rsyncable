//! With real compressors: what is compressed can be read, and an edit does not change the rest.

use std::collections::HashSet;
use std::io::{self, Read, Write};

use lz4_flex::frame::{BlockMode, FrameDecoder, FrameEncoder, FrameInfo};
use proptest::prelude::*;
use rsyncable::{Cuts, Rsyncable};

type Way = (
    &'static str,
    fn(&[u8], bool) -> Vec<u8>,
    fn(&[u8]) -> Vec<u8>,
);

fn read(mut reader: impl Read) -> Vec<u8> {
    let mut data = Vec::new();
    reader.read_to_end(&mut data).unwrap();
    data
}

fn write<W: Write>(mut compressor: W, data: &[u8], cuts: bool) -> W {
    let mut data = data;
    if !cuts {
        compressor.write_all(data).unwrap();
        return compressor;
    }
    let mut out = Rsyncable::new(compressor);
    io::copy(&mut data, &mut out).unwrap();
    out.into_inner()
}

fn gzip(data: &[u8], cuts: bool) -> Vec<u8> {
    let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    write(gzip, data, cuts).finish().unwrap()
}

fn lz4(data: &[u8], cuts: bool) -> Vec<u8> {
    let linked = FrameInfo::new().block_mode(BlockMode::Linked);
    write(
        FrameEncoder::with_frame_info(linked, Vec::new()),
        data,
        cuts,
    )
    .finish()
    .unwrap()
}

/// Each cut starts another frame.
fn zstd(mut data: &[u8], has_cuts: bool) -> Vec<u8> {
    let mut zstd = zstd::Encoder::new(Vec::new(), 3).unwrap();
    let mut cuts = Cuts::every(1 << 16);
    while let Some(length) = cuts.next(data).filter(|_| has_cuts) {
        zstd.write_all(&data[..length]).unwrap();
        zstd = zstd::Encoder::new(zstd.finish().unwrap(), 3).unwrap();
        data = &data[length..];
    }
    zstd.write_all(data).unwrap();
    zstd.finish().unwrap()
}

const WAYS: [Way; 3] = [
    ("gzip", gzip, |data| {
        read(flate2::read::GzDecoder::new(data))
    }),
    ("lz4", lz4, |data| read(FrameDecoder::new(data))),
    ("zstd", zstd, |data| read(zstd::Decoder::new(data).unwrap())),
];

type Edit = (&'static str, fn(&mut Vec<String>));

/// The lines of a table of a database.
fn rows(count: u64) -> Vec<String> {
    let row = |id: u64| {
        let number = id.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
        format!(
            "({id}, 'customer {}', {}.{:02}),\n",
            number % 5_000,
            number % 977,
            number % 100
        )
    };
    (0..count).map(row).collect()
}

/// The bytes of the new file that rsync would send, with blocks of 1 KiB.
fn to_send(old: &[u8], new: &[u8]) -> usize {
    const BLOCK: usize = 1_024;
    let blocks: HashSet<&[u8]> = old
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .map(|block| &block[..])
        .collect();
    let (mut found, mut at) = (0, 0);
    while let Some(block) = new.get(at..at + BLOCK) {
        let is_there = blocks.contains(block);
        found += if is_there { BLOCK } else { 0 };
        at += if is_there { BLOCK } else { 1 };
    }
    new.len() - found
}

#[test]
fn edits() {
    let old = rows(100_000);
    let edits: [Edit; 5] = [
        ("one more at the beginning", |rows| {
            rows.insert(0, "(-1, 'new', 0),\n".into());
        }),
        ("one less in the middle", |rows| drop(rows.remove(50_000))),
        ("another number", |rows| {
            rows[70_000] = "(70000, 'other', 1),\n".into();
        }),
        ("some of the end at the beginning", |rows| {
            rows.rotate_right(1_000);
        }),
        ("more at the end", |rows| rows.extend(self::rows(1_000))),
    ];
    for (name, compress, _) in WAYS {
        let [plain, with_cuts] = [false, true].map(|cuts| compress(old.concat().as_bytes(), cuts));
        assert!(
            with_cuts.len() < plain.len() / 100 * 102,
            "{name}: {}",
            with_cuts.len()
        );
        for (edit, change) in edits {
            let mut new = old.clone();
            change(&mut new);
            let new = compress(new.concat().as_bytes(), true);
            let different = to_send(&with_cuts, &new);
            assert!(
                different < new.len() / 8,
                "{name}, {edit}: {different} of {}",
                new.len()
            );
        }
    }
}

/// If this fails, the test above says nothing.
#[test]
fn edits_without_cuts() {
    let mut rows = rows(100_000);
    let old = gzip(rows.concat().as_bytes(), false);
    rows.insert(0, "(-1, 'new', 0),\n".into());
    let new = gzip(rows.concat().as_bytes(), false);
    assert!(to_send(&old, &new) > new.len() / 2);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn it_can_be_read(data in prop::collection::vec(0_u8..=255, 0..100_000), values in 1_u8..=255) {
        let data: Vec<u8> = data.iter().map(|byte| byte % values).collect();
        for (name, compress, read) in WAYS {
            prop_assert!(read(&compress(&data, true)) == data, "{name}");
        }
    }
}
