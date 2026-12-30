# rsyncable

**English** · [Español](docs/README.es.md) · [Português](docs/README.pt-BR.md) · [Français](docs/README.fr.md) · [Deutsch](docs/README.de.md) · [日本語](docs/README.ja.md) · [简体中文](docs/README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](LICENSE)
[![crates.io version](https://img.shields.io/crates/v/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![crates.io downloads](https://img.shields.io/crates/d/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![docs.rs](https://img.shields.io/docsrs/rsyncable?style=social&logo=docsdotrs)](https://docs.rs/rsyncable)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/rsyncable/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/rsyncable/actions/workflows/ci.yml)

Compressed files that change little when their content changes little, so rsync does not have to copy them whole
again, and restic or borg store less.

If you add a line at the beginning of a file and compress it again, almost all of the compressed file is different.
`gzip --rsyncable` and `pigz -R` avoid it: they close a block at places that depend on the content, so after a
change the blocks are soon the same again. This does it with the compressor that you already use. The result is a
normal file, and any program can open it.

## Usage

```sh
cargo add rsyncable
cargo add flate2 --no-default-features --features zlib-rs
```

```rust
use rsyncable::Rsyncable;

let gzip = flate2::write::GzEncoder::new(file, flate2::Compression::default());
let mut out = Rsyncable::new(gzip);
std::io::copy(&mut dump, &mut out)?;
out.into_inner().finish()?;
```

It works with any `Write` that closes a block when it is told to `flush`. It cuts every 8 KiB on average, and
`every` changes it.

`zstd` looks megabytes back, and closing a block is not enough. There, start another frame at each cut. `Cuts` only
says where they are, and it also works for a compressor that is not a `Write`, like the ones of tokio:

```rust
let mut cuts = rsyncable::Cuts::every(1 << 17);
let mut zstd = zstd::Encoder::new(file, 3)?;
while let Some(length) = cuts.next(data) {
    zstd.write_all(&data[..length])?;
    zstd = zstd::Encoder::new(zstd.finish()?, 3)?;
    data = &data[length..];
}
zstd.write_all(data)?;
zstd.finish()?;
```

## How much is the same

The source code of [libsqlite3-sys](https://crates.io/crates/libsqlite3-sys), a tar file of 11 MB, in three versions
in a row. This is how much of the new compressed file was already in the old one, in blocks of 4 KiB like rsync
([edits.rs](examples/edits.rs)):

| | Size | 0.39.0 → 0.39.1 | 0.39.1 → 0.40.0 |
|---|---:|---:|---:|
| gzip 6 | 2,792,559 | 2.0 % | 2.4 % |
| gzip 6, with cuts | 2,841,183 (+1.7 %) | **82.7 %** | **93.5 %** |
| gzip 9 | 2,759,425 | 4.8 % | 6.9 % |
| gzip 9, with cuts | 2,807,889 (+1.8 %) | **85.3 %** | **96.5 %** |
| lz4 | 4,517,971 | 58.7 % | 82.5 % |
| lz4, with cuts | 4,532,384 (+0.3 %) | **66.3 %** | **97.0 %** |
| zstd 3 | 2,720,013 | 0.6 % | 0.1 % |
| zstd 3, with frames | 3,069,128 (+12.8 %) | **73.9 %** | **97.4 %** |
| For comparison, `gzip -6 --rsyncable` | 2,866,171 | 86.3 % | 96.5 % |
| For comparison, `pigz -6 -R` | 2,820,102 | 84.1 % | 96.3 % |

## Before you use it

- **The compressor matters.** With `flate2`, use its `zlib-rs` feature, as in the table, or `zlib`. With
  `rust_backend`, the same files have only 50.3 % and 64.9 % in common.
- **restic and borg need more than rsync.** They cut a file in pieces of 1 or 2 MiB on average, and one change makes
  the whole piece new. In a file of a few MB, like the ones of the table, nothing may be the same. In an SQL dump of
  200 MB (64 MB with gzip) with 20 edits, pieces of 1 MiB had 59 % in common with `zlib`, but only 8.5 % with
  `zlib-rs` at level 6, which leaves a few more blocks different. For rsync it was 99.5 % and 98.6 %.
- With `lz4_flex`, use linked blocks, as in the example. With independent blocks the file is 16 % larger.
- `zstd` has an option of its own, `CParameter::RSyncable`, with the features `experimental` and `zstdmt`. With the
  files of the table at level 3, the file does not grow, and 8.9 % and 32.2 % are the same. With a `JobSize` of
  512 KiB it grows 3 %, and they are 18.3 % and 82.5 %. If that is enough for you, it is simpler than frames.
- With `zstd` at level 19, nothing is the same after a change if you only close blocks. With frames it works.
- If you can, make the backup without compressing, and let restic or borg do it: they find more in common.
- It is useless if the file is encrypted later, or if something changes everywhere, like a date in each line.
- Always use the same compressor, version, level and `every`. If one changes, everything is different that one time.
- The cuts will not change in any 1.x version.

## How it is tested

- The cuts are the same as those of a slow version in Python that adds the last 64 bytes again for each byte.
- With data at random, it does not matter in how many parts the data arrives, or if the writer below accepts only
  some of it or fails.
- With gzip, lz4 and zstd: everything can be read again, and after five kinds of changes to a table of 100,000 lines
  less than an eighth of the file is new.
- By hand, `gzip`, `pigz`, `zstd` and Python opened the files of the example.

## Method

A. Tridgell, [Efficient Algorithms for Sorting and Synchronization](https://maths-people.anu.edu.au/~brent/pd/Tridgell-thesis.pdf),
1999, section 4.4.2, with the Gear hash of W. Xia and others,
[FastCDC](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia), 2016. It is not part of rsync,
gzip or pigz, and has none of their code.

## Minimum supported Rust version

Rust 1.88. It has no dependencies.

## Contributing

Bug reports, ideas and pull requests are welcome. Read
[CONTRIBUTING.md](CONTRIBUTING.md) first, and use
[Discussions](https://github.com/fernandodilland/rsyncable/discussions) for questions.

## License

[rsyncable](https://github.com/fernandodilland/rsyncable) is released under the [MIT license](LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
