# rsyncable

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · **Deutsch** · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![crates.io downloads](https://img.shields.io/crates/d/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![docs.rs](https://img.shields.io/docsrs/rsyncable?style=social&logo=docsdotrs)](https://docs.rs/rsyncable)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/rsyncable/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/rsyncable/actions/workflows/ci.yml)

Komprimierte Dateien, die sich wenig ändern, wenn sich ihr Inhalt wenig ändert, damit rsync sie nicht wieder ganz
kopieren muss und restic oder borg weniger speichern.

Fügst du am Anfang einer Datei eine Zeile ein und komprimierst sie noch einmal, ist fast die ganze komprimierte Datei
anders. `gzip --rsyncable` und `pigz -R` vermeiden das: Sie schließen einen Block an Stellen ab, die vom Inhalt
abhängen, und so sind die Blöcke nach einer Änderung bald wieder dieselben. Dieses Crate macht das mit dem Kompressor,
den du schon benutzt. Das Ergebnis ist eine normale Datei, die jedes Programm öffnen kann.

## Verwendung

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

Es funktioniert mit jedem `Write`, das bei einem `flush` einen Block abschließt. Es trennt durchschnittlich alle
8 KiB, und mit `every` änderst du das.

`zstd` schaut mehrere Megabyte zurück, und einen Block abzuschließen reicht nicht. Beginne dort an jeder Trennstelle
einen neuen Frame. `Cuts` sagt nur, wo die Trennstellen liegen, und eignet sich auch für einen Kompressor, der kein
`Write` ist, wie die von tokio:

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

## Wie viel gleich bleibt

Der Quellcode von [libsqlite3-sys](https://crates.io/crates/libsqlite3-sys), eine tar-Datei von 11 MB, in drei
aufeinanderfolgenden Versionen. So viel der neuen komprimierten Datei war schon in der alten, in Blöcken von 4 KiB wie
bei rsync ([edits.rs](../examples/edits.rs)):

| | Größe | 0.39.0 → 0.39.1 | 0.39.1 → 0.40.0 |
|---|---:|---:|---:|
| gzip 6 | 2.792.559 | 2,0 % | 2,4 % |
| gzip 6, mit Trennstellen | 2.841.183 (+1,7 %) | **82,7 %** | **93,5 %** |
| gzip 9 | 2.759.425 | 4,8 % | 6,9 % |
| gzip 9, mit Trennstellen | 2.807.889 (+1,8 %) | **85,3 %** | **96,5 %** |
| lz4 | 4.517.971 | 58,7 % | 82,5 % |
| lz4, mit Trennstellen | 4.532.384 (+0,3 %) | **66,3 %** | **97,0 %** |
| zstd 3 | 2.720.013 | 0,6 % | 0,1 % |
| zstd 3, mit Frames | 3.069.128 (+12,8 %) | **73,9 %** | **97,4 %** |
| Zum Vergleich: `gzip -6 --rsyncable` | 2.866.171 | 86,3 % | 96,5 % |
| Zum Vergleich: `pigz -6 -R` | 2.820.102 | 84,1 % | 96,3 % |

## Bevor du es verwendest

- **Auf den Kompressor kommt es an.** Nimm bei `flate2` das Feature `zlib-rs`, wie in der Tabelle, oder `zlib`. Mit
  `rust_backend` haben dieselben Dateien nur 50,3 % und 64,9 % gemeinsam.
- **restic und borg brauchen mehr als rsync.** Sie zerlegen eine Datei in Stücke von durchschnittlich 1 oder 2 MiB, und
  eine einzige Änderung macht das ganze Stück neu. Bei einer Datei von wenigen MB, wie denen der Tabelle, bleibt
  womöglich nichts gleich. In einem SQL-Dump von 200 MB (64 MB mit gzip) mit 20 Änderungen hatten Stücke von 1 MiB mit
  `zlib` 59 % gemeinsam, aber nur 8,5 % mit `zlib-rs` auf Stufe 6, bei dem ein paar Blöcke mehr anders bleiben. Für
  rsync waren es 99,5 % und 98,6 %.
- Nimm bei `lz4_flex` verkettete Blöcke, wie im Beispiel. Mit unabhängigen Blöcken ist die Datei 16 % größer.
- `zstd` hat eine eigene Option, `CParameter::RSyncable`, mit den Features `experimental` und `zstdmt`. Bei den Dateien
  der Tabelle auf Stufe 3 wird die Datei nicht größer, und 8,9 % und 32,2 % bleiben gleich. Mit einer `JobSize` von
  512 KiB wird sie 3 % größer, und es sind 18,3 % und 82,5 %. Reicht dir das, ist es einfacher als Frames.
- Bei `zstd` auf Stufe 19 ist nach einer Änderung nichts mehr gleich, wenn du nur Blöcke abschließt. Mit Frames
  funktioniert es.
- Mach das Backup möglichst unkomprimiert und überlass das Komprimieren restic oder borg: Sie finden dann mehr
  Gemeinsames.
- Es nützt nichts, wenn die Datei danach verschlüsselt wird oder wenn sich überall etwas ändert, etwa ein Datum in
  jeder Zeile.
- Nimm immer denselben Kompressor, dieselbe Version, dieselbe Stufe und dasselbe `every`. Ändert sich eines davon, ist
  dieses eine Mal alles anders.
- Die Trennstellen ändern sich in keiner Version 1.x.

## Wie es getestet wird

- Die Trennstellen sind dieselben wie in einer langsamen Version in Python, die für jedes Byte die letzten 64 Bytes neu
  zusammenrechnet.
- Bei zufälligen Daten spielt es keine Rolle, in wie vielen Teilen sie ankommen oder ob der Writer darunter nur einen
  Teil annimmt oder einen Fehler liefert.
- Mit gzip, lz4 und zstd: Alles lässt sich wieder lesen, und nach fünf Arten von Änderungen an einer Tabelle mit
  100.000 Zeilen ist weniger als ein Achtel der Datei neu.
- Von Hand geprüft: `gzip`, `pigz`, `zstd` und Python öffneten die Dateien des Beispiels.

## Methode

A. Tridgell, [Efficient Algorithms for Sorting and Synchronization](https://maths-people.anu.edu.au/~brent/pd/Tridgell-thesis.pdf), 1999,
Abschnitt 4.4.2, mit dem Gear-Hash von W. Xia und anderen,
[FastCDC](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia), 2016. Es gehört nicht zu rsync,
gzip oder pigz und enthält keinen Code davon.

## Minimal unterstützte Rust-Version

Rust 1.88. Es hat keine Abhängigkeiten.

## Mitwirken

Fehlerberichte, Ideen und Pull Requests sind willkommen. Lies zuerst [CONTRIBUTING.md](../CONTRIBUTING.md) und
nutze die [Discussions](https://github.com/fernandodilland/rsyncable/discussions) für Fragen.

## Lizenz

[rsyncable](https://github.com/fernandodilland/rsyncable) wird unter der [MIT-Lizenz](../LICENSE) veröffentlicht.
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
