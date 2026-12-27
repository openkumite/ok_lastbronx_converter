//! LB.EXE tables, addressed as the game sees them in memory.
use crate::bytes::*;
use anyhow::{Context, Result, ensure};

pub struct Exe(pub Vec<u8>);

impl Exe {
    const BASE: usize = 0x0600_d300;

    pub fn o(address: usize) -> usize {
        address.wrapping_sub(Self::BASE)
    }
    pub fn word(&self, address: usize) -> Result<usize> {
        word(&self.0, Self::o(address))
    }
    pub fn fixed(&self, address: usize) -> Result<f32> {
        fixed(&self.0, Self::o(address))
    }
    /// The text a pointer at `address` leads to.
    pub fn text(&self, address: usize) -> Result<String> {
        let tail = self.0.get(Self::o(self.word(address)?)..).context("a name is outside LB.EXE")?;
        let text: Vec<u8> = tail.iter().copied().take(64).take_while(|b| *b != 0).collect();
        ensure!(text.len() < 64, "a name has no end");
        Ok(String::from_utf8_lossy(&text).into_owned())
    }
}
