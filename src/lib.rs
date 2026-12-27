//! Last Bronx (Sega Saturn, USA, MK-81078) converted into a pack: the disc's files (`disc`), the tables of its program
//! (`exe`), the fighters (`fighter`) with their motions (`motion`), the arenas (`stage`), and the sounds and pictures
//! (`media`), written as glb (`glb`), PNG, WAV and FLAC through `ok_converter_common::io::Vfs` (`pack`); `main` is the
//! command line. The formats: docs/FORMATS.md.
//!
//! Everything on the disc is big-endian and untrusted: a read outside the data is an error, never a panic.

pub mod bytes;
pub mod disc;
pub mod exe;
pub mod fighter;
pub mod glb;
pub mod media;
pub mod motion;
pub mod pack;
pub mod pixels;
pub mod stage;
