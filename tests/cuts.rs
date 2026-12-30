//! Where the cuts are, and what happens when the writer below fails.

use std::io::{self, ErrorKind, Write};

use proptest::prelude::*;
use rsyncable::{Cuts, Rsyncable};

/// The data that arrives, and where it was told to flush. It fails and writes halfway when told.
#[derive(Default)]
struct Log {
    data: Vec<u8>,
    cuts: Vec<usize>,
    /// What to do in each call: fail with 0, or accept so many bytes.
    orders: Vec<usize>,
}

impl Log {
    fn order(&mut self) -> io::Result<usize> {
        match self.orders.pop() {
            Some(0) => Err(ErrorKind::WouldBlock.into()),
            order => Ok(order.unwrap_or(usize::MAX)),
        }
    }
}

impl Write for Log {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let length = self.order()?.min(data.len());
        self.data.extend(&data[..length]);
        Ok(length)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.order()?;
        self.cuts.push(self.data.len());
        Ok(())
    }
}

fn cuts(data: &[u8], every: usize) -> Vec<usize> {
    let mut out = Rsyncable::new(Log::default()).every(every);
    out.write_all(data).unwrap();
    let log = out.into_inner();
    assert_eq!(log.data, data);
    log.cuts
}

/// The output of `SplitMix64` for each number.
fn random(number: u64) -> u64 {
    let number = (number ^ (number >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let number = (number ^ (number >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    number ^ (number >> 31)
}

fn noise(length: u64) -> Vec<u8> {
    (0..length)
        .map(|number| random(number).to_be_bytes()[0])
        .collect()
}

/// The cuts were calculated in Python, adding the last 64 bytes again for each byte.
#[test]
fn like_python() {
    let expected = [
        189, 398, 499, 812, 957, 1146, 1430, 1543, 2118, 2229, 2414, 2923, 3177, 3308, 3785, 3885,
        3999, 4281, 4357, 4810, 5036, 5295, 5707, 5798, 5916,
    ];
    assert_eq!(cuts(&noise(6_000), 256), expected);

    let line = |id: u64| format!("{id},name {},{}\n", id * 7 % 50, id * id % 977);
    let text: String = (0..400).map(line).collect();
    let expected = [
        551, 714, 928, 1125, 1477, 1603, 1921, 2033, 2177, 2563, 3093, 3479, 3640, 3753, 4117,
        4275, 4451, 4631, 4847, 5116, 5220, 5523, 5687,
    ];
    assert_eq!(cuts(text.as_bytes(), 300), expected);

    // There is nothing to choose, so they are the longest possible.
    assert_eq!(
        cuts(&[0; 3_000], 64),
        [26, 47, 559, 1_071, 1_583, 2_095, 2_607]
    );
}

/// Alone, they are the same. With only zeros, they are the longest ones.
#[test]
fn only_the_cuts() {
    for data in [noise(6_000), vec![0; 6_000]] {
        for size in [1, 7, 100, 6_000] {
            let mut alone = Cuts::every(128);
            let mut found = Vec::new();
            for (index, mut part) in data.chunks(size).enumerate() {
                let end = index * size + part.len();
                while let Some(length) = alone.next(part) {
                    part = &part[length..];
                    found.push(end - part.len());
                }
            }
            assert_eq!(found, cuts(&data, 128));
        }
    }
}

#[test]
fn the_average() {
    let data = noise(4_000_000);
    for every in [64, 1_000, 8_192] {
        let cuts = cuts(&data, every);
        let average = data.len() / cuts.len();
        assert!(average.abs_diff(every) < every / 10, "{every}: {average}");
        for pair in cuts.windows(2) {
            assert!((every / 4..=every * 8).contains(&(pair[1] - pair[0])));
        }
    }
}

#[test]
fn the_default() {
    // Of zeros there are only the longest ones, so one byte more or less would be seen.
    let data = [noise(500_000), vec![0; 500_000]].concat();
    let mut out = Rsyncable::new(Log::default());
    out.write_all(&data).unwrap();
    assert_eq!(out.into_inner().cuts, cuts(&data, 8_192));
}

#[test]
fn the_limits_of_every() {
    let data = noise(100_000);
    assert_eq!(cuts(&data, 0), cuts(&data, 64));
    assert_ne!(cuts(&data, 65), cuts(&data, 64));
    assert_eq!(cuts(&data, usize::MAX), []);
}

/// These bytes alone would cut each time.
#[test]
fn the_same_byte() {
    for byte in 0..=255 {
        let cuts = cuts(&[byte; 10_000], 64);
        let lengths: Vec<_> = cuts
            .windows(2)
            .skip(3)
            .map(|pair| pair[1] - pair[0])
            .collect();
        let expected = if [115, 156, 240].contains(&byte) {
            16
        } else {
            512
        };
        assert!(
            lengths.iter().all(|&length| length == expected),
            "{byte}: {lengths:?}"
        );
    }
}

/// After the last different byte, the cuts are soon at the same places.
#[test]
fn after_an_edit() {
    let old = noise(200_000);
    let mut new = old.clone();
    new.splice(50_000..50_010, *b"something that was not there");
    let moved: Vec<_> = cuts(&old, 512).iter().map(|cut| cut + 18).collect();
    let new = cuts(&new, 512);
    let from = |cuts: &[usize]| -> Vec<usize> {
        cuts.iter().copied().filter(|&cut| cut > 54_000).collect()
    };
    assert_eq!(from(&new), from(&moved));
    assert!(from(&new).len() > 200);
}

#[test]
fn no_cut_at_the_end() {
    let data = noise(189);
    assert_eq!(cuts(&data, 256), []);
    assert_eq!(cuts(&noise(190), 256), [189]);
    assert_eq!(cuts(&[], 256), []);

    let mut out = Rsyncable::new(Log::default()).every(256);
    out.write_all(&data).unwrap();
    assert_eq!(out.write(&[]).unwrap(), 0);
    assert_eq!(out.get_ref().cuts, []);
    // This one is of the program, and then the cut is not repeated.
    out.flush().unwrap();
    out.write_all(&noise(190)[189..]).unwrap();
    assert_eq!(out.get_mut().cuts, [189]);
}

/// The data that was not written has to arrive once, also if the error is when it was going to flush.
#[test]
fn errors() {
    let data = noise(190);
    let mut out = Rsyncable::new(Log::default()).every(256);
    out.write_all(&data[..189]).unwrap();
    out.get_mut().orders = vec![usize::MAX, usize::MAX, 0, usize::MAX, 0, 0];
    for _ in 0..2 {
        assert_eq!(
            out.write(&data[189..]).unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
        assert_eq!(out.get_ref().cuts, []);
    }
    // Now it flushes, but does not write. The next time it only writes.
    assert_eq!(
        out.write(&data[189..]).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    assert_eq!(out.get_ref().cuts, [189]);
    assert_eq!(out.write(&data[189..]).unwrap(), 1);
    let log = out.into_inner();
    assert_eq!(log.cuts, [189]);
    assert_eq!(log.data, data);
}

proptest! {
    /// The cuts do not depend on how the data arrives, or on how much the writer below accepts.
    #[test]
    fn in_any_parts(
        data in prop::collection::vec(0_u8..4, 0..3_000),
        parts in prop::collection::vec(0_usize..200, 0..60),
        orders in prop::collection::vec(prop_oneof![Just(0), 1_usize..100, Just(usize::MAX)], 0..200),
        every in 64_usize..400,
    ) {
        let mut out = Rsyncable::new(Log { orders, ..Log::default() }).every(every);
        let mut rest = &data[..];
        let mut parts = parts.into_iter();
        while !rest.is_empty() {
            let mut part = parts.next().unwrap_or(rest.len()).min(rest.len());
            while part > 0 {
                match out.write(&rest[..part]) {
                    Ok(written) => {
                        rest = &rest[written..];
                        part -= written;
                    }
                    Err(error) => prop_assert_eq!(error.kind(), ErrorKind::WouldBlock),
                }
            }
        }
        let log = out.into_inner();
        prop_assert_eq!(&log.data, &data);
        prop_assert_eq!(log.cuts, cuts(&data, every));
    }
}
