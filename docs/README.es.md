# rsyncable

[English](../README.md) · **Español** · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![crates.io downloads](https://img.shields.io/crates/d/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![docs.rs](https://img.shields.io/docsrs/rsyncable?style=social&logo=docsdotrs)](https://docs.rs/rsyncable)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/rsyncable/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/rsyncable/actions/workflows/ci.yml)

Archivos comprimidos que cambian poco cuando su contenido cambia poco, para que rsync no tenga que copiarlos completos
otra vez, y restic o borg guarden menos.

Si agregas un renglón al principio de un archivo y lo comprimes de nuevo, casi el archivo completo queda distinto.
`gzip --rsyncable` y `pigz -R` lo evitan: cierran un bloque en lugares que dependen del contenido, y así, después de
un cambio, los bloques pronto vuelven a ser iguales. Esta librería hace lo mismo con el compresor que ya usas. El
resultado es un archivo normal, que abre cualquier programa.

## Cómo se usa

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

Sirve con cualquier `Write` que cierre un bloque cuando se le pide `flush`. Corta cada 8 KiB en promedio, y `every`
lo cambia.

`zstd` mira varios megabytes hacia atrás, y cerrar un bloque no basta. Ahí hay que empezar otra parte (un *frame*) en
cada corte. `Cuts` solo dice dónde están, y también sirve para un compresor que no es un `Write`, como los de tokio:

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

## Cuánto queda igual

El código fuente de [libsqlite3-sys](https://crates.io/crates/libsqlite3-sys), un archivo tar de 11 MB, en tres
versiones seguidas. Esto es cuánto del archivo comprimido nuevo ya estaba en el anterior, en bloques de 4 KiB como
rsync ([edits.rs](../examples/edits.rs)):

| | Tamaño | 0.39.0 → 0.39.1 | 0.39.1 → 0.40.0 |
|---|---:|---:|---:|
| gzip 6 | 2,792,559 | 2.0 % | 2.4 % |
| gzip 6, con cortes | 2,841,183 (+1.7 %) | **82.7 %** | **93.5 %** |
| gzip 9 | 2,759,425 | 4.8 % | 6.9 % |
| gzip 9, con cortes | 2,807,889 (+1.8 %) | **85.3 %** | **96.5 %** |
| lz4 | 4,517,971 | 58.7 % | 82.5 % |
| lz4, con cortes | 4,532,384 (+0.3 %) | **66.3 %** | **97.0 %** |
| zstd 3 | 2,720,013 | 0.6 % | 0.1 % |
| zstd 3, por partes | 3,069,128 (+12.8 %) | **73.9 %** | **97.4 %** |
| Para comparar, `gzip -6 --rsyncable` | 2,866,171 | 86.3 % | 96.5 % |
| Para comparar, `pigz -6 -R` | 2,820,102 | 84.1 % | 96.3 % |

## Antes de usarla

- **El compresor importa.** Con `flate2`, usa su opción `zlib-rs`, como en la tabla, o `zlib`. Con `rust_backend`, los
  mismos archivos solo tienen en común 50.3 % y 64.9 %.
- **restic y borg necesitan más que rsync.** Cortan el archivo en pedazos de 1 o 2 MiB en promedio, y un solo cambio
  hace nuevo el pedazo completo. En un archivo de pocos MB, como los de la tabla, puede no quedar nada igual. En un
  volcado SQL de 200 MB (64 MB con gzip) con 20 cambios, los pedazos de 1 MiB tenían en común 59 % con `zlib`, pero
  solo 8.5 % con `zlib-rs` a nivel 6, que deja distintos algunos bloques más. Para rsync fue 99.5 % y 98.6 %.
- Con `lz4_flex`, usa bloques enlazados, como en el ejemplo. Con bloques independientes el archivo crece 16 %.
- `zstd` trae su propia opción, `CParameter::RSyncable`, con `experimental` y `zstdmt`. Con los archivos de la tabla a
  nivel 3, el archivo no crece y queda igual 8.9 % y 32.2 %. Con `JobSize` de 512 KiB crece 3 %, y son 18.3 % y
  82.5 %. Si con eso te basta, es más sencillo que ir por partes.
- Con `zstd` a nivel 19, nada queda igual después de un cambio si solo se cierran bloques. Por partes sí funciona.
- Si puedes, haz el respaldo sin comprimir y deja que restic o borg lo hagan: encuentran más en común.
- No sirve si el archivo se cifra después, ni si algo cambia en cada renglón, como una fecha.
- Usa siempre el mismo compresor, versión, nivel y `every`. Si uno cambia, el archivo completo es distinto una vez.
- Los cortes no van a cambiar en ninguna versión 1.x.

## Cómo se prueba

- Los cortes son iguales a los de una versión lenta en Python, que vuelve a sumar los últimos 64 bytes en cada byte.
- Con datos al azar, no importa en cuántas partes llegan, ni si el `Write` de abajo acepta solo una parte o falla.
- Con gzip, lz4 y zstd: lo comprimido se puede volver a leer, y después de cinco tipos de cambios a una tabla de
  100,000 renglones es nuevo menos de un octavo del archivo.
- A mano, `gzip`, `pigz`, `zstd` y Python abrieron los archivos del ejemplo.

## Método

A. Tridgell, [Efficient Algorithms for Sorting and Synchronization](https://maths-people.anu.edu.au/~brent/pd/Tridgell-thesis.pdf),
1999, sección 4.4.2, con la suma Gear de W. Xia y otros,
[FastCDC](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia), 2016. No es parte de rsync, gzip
ni pigz, y no tiene código de ellos.

## Versión mínima de Rust

Rust 1.88. No tiene dependencias.

## Cómo contribuir

Los reportes de errores, las ideas y los pull requests son bienvenidos. Primero lee
[CONTRIBUTING.md](../CONTRIBUTING.md), y usa
[Discussions](https://github.com/fernandodilland/rsyncable/discussions) para las preguntas.

## Licencia

[rsyncable](https://github.com/fernandodilland/rsyncable) se publica bajo la [licencia MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
