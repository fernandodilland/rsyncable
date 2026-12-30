# rsyncable

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · **Français** · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![crates.io downloads](https://img.shields.io/crates/d/rsyncable?style=social&logo=rust)](https://crates.io/crates/rsyncable)
[![docs.rs](https://img.shields.io/docsrs/rsyncable?style=social&logo=docsdotrs)](https://docs.rs/rsyncable)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/rsyncable/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/rsyncable/actions/workflows/ci.yml)

Des fichiers compressés qui changent peu quand leur contenu change peu, pour que rsync n'ait pas à les
recopier en entier, et que restic ou borg stockent moins.

Si vous ajoutez une ligne au début d'un fichier et que vous le compressez de nouveau, presque tout le fichier
compressé est différent. `gzip --rsyncable` et `pigz -R` l'évitent : ils ferment un bloc à des endroits qui
dépendent du contenu, si bien qu'après un changement, les blocs redeviennent vite identiques. Ce crate fait la
même chose avec le compresseur que vous utilisez déjà. Le résultat est un fichier normal, que n'importe quel
programme peut ouvrir.

## Utilisation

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

Il fonctionne avec n'importe quel `Write` qui ferme un bloc quand on lui demande un `flush`. Il place un point
de coupure tous les 8 Kio en moyenne, et `every` change cette valeur.

`zstd` regarde plusieurs mégaoctets en arrière, et fermer un bloc ne suffit pas. Dans ce cas, commencez une
autre frame à chaque point de coupure. `Cuts` dit seulement où ils sont, et sert aussi pour un compresseur qui
n'est pas un `Write`, comme ceux de tokio :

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

## Ce qui reste identique

Le code source de [libsqlite3-sys](https://crates.io/crates/libsqlite3-sys), un fichier tar de 11 Mo, dans
trois versions consécutives. Voici quelle part du nouveau fichier compressé était déjà dans l'ancien, par
blocs de 4 Kio comme rsync ([edits.rs](../examples/edits.rs)) :

| | Taille | 0.39.0 → 0.39.1 | 0.39.1 → 0.40.0 |
|---|---:|---:|---:|
| gzip 6 | 2 792 559 | 2,0 % | 2,4 % |
| gzip 6, avec points de coupure | 2 841 183 (+1,7 %) | **82,7 %** | **93,5 %** |
| gzip 9 | 2 759 425 | 4,8 % | 6,9 % |
| gzip 9, avec points de coupure | 2 807 889 (+1,8 %) | **85,3 %** | **96,5 %** |
| lz4 | 4 517 971 | 58,7 % | 82,5 % |
| lz4, avec points de coupure | 4 532 384 (+0,3 %) | **66,3 %** | **97,0 %** |
| zstd 3 | 2 720 013 | 0,6 % | 0,1 % |
| zstd 3, avec des frames | 3 069 128 (+12,8 %) | **73,9 %** | **97,4 %** |
| Pour comparer, `gzip -6 --rsyncable` | 2 866 171 | 86,3 % | 96,5 % |
| Pour comparer, `pigz -6 -R` | 2 820 102 | 84,1 % | 96,3 % |

## Avant de l'utiliser

- **Le choix du compresseur compte.** Avec `flate2`, utilisez sa fonctionnalité `zlib-rs`, comme dans le
  tableau, ou `zlib`. Avec `rust_backend`, les mêmes fichiers n'ont que 50,3 % et 64,9 % en commun.
- **restic et borg ont besoin de plus que rsync.** Ils découpent un fichier en morceaux de 1 ou 2 Mio en
  moyenne, et un seul changement rend nouveau tout le morceau. Dans un fichier de quelques Mo, comme ceux du
  tableau, il se peut que rien ne reste identique. Dans un dump SQL de 200 Mo (64 Mo avec gzip) avec 20
  modifications, les morceaux de 1 Mio avaient 59 % en commun avec `zlib`, mais seulement 8,5 % avec `zlib-rs`
  au niveau 6, qui laisse quelques blocs différents de plus. Pour rsync, c'était 99,5 % et 98,6 %.
- Avec `lz4_flex`, utilisez des blocs liés, comme dans l'exemple. Avec des blocs indépendants, le fichier est
  16 % plus gros.
- `zstd` a sa propre option, `CParameter::RSyncable`, avec les fonctionnalités `experimental` et `zstdmt`.
  Avec les fichiers du tableau au niveau 3, le fichier ne grossit pas, et 8,9 % et 32,2 % restent identiques.
  Avec un `JobSize` de 512 Kio, il grossit de 3 %, et on passe à 18,3 % et 82,5 %. Si cela vous suffit, c'est
  plus simple que les frames.
- Avec `zstd` au niveau 19, rien ne reste identique après un changement si vous ne faites que fermer des
  blocs. Avec des frames, cela fonctionne.
- Si vous le pouvez, faites la sauvegarde sans compresser, et laissez restic ou borg s'en charger : ils
  trouvent plus de données en commun.
- Il ne sert à rien si le fichier est chiffré ensuite, ou si quelque chose change partout, comme une date à
  chaque ligne.
- Utilisez toujours le même compresseur, la même version, le même niveau et le même `every`. Si l'un d'eux
  change, tout est différent cette fois-là.
- Les points de coupure ne changeront dans aucune version 1.x.

## Comment il est testé

- Les points de coupure sont les mêmes que ceux d'une version lente en Python, qui additionne de nouveau les
  64 derniers octets à chaque octet.
- Avec des données aléatoires, peu importe en combien de parties elles arrivent, ou si le writer du dessous
  n'en accepte qu'une partie ou échoue.
- Avec gzip, lz4 et zstd : tout peut être relu, et après cinq sortes de changements dans une table de 100 000
  lignes, moins d'un huitième du fichier est nouveau.
- À la main, `gzip`, `pigz`, `zstd` et Python ont ouvert les fichiers de l'exemple.

## Méthode

A. Tridgell, [Efficient Algorithms for Sorting and
Synchronization](https://maths-people.anu.edu.au/~brent/pd/Tridgell-thesis.pdf), 1999, section 4.4.2, avec le
hachage Gear de W. Xia et d'autres auteurs,
[FastCDC](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia), 2016. Il ne fait pas
partie de rsync, de gzip ni de pigz, et ne contient rien de leur code.

## Version minimale de Rust prise en charge

Rust 1.88. Il n'a aucune dépendance.

## Contribuer

Les signalements de bugs, les idées et les pull requests sont les bienvenus. Lisez d'abord
[CONTRIBUTING.md](../CONTRIBUTING.md), et utilisez les
[Discussions](https://github.com/fernandodilland/rsyncable/discussions) pour vos questions.

## Licence

[rsyncable](https://github.com/fernandodilland/rsyncable) est distribué sous la [licence MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
