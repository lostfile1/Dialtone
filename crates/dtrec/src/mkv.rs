//! Writing a Matroska file as it comes: pictures as JPEG, sound as plain
//! samples. What was written can be played even if the end never came.

use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};

pub const RATE: u32 = 44_100;

fn size(n: u64) -> Vec<u8> {
    // eight bytes always, so that it need not be known how long it gets
    (0x0100_0000_0000_0000 | n).to_be_bytes().to_vec()
}
fn id(id: u32) -> Vec<u8> {
    let b = id.to_be_bytes();
    b[b.iter().position(|x| *x != 0).unwrap_or(3)..].to_vec()
}
fn el(i: u32, body: &[u8]) -> Vec<u8> {
    [id(i), size(body.len() as u64), body.to_vec()].concat()
}
fn num(i: u32, n: u64) -> Vec<u8> {
    el(i, &n.to_be_bytes())
}
const UNKNOWN: [u8; 8] = [1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];

pub struct Mkv {
    f: BufWriter<File>,
    /// where the length goes when it is known
    long_at: u64,
    cluster: Option<u64>,
    last: u64,
}

impl Mkv {
    pub fn new(f: File, w: u32, h: u32, sound: bool) -> io::Result<Mkv> {
        let mut f = BufWriter::with_capacity(1 << 20, f);
        let head = [num(0x4286, 1), num(0x42f7, 1), num(0x42f2, 4), num(0x42f3, 8), el(0x4282, b"matroska"), num(0x4287, 4), num(0x4285, 2)].concat();
        f.write_all(&el(0x1a45_dfa3, &head))?;
        f.write_all(&id(0x1853_8067))?;
        f.write_all(&UNKNOWN)?;
        let info = [num(0x2a_d7b1, 1_000_000), el(0x4d80, b"Dialtone"), el(0x5741, b"Dialtone")].concat();
        let long = el(0x4489, &0f64.to_be_bytes());
        f.write_all(&el(0x1549_a966, &[info, long].concat()))?;
        let long_at = f.stream_position()? - 8;
        let video = [num(0xb0, w as u64), num(0xba, h as u64)].concat();
        let mut tracks = el(0xae, &[num(0xd7, 1), num(0x73c5, 1), num(0x83, 1), num(0x9c, 0), el(0x86, b"V_MJPEG"), el(0xe0, &video)].concat());
        if sound {
            let audio = [el(0xb5, &(RATE as f64).to_be_bytes()), num(0x9f, 2), num(0x6264, 16)].concat();
            tracks.extend(el(0xae, &[num(0xd7, 2), num(0x73c5, 2), num(0x83, 2), num(0x9c, 0), el(0x86, b"A_PCM/INT/LIT"), el(0xe1, &audio)].concat()));
        }
        f.write_all(&el(0x1654_ae6b, &tracks))?;
        Ok(Mkv { f, long_at, cluster: None, last: 0 })
    }
    /// One picture, or some sound, for a time in thousandths of a second.
    pub fn put(&mut self, track: u8, at: u64, data: &[u8]) -> io::Result<()> {
        let from = match self.cluster {
            Some(c) if at < c + 5000 && at + 5000 > c => c,
            _ => {
                // each group is as long as it is said to be, so the one
                // before is closed by the next beginning
                self.f.write_all(&id(0x1f43_b675))?;
                self.f.write_all(&UNKNOWN)?;
                self.f.write_all(&num(0xe7, at))?;
                self.cluster = Some(at);
                at
            }
        };
        let rel = (at as i64 - from as i64) as i16;
        self.f.write_all(&id(0xa3))?;
        self.f.write_all(&size(data.len() as u64 + 4))?;
        self.f.write_all(&[0x80 | track])?;
        self.f.write_all(&rel.to_be_bytes())?;
        self.f.write_all(&[0x80])?;
        self.f.write_all(data)?;
        self.last = self.last.max(at);
        Ok(())
    }
    pub fn end(mut self) -> io::Result<()> {
        self.f.flush()?;
        let mut f = self.f.into_inner().map_err(|e| e.into_error())?;
        f.seek(SeekFrom::Start(self.long_at))?;
        f.write_all(&(self.last as f64).to_be_bytes())?;
        f.sync_all()
    }
}
