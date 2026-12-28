//! Write the jukebox's tunes out as WAV files: cargo run --example render DIR
use std::io::Write;

fn main() -> std::io::Result<()> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    for (id, pcm) in dtsound::tunes() {
        let n = pcm.len() as u32 * 2;
        let mut w = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/{id}.wav"))?);
        w.write_all(b"RIFF")?;
        w.write_all(&(36 + n).to_le_bytes())?;
        w.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0")?;
        w.write_all(&dtsound::RATE.to_le_bytes())?;
        w.write_all(&(dtsound::RATE * 4).to_le_bytes())?;
        w.write_all(b"\x04\0\x10\0data")?;
        w.write_all(&n.to_le_bytes())?;
        for v in pcm {
            w.write_all(&((v.clamp(-1.0, 1.0) * 32000.0) as i16).to_le_bytes())?;
        }
    }
    Ok(())
}
