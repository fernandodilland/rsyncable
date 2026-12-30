# rsyncable

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · **日本語** · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![crates.io downloads](https://img.shields.io/crates/d/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![docs.rs](https://img.shields.io/docsrs/rsyncable?style=social&logo=docsdotrs)](https://docs.rs/rsyncable)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/rsyncable/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/rsyncable/actions/workflows/ci.yml)

内容の変更が小さければ、圧縮したファイルの変化も小さくなるようにします。rsync はファイル全体をコピーし直さずに済み、restic や borg が保存する量も少なくなります。

ファイルの先頭に一行足して圧縮し直すと、圧縮後のファイルはほとんど全体が変わってしまいます。`gzip --rsyncable` と `pigz -R` は、内容によって決まる位置でブロックを閉じることで、これを防ぎます。変更があっても、ブロックはすぐにまた同じものになります。このクレートは、いつもの圧縮ライブラリで同じことを行います。できあがるのは普通のファイルで、どのプログラムでも開けます。

## 使い方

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

`flush` を呼ばれたときにブロックを閉じる `Write` なら、何でも使えます。平均 8 KiB ごとに区切り、この間隔は `every` で変えられます。

`zstd` は何メガバイトも前までさかのぼって参照するので、ブロックを閉じるだけでは足りません。その場合は、区切りごとに新しいフレームを始めてください。`Cuts` は区切りの位置だけを示すので、tokio 用のもののように、`Write` ではない圧縮ライブラリにも使えます。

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

## どれだけ同じままか

[libsqlite3-sys](https://crates.io/crates/libsqlite3-sys) のソースコードを 11 MB の tar ファイルにし、連続する三つのバージョンで比べました。次の表は、新しい圧縮ファイルのうち、どれだけが古い圧縮ファイルにすでにあったかを、rsync のように 4 KiB のブロック単位で示したものです（[edits.rs](../examples/edits.rs)）。

| | サイズ | 0.39.0 → 0.39.1 | 0.39.1 → 0.40.0 |
|---|---:|---:|---:|
| gzip 6 | 2,792,559 | 2.0% | 2.4% |
| gzip 6、区切りあり | 2,841,183（+1.7%） | **82.7%** | **93.5%** |
| gzip 9 | 2,759,425 | 4.8% | 6.9% |
| gzip 9、区切りあり | 2,807,889（+1.8%） | **85.3%** | **96.5%** |
| lz4 | 4,517,971 | 58.7% | 82.5% |
| lz4、区切りあり | 4,532,384（+0.3%） | **66.3%** | **97.0%** |
| zstd 3 | 2,720,013 | 0.6% | 0.1% |
| zstd 3、フレームに分割 | 3,069,128（+12.8%） | **73.9%** | **97.4%** |
| 比較用：`gzip -6 --rsyncable` | 2,866,171 | 86.3% | 96.5% |
| 比較用：`pigz -6 -R` | 2,820,102 | 84.1% | 96.3% |

## 使う前に

- **どの圧縮ライブラリを使うかで結果が変わります。** `flate2` では、表と同じくフィーチャー `zlib-rs` か、または `zlib` を使ってください。`rust_backend` では、同じファイルでも共通部分は 50.3% と 64.9% しかありません。
- **restic と borg では、rsync より広い範囲が同じでなければなりません。** どちらもファイルを平均 1～2 MiB の断片に分けるので、変更が一つあれば、その断片全体が新しいものになります。表のような数 MB のファイルでは、同じものが何も残らないこともあります。20 か所を変更した 200 MB（gzip で 64 MB）の SQL ダンプでは、1 MiB の断片の共通部分は `zlib` で 59% でしたが、レベル 6 の `zlib-rs` ではわずか 8.5% でした。こちらのほうが、違ったままのブロックが少し多く残るためです。rsync では 99.5% と 98.6% でした。
- `lz4_flex` では、例のように、前のブロックとつながったブロック（linked blocks）を使ってください。独立したブロックでは、ファイルが 16% 大きくなります。
- `zstd` には独自のオプション `CParameter::RSyncable` があり、フィーチャー `experimental` と `zstdmt` で使えます。表のファイルをレベル 3 で圧縮すると、ファイルは大きくならず、8.9% と 32.2% が同じままです。`JobSize` を 512 KiB にすると 3% 大きくなり、同じ部分は 18.3% と 82.5% になります。それで十分なら、フレームに分けるより簡単です。
- `zstd` のレベル 19 では、ブロックを閉じるだけだと、変更の後に同じものは何も残りません。フレームに分ければうまくいきます。
- できれば、バックアップは圧縮せずに作り、圧縮は restic や borg に任せてください。そのほうが、共通部分が多く見つかります。
- 後でファイルを暗号化する場合や、各行の日付のように至るところで何かが変わる場合は、役に立ちません。
- 圧縮ライブラリ、バージョン、レベル、`every` は、いつも同じにしてください。どれか一つでも変えると、その一回だけは全体が変わります。
- 区切りの位置は、1.x のどのバージョンでも変わりません。

## テスト方法

- 区切りの位置は、Python で書いた遅い実装と同じになります。この実装は、バイトごとに直前の 64 バイトを足し直します。
- ランダムなデータでは、データがいくつに分かれて届いても、下のライターが一部しか受け取らなくても、失敗しても、結果は変わりません。
- gzip、lz4、zstd では、すべてを元どおりに読み戻せます。また、100,000 行の表に五種類の変更を加えても、新しくなる部分はファイルの八分の一未満です。
- 手作業で、`gzip`、`pigz`、`zstd`、Python を使って例のファイルを開けることを確認しました。

## 方式

A. Tridgell、[Efficient Algorithms for Sorting and Synchronization](https://maths-people.anu.edu.au/~brent/pd/Tridgell-thesis.pdf)、1999 年、4.4.2 節の方式に、W. Xia らの Gear ハッシュ（[FastCDC](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia)、2016 年）を組み合わせています。rsync、gzip、pigz の一部ではなく、それらのコードも含みません。

## サポートする最小の Rust バージョン

Rust 1.88 です。依存クレートはありません。

## コントリビューション

バグ報告、アイデア、プルリクエストを歓迎します。まず [CONTRIBUTING.md](../CONTRIBUTING.md) をお読みください。質問には [Discussions](https://github.com/fernandodilland/rsyncable/discussions) をご利用ください。

## ライセンス

[rsyncable](https://github.com/fernandodilland/rsyncable) は [MIT ライセンス](../LICENSE)の下で公開されています。Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
