# rsyncable

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · **简体中文**

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![crates.io downloads](https://img.shields.io/crates/d/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![docs.rs](https://img.shields.io/docsrs/rsyncable?style=social&logo=docsdotrs)](https://docs.rs/rsyncable)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/rsyncable/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/rsyncable/actions/workflows/ci.yml)

让内容改动很小时，压缩后的文件也只有很小的变化，这样 rsync 就不必重新复制整个文件，restic 或 borg 也能少存一些。

如果在文件开头加一行再重新压缩，压缩后的文件几乎全都不同。`gzip --rsyncable` 和 `pigz -R` 能避免这种情况：它们在由内容决定的位置结束一个块，因此改动之后，各个块很快又会恢复一致。本 crate 用你已经在用的压缩器做到同样的事。得到的是普通的文件，任何程序都能打开。

## 用法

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

任何在收到 `flush` 时会结束当前块的 `Write` 都可以使用。它平均每 8 KiB 切分一次，可以用 `every` 更改。

`zstd` 会回看几兆字节之前的内容，只结束一个块是不够的。这时，请在每个切分点开始新的一帧（frame）。`Cuts` 只指出切分点在哪里，因此也适用于不是 `Write` 的压缩器，例如用于 tokio 的压缩器：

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

## 有多少保持不变

测试对象是 [libsqlite3-sys](https://crates.io/crates/libsqlite3-sys) 的源代码，一个 11 MB 的 tar 文件，取连续的三个版本。下表显示新的压缩文件中有多少内容在旧的压缩文件里已经存在，像 rsync 那样按 4 KiB 的块计算（[edits.rs](../examples/edits.rs)）：

| | 大小 | 0.39.0 → 0.39.1 | 0.39.1 → 0.40.0 |
|---|---:|---:|---:|
| gzip 6 | 2,792,559 | 2.0% | 2.4% |
| gzip 6，有切分点 | 2,841,183（+1.7%） | **82.7%** | **93.5%** |
| gzip 9 | 2,759,425 | 4.8% | 6.9% |
| gzip 9，有切分点 | 2,807,889（+1.8%） | **85.3%** | **96.5%** |
| lz4 | 4,517,971 | 58.7% | 82.5% |
| lz4，有切分点 | 4,532,384（+0.3%） | **66.3%** | **97.0%** |
| zstd 3 | 2,720,013 | 0.6% | 0.1% |
| zstd 3，分帧 | 3,069,128（+12.8%） | **73.9%** | **97.4%** |
| 作为对比：`gzip -6 --rsyncable` | 2,866,171 | 86.3% | 96.5% |
| 作为对比：`pigz -6 -R` | 2,820,102 | 84.1% | 96.3% |

## 使用之前

- **用哪种压缩器很重要。** 使用 `flate2` 时，请像表中那样启用它的 feature `zlib-rs`，或者启用 `zlib`。用 `rust_backend` 时，同样的文件只有 50.3% 和 64.9% 的内容相同。
- **restic 和 borg 的要求比 rsync 高。** 它们把文件切成平均 1 或 2 MiB 的片段，一处改动就会让整个片段变成新的。对于只有几 MB 的文件，例如表中的这些，可能没有任何内容保持相同。一个 200 MB（用 gzip 压缩后为 64 MB）的 SQL 转储文件，做了 20 处修改，按 1 MiB 的片段计算，用 `zlib` 时有 59% 相同，而用级别 6 的 `zlib-rs` 时只有 8.5%，因为后者会多留下几个不同的块。对 rsync 来说，则分别是 99.5% 和 98.6%。
- 使用 `lz4_flex` 时，请像示例中那样使用链接的块（linked blocks）。使用独立的块时，文件会大 16%。
- `zstd` 有自己的选项 `CParameter::RSyncable`，需要启用 feature `experimental` 和 `zstdmt`。对表中的文件使用级别 3 时，文件不会变大，有 8.9% 和 32.2% 相同。把 `JobSize` 设为 512 KiB 时，文件会增大 3%，相同的部分是 18.3% 和 82.5%。如果这对你已经足够，它比分帧更简单。
- 使用级别 19 的 `zstd` 时，如果只是结束块，改动之后就没有任何内容保持相同。分帧则有效。
- 如果可以，备份时不要压缩，把压缩交给 restic 或 borg：它们能找到更多相同的内容。
- 如果文件之后还要加密，或者处处都有变化，例如每一行都有日期，它就没有用处。
- 请始终使用相同的压缩器、版本、级别和 `every`。只要改变其中一项，那一次就会全部不同。
- 在任何 1.x 版本中，切分点都不会改变。

## 它是如何测试的

- 切分点与一个用 Python 写的慢速版本相同，后者每处理一个字节，都会重新累加最后的 64 个字节。
- 使用随机数据：无论数据分成多少部分到达，也无论下层的写入器只接收一部分还是出错，都没有影响。
- 使用 gzip、lz4 和 zstd：所有内容都能重新读出来，而且对一个 100,000 行的表做五种改动之后，新的部分不到文件的八分之一。
- 手动用 `gzip`、`pigz`、`zstd` 和 Python 打开过示例中的文件。

## 方法

A. Tridgell，[Efficient Algorithms for Sorting and Synchronization](https://maths-people.anu.edu.au/~brent/pd/Tridgell-thesis.pdf)，1999 年，第 4.4.2 节，并采用 W. Xia 等人的 Gear 哈希，[FastCDC](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia)，2016 年。它不属于 rsync、gzip 或 pigz，也不包含它们的任何代码。

## 最低支持的 Rust 版本

Rust 1.88。它没有依赖。

## 参与贡献

欢迎提交 bug 报告、想法和 pull request。请先阅读 [CONTRIBUTING.md](../CONTRIBUTING.md)，有问题请到 [Discussions](https://github.com/fernandodilland/rsyncable/discussions) 提问。

## 许可证

[rsyncable](https://github.com/fernandodilland/rsyncable) 基于 [MIT 许可证](../LICENSE)发布。Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland)。
