# The disc's formats

What the converter reads from Last Bronx (Sega Saturn, USA, MK-81078). Numbers are big-endian; `fixed` is 16.16; colors
are RGB555 with red in the low bits; 4-bit pixels have the high nibble first.

## The disc (`src/disc.rs`)

ISO 9660 whose directory is on track 1 (Mode 1) and whose files go on over track 2 (Mode 2). Tracks 3 to 24 are audio.

## LB.EXE (`src/exe.rs`)

The program, loaded at `0x0600d300`. Its tables, by address:

| Address | Content |
|---|---|
| `0x06053d5c` | 28 bytes a model, 3 models a fighter: +0 file name, +8 textures, +12 pictures, +16 palettes (offsets in it) |
| `src/fighter.rs`, `FIGHTERS` | a fighter's skeleton: 32 bytes a record, until a zero word |
| `0x060653c8` | 108 bytes an arena: +0 and +28 its files, +8 three backdrop maps, +40 the floor map, +60 three ground rows, +72 the floor's scale, +76 its origin, +96 its name |

A skeleton record: three object offsets (one a model), then at +16 the joint's offset (3 fixed), +28 the kind (2 a hinge
on Z, 3 free), +29 the parent, +31 the detail (1 costumes only, 2 metal model only). Records at one parent and offset
are alternatives (hands, faces, motion blur).

## Models, `F<n>1P.BIN` and the like (`src/fighter.rs`)

SGL `PDATA`: points, their count, polygons, their count, attributes. A point is 3 fixed. A polygon is 20 bytes: a normal
and four `i16` points, which may be negative: they stitch to points of the objects drawn before (pelvis, chest, thighs,
then the others in order). An attribute is 12 bytes: sides, sort, texture, mode, color, gouraud, direction (2 textured,
0x10 and 0x20 flipped). A texture is width, height, address, size; its pixels are 4-bit.

## Motions, `<fighter>_<bank>.BIN` (`src/motion.rs`)

Motions one after another, 4-byte aligned: `u8` position tracks (3, or 6 with a second weapon part), `u8` rotation tracks,
`u16` frames, at 60 a second.

- Positions: each track's length in words, then a fixed start and an `i16` step (times 16) a frame; `0x8000` is followed
  by a new fixed value.
- Rotations: each track's length in bytes, or a negative number that is the constant angle divided by 16. Then an `i16`
  start and an `i8` step (times 16) a frame; a byte outside -120..119 starts a 16-bit word, the angle divided by 16.

The root turns X, Z, Y, the other joints X, Y, Z.

## Arenas (`src/stage.rs`)

- Backdrops: +4 three pairs (first cell, count), +28 three controls, +40 three palette banks, +0x40 512 colors, +0x440
  the 4-bit 8x8 cells. A layer is 2048x512, in 64x64 pages of 16-bit entries.
- Floor: 256 colors, then 8-bit 16x16 characters from 0x200, and pages of 32x32 32-bit entries (bits 30, 31 flip).

## Pictures and effects (`src/media.rs`)

- Paintings: 256 colors, then 704x448 8-bit pixels.
- Menu graphics and emblems: the cell count, 4-bit 8x8 cells, a palette of any length, then pieces: width, height, 16-bit
  entries (low 10 bits the cell, bits 10 and 11 flip, high 4 bits the palette), each 4-byte aligned. Some files count
  cells from 1.
- `CMNSPR.BIN`: hit effects, 4-bit; textures at 0xf960, pictures at 0xfb08. Their palette was not found.

## Sound (`src/media.rs`)

- `SR_*.BIN` and speech such as `Y_01.BIN`: 16-bit samples without a header.
- `.SND`: SCSP tone banks (voices, layers of 32 bytes: start address, 8 or 16 bits, count), or sequences (not read). A
  fighter's (`JOE.SND`) has a sequence for each cry, then the bank with the cries.
- `.AVI`: Duck TrueMotion 1.
