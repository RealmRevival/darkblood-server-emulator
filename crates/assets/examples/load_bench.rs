// SPDX-License-Identifier: AGPL-3.0-only

//! Repeated reads of bundled assets with a warm filesystem cache.
use darkblood_assets::GameData;
use std::{hint::black_box, io, path::Path, time::Instant};

fn main() -> io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let warmup = GameData::load(&dir)?;
    println!(
        "Bundled assets ({} opcodes, {} monsters)",
        warmup.opcodes.len(),
        warmup.world.monsters.len()
    );
    drop(warmup);
    let mut samples = Vec::with_capacity(11);
    for _ in 0..11 {
        let start = Instant::now();
        let data = black_box(GameData::load(&dir)?);
        samples.push(start.elapsed());
        drop(data);
    }
    samples.sort_unstable();
    println!(
        "GameData::load over 11 warm runs, excluding drop. Median {:?}, min {:?}, max {:?}.",
        samples[5], samples[0], samples[10]
    );
    Ok(())
}
