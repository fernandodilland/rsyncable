# rsyncable

[English](../README.md) · [Español](README.es.md) · **Português** · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![crates.io downloads](https://img.shields.io/crates/d/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![docs.rs](https://img.shields.io/docsrs/rsyncable?style=social&logo=docsdotrs)](https://docs.rs/rsyncable)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/rsyncable/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/rsyncable/actions/workflows/ci.yml)

Arquivos comprimidos que mudam pouco quando o conteúdo deles muda pouco, para que o rsync não precise
copiá-los inteiros de novo, e o restic ou o borg guardem menos.

Se você adiciona uma linha no começo de um arquivo e o comprime de novo, quase o arquivo comprimido inteiro
sai diferente. `gzip --rsyncable` e `pigz -R` evitam isso: fecham um bloco em lugares que dependem do conteúdo e,
assim, depois de uma mudança, os blocos logo voltam a ser iguais. Este crate faz o mesmo com o compressor que
você já usa. O resultado é um arquivo normal, que qualquer programa abre.

## Uso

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

Funciona com qualquer `Write` que feche um bloco quando recebe um `flush`. Ele faz um corte a cada 8 KiB em
média, e `every` muda esse valor.

O `zstd` olha vários megabytes para trás, e fechar um bloco não basta. Nesse caso, comece outro frame em cada
corte. `Cuts` só diz onde eles ficam, e também serve para um compressor que não é um `Write`, como os do
tokio:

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

## Quanto fica igual

O código-fonte da [libsqlite3-sys](https://crates.io/crates/libsqlite3-sys), um arquivo tar de 11 MB, em três
versões seguidas. Isto é quanto do novo arquivo comprimido já estava no antigo, em blocos de 4 KiB como o
rsync ([edits.rs](../examples/edits.rs)):

| | Tamanho | 0.39.0 → 0.39.1 | 0.39.1 → 0.40.0 |
|---|---:|---:|---:|
| gzip 6 | 2.792.559 | 2,0% | 2,4% |
| gzip 6, com cortes | 2.841.183 (+1,7%) | **82,7%** | **93,5%** |
| gzip 9 | 2.759.425 | 4,8% | 6,9% |
| gzip 9, com cortes | 2.807.889 (+1,8%) | **85,3%** | **96,5%** |
| lz4 | 4.517.971 | 58,7% | 82,5% |
| lz4, com cortes | 4.532.384 (+0,3%) | **66,3%** | **97,0%** |
| zstd 3 | 2.720.013 | 0,6% | 0,1% |
| zstd 3, com frames | 3.069.128 (+12,8%) | **73,9%** | **97,4%** |
| Para comparar, `gzip -6 --rsyncable` | 2.866.171 | 86,3% | 96,5% |
| Para comparar, `pigz -6 -R` | 2.820.102 | 84,1% | 96,3% |

## Antes de usar

- **A escolha do compressor importa.** Com o `flate2`, use a feature `zlib-rs`, como na tabela, ou `zlib`. Com
  `rust_backend`, os mesmos arquivos têm só 50,3% e 64,9% em comum.
- **O restic e o borg precisam de mais do que o rsync.** Eles cortam o arquivo em pedaços de 1 ou 2 MiB em
  média, e uma única mudança torna novo o pedaço inteiro. Em um arquivo de poucos MB, como os da tabela, pode
  ser que nada fique igual. Em um dump SQL de 200 MB (64 MB com gzip) com 20 alterações, os pedaços de 1 MiB
  tinham 59% em comum com `zlib`, mas só 8,5% com `zlib-rs` no nível 6, que deixa mais alguns blocos
  diferentes. Para o rsync, foi 99,5% e 98,6%.
- Com o `lz4_flex`, use blocos encadeados, como no exemplo. Com blocos independentes, o arquivo fica 16%
  maior.
- O `zstd` tem uma opção própria, `CParameter::RSyncable`, com as features `experimental` e `zstdmt`. Com os
  arquivos da tabela no nível 3, o arquivo não cresce, e 8,9% e 32,2% ficam iguais. Com um `JobSize` de
  512 KiB, ele cresce 3%, e passam a ser 18,3% e 82,5%. Se isso basta para você, é mais simples do que usar
  frames.
- Com o `zstd` no nível 19, nada fica igual depois de uma mudança se você só fecha blocos. Com frames,
  funciona.
- Se puder, faça o backup sem comprimir e deixe isso para o restic ou o borg: eles encontram mais em comum.
- Não serve para nada se o arquivo for criptografado depois, ou se algo mudar em toda parte, como uma data em
  cada linha.
- Use sempre o mesmo compressor, versão, nível e `every`. Se um deles muda, tudo fica diferente daquela vez.
- Os cortes não vão mudar em nenhuma versão 1.x.

## Como é testado

- Os cortes são os mesmos de uma versão lenta em Python, que soma de novo os últimos 64 bytes a cada byte.
- Com dados aleatórios, não importa em quantas partes eles chegam, nem se o writer de baixo aceita só uma
  parte ou falha.
- Com gzip, lz4 e zstd: tudo pode ser lido de novo e, depois de cinco tipos de mudanças em uma tabela de
  100.000 linhas, menos de um oitavo do arquivo é novo.
- À mão, o `gzip`, o `pigz`, o `zstd` e o Python abriram os arquivos do exemplo.

## Método

A. Tridgell, [Efficient Algorithms for Sorting and
Synchronization](https://maths-people.anu.edu.au/~brent/pd/Tridgell-thesis.pdf), 1999, seção 4.4.2, com o hash
Gear de W. Xia e outros,
[FastCDC](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia), 2016. Não faz parte do
rsync, do gzip nem do pigz, e não tem nada do código deles.

## Versão mínima de Rust suportada

Rust 1.88. Ele não tem dependências.

## Como contribuir

Relatos de bugs, ideias e pull requests são bem-vindos. Leia primeiro o [CONTRIBUTING.md](../CONTRIBUTING.md)
e use as [Discussions](https://github.com/fernandodilland/rsyncable/discussions) para perguntas.

## Licença

O [rsyncable](https://github.com/fernandodilland/rsyncable) é distribuído sob a [licença MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
