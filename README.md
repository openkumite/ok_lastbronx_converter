# ok_lastbronx_converter

Converts your own Last Bronx disc (Sega Saturn, USA, MK-81078) into a pack of its fighters, arenas, animations, pictures,
sounds and movies in modern formats (glTF, PNG, FLAC, WAV), for OpenKumite (an open-source 3D fighting game engine, a
separate project), with an offline HTML5 gallery to look at them.

> **Unofficial.** ok_lastbronx_converter is not affiliated with, endorsed or sponsored by Sega. Last Bronx is a trademark
> of its owner. This repository contains no game data: you need your own legally obtained disc, which the converter reads
> on your computer. Do not ask for, or share, game files here.

## Use

```sh
cargo run --release -- gallery "Last Bronx (USA).cue" out   # the pack and its gallery, about 650 MB
cargo run --release -- pack DISC out                        # the pack alone
cargo run --release -- gallery out                          # the gallery of a pack made before
cargo run --release -- list DISC                            # the disc's files and sizes
```

Then open `out/index.html` with a double-click: it needs no server. The gallery's movies need
[FFmpeg](https://ffmpeg.org) with H.264 (libx264) and AAC; the pack needs nothing.

DISC is any image `ok_converter_common` reads that keeps the CD audio: `.cue` / `.bin`, `.chd`, or one in a `.zip` or
`.7z`. The output folder is emptied first; one that holds anything but a finished pack of this game is refused.

## The pack

| Path | Content |
|---|---|
| `manifest.json` | `{"pack": "lastbronx", "format", "source", "fingerprint", ...}` and the lists of what follows, written last |
| `assets/models/*.glb` | a fighter's costume 1, costume 2 or gray metal model: skinned, with its texture and every motion |
| `assets/arenas/*` | an arena as `.glb`, and its floor, ceiling and backdrops as PNG |
| `assets/textures`, `images`, `vfx` | the fighters' textures; paintings, gang emblems, menu graphics, move names; hit effects |
| `assets/music` | the CD audio, FLAC |
| `assets/voices`, `sfx` | speech and the sound banks' samples, WAV |
| `assets/movies` | the opening and the endings, the disc's own TrueMotion AVI |
| `assets/raw` | the disc's other files |

The USA disc gives 9 fighters (27 models, 1 618 motions), 9 arenas, 22 tracks, 10 movies, 64 voices, 117 sound samples and
52 pictures. The fields are in [src/pack.rs](src/pack.rs), the disc's formats in [docs/FORMATS.md](docs/FORMATS.md).

Clips are named by motion bank and position, as the disc has no names for them: `BAS_012` is a fighter's move 12,
`BOK_003` a throw or scene with Kurosawa, `END_000` the ending.

The pack is the same bytes with any number of threads; float maths beyond the basic operations goes through a pinned
`libm`, for the same bytes on every platform.

## As a library

For a pak builder (`ok_*_pak_builder`), without this crate's command line:

```toml
ok_lastbronx_converter = { git = "https://github.com/openkumite/ok_lastbronx_converter", branch = "main" }
```

```rust
pack::convert(&ctx, &disc)?; // ok_converter_common's io::Ctx and disc::Disc, opened whole: the music is on its audio tracks
```

It writes through `ok_converter_common::io::Vfs` (`io::Without` leaves parts out, such as `assets/raw`), starts no thread
when `Ctx::jobs` is 1, and compiles for `wasm32-unknown-unknown`.

## Not done yet

- Move data (damage, frames, cancels), hit volumes, AI, cameras and sound sequences: not decoded.
- Title and character select screens, options text and the select screen's models: only in `assets/raw`.
- The effects' colors: the sprites are shades of gray by color number.
- Arenas are flat layers in the game: the distance of the backdrops was chosen for the view, and the floor pages of
  Radical Parking Lot were arranged by eye (one page is unused).
- The rate of voices and sound samples is not in the files: 11,025 Hz fits the voices' pitch and the sequences' notes.
- Only the resting face and hands of each fighter, and not the weapons' motion blur shapes. Clips that hold a scene
  partner's half move the body, not the weapon.
- Other releases of the game (Japan, Europe, arcade, PC).

## Checks

`sh check.sh` runs formatting, clippy, the tests and `cargo deny`; the git hooks and CI run it. The library has no
`unsafe`, and clippy denies `unwrap`, `expect`, `panic!` and unchecked indexing in it: the disc is untrusted data. The
tests that need the disc do nothing without it:

```sh
LASTBRONX_DISC="/path/to/Last Bronx (USA).cue" sh check.sh   # also: the whole disc, 1 thread and 4, and damaged files
```

## Releases

A tag `vX.Y.Z` (Cargo.toml's version) publishes a release: `lastbronx_convert` for Linux (amd64, arm64), Windows and
macOS (universal), with SHA256SUMS (`.github/workflows/release.yml`).

## License

MIT ([LICENSE](LICENSE)). The repository contains no data from Last Bronx.
