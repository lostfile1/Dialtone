//! Playing sound files: MP3, Ogg Vorbis, FLAC and WAV.

use crate::{Source, RATE};
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

pub struct Song {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    rate: u32,
    channels: usize,
    /// decoded but not yet played, at the file's own rate, stereo
    ready: Vec<[f32; 2]>,
    /// how far between two of those we are
    at: f64,
}

struct Parts {
    reader: Box<dyn FormatReader>,
    track: u32,
    rate: u32,
    channels: usize,
    decoder: Box<dyn Decoder>,
}

fn parts(data: Arc<[u8]>) -> Result<Parts, String> {
    let e = |x: symphonia::core::errors::Error| x.to_string();
    let src = MediaSourceStream::new(Box::new(Cursor::new(data)), Default::default());
    let p = symphonia::default::get_probe().format(&Hint::new(), src, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default()).map_err(|_| "not a kind of song it knows".to_string())?;
    let reader = p.format;
    let t = reader.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("there is no sound in it")?;
    let rate = t.codec_params.sample_rate.filter(|r| (4000..=384_000).contains(r)).ok_or("its sample rate is not usable")?;
    let channels = t.codec_params.channels.map_or(2, |c| c.count());
    let decoder = symphonia::default::get_codecs().make(&t.codec_params, &DecoderOptions::default()).map_err(e)?;
    let track = t.id;
    Ok(Parts { reader, track, rate, channels, decoder })
}

/// Check that a file can be played, and find how long it is.
pub fn probe(data: Arc<[u8]>) -> Result<u32, String> {
    dtkeep::trouble::calmly(move || {
        let mut p = parts(data)?;
        let mut frames = 0u64;
        let mut heard = false;
        while let Ok(pk) = p.reader.next_packet() {
            if pk.track_id() != p.track {
                continue;
            }
            // the first few are decoded, to be sure it really is sound
            if !heard {
                heard = p.decoder.decode(&pk).is_ok_and(|d| d.frames() > 0);
            }
            frames += pk.dur();
        }
        if !heard {
            return Err("nothing in it could be played".into());
        }
        Ok((frames * 1000 / p.rate as u64).min(u32::MAX as u64) as u32)
    })
    .unwrap_or_else(|| Err("it is damaged".into()))
}

/// What a song says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub title: Option<String>,
    pub by: Option<String>,
    /// how long, if that can be told without reading all of it
    pub ms: Option<u32>,
}
pub fn about(p: &std::path::Path) -> About {
    use symphonia::core::meta::{MetadataRevision, StandardTagKey};
    let Ok(f) = std::fs::File::open(p) else { return About::default() };
    dtkeep::trouble::calmly(move || {
        let mut a = About::default();
        fn take(a: &mut About, r: &MetadataRevision) {
            for t in r.tags() {
                let v: String = t.value.to_string().chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect::<String>().trim().into();
                match t.std_key {
                    _ if v.is_empty() => {}
                    Some(StandardTagKey::TrackTitle) => a.title = Some(v),
                    Some(StandardTagKey::Artist) => a.by = Some(v),
                    _ => {}
                }
            }
        }
        let src = MediaSourceStream::new(Box::new(f), Default::default());
        if let Ok(mut p) = symphonia::default::get_probe().format(&Hint::new(), src, &FormatOptions::default(), &MetadataOptions::default()) {
            if let Some(m) = p.metadata.get().as_ref().and_then(|m| m.current()) {
                take(&mut a, m);
            }
            if let Some(m) = p.format.metadata().current() {
                take(&mut a, m);
            }
            let c = p.format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).map(|t| &t.codec_params);
            a.ms = c.and_then(|c| Some((c.n_frames? * 1000 / c.sample_rate.filter(|r| *r > 0)? as u64).min(u32::MAX as u64) as u32)).filter(|m| *m > 0);
        }
        a
    }).unwrap_or_default()
}

impl Song {
    pub fn open(data: Arc<[u8]>, from: Duration) -> Result<Song, String> {
        let p = parts(data)?;
        let mut s = Song { reader: p.reader, decoder: p.decoder, track: p.track, rate: p.rate, channels: p.channels, ready: vec![], at: 0.0 };
        if from > Duration::from_millis(300) {
            let to = SeekTo::Time { time: Time::new(from.as_secs(), from.subsec_nanos() as f64 / 1e9), track_id: Some(s.track) };
            let got = s.reader.seek(SeekMode::Accurate, to).map_err(|x| x.to_string())?;
            s.decoder.reset();
            // a file can only be entered at certain points; run up from
            // there to where we want to be
            let mut skip = got.required_ts.saturating_sub(got.actual_ts) as usize;
            while skip > 0 && s.more() {
                let n = skip.min(s.ready.len());
                s.ready.drain(..n);
                skip -= n;
            }
        }
        Ok(s)
    }

    /// Decode some more. False at the end.
    fn more(&mut self) -> bool {
        let mut bad = 0;
        loop {
            let Ok(pk) = self.reader.next_packet() else { return false };
            if pk.track_id() != self.track {
                continue;
            }
            match self.decoder.decode(&pk) {
                Ok(d) if d.frames() > 0 => {
                    self.channels = d.spec().channels.count().max(1);
                    let mut b = SampleBuffer::<f32>::new(d.capacity() as u64, *d.spec());
                    b.copy_interleaved_ref(d);
                    self.ready.extend(b.samples().chunks(self.channels).map(|c| [c[0], *c.get(1).unwrap_or(&c[0])]));
                    return true;
                }
                Ok(_) => {}
                Err(_) => {
                    bad += 1;
                    if bad > 200 {
                        return false;
                    }
                }
            }
        }
    }
}

impl Source for Song {
    fn fill(&mut self, out: &mut [f32]) -> bool {
        let step = self.rate as f64 / RATE as f64;
        let need = (self.at + step * (out.len() / 2) as f64) as usize + 2;
        while self.ready.len() < need && self.more() {}
        if self.ready.len() < 2 {
            return false;
        }
        for o in out.chunks_mut(2) {
            let i = self.at as usize;
            if i + 1 >= self.ready.len() {
                break;
            }
            let f = (self.at - i as f64) as f32;
            for (k, v) in o.iter_mut().enumerate() {
                let (a, b) = (self.ready[i][k], self.ready[i + 1][k]);
                // music files are mixed louder than our own tunes
                *v = (a + (b - a) * f).clamp(-1.0, 1.0) * 0.5;
            }
            self.at += step;
        }
        let used = (self.at as usize).min(self.ready.len());
        self.ready.drain(..used);
        self.at -= used as f64;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A WAV whose left channel counts up through the seconds.
    fn wav(secs: u32, rate: u32) -> Arc<[u8]> {
        let n = secs * rate;
        let mut w = b"RIFF".to_vec();
        w.extend((36 + n * 4).to_le_bytes());
        w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        w.extend(rate.to_le_bytes());
        w.extend((rate * 4).to_le_bytes());
        w.extend(b"\x04\0\x10\0data");
        w.extend((n * 4).to_le_bytes());
        for i in 0..n {
            w.extend(((i / rate) as i16 * 1000).to_le_bytes());
            w.extend(0i16.to_le_bytes());
        }
        w.into()
    }
    #[test]
    fn length_and_joining_midway() {
        for rate in [44_100, 22_050, 48_000] {
            let d = wav(10, rate);
            let ms = probe(d.clone()).unwrap();
            assert!((9_990..=10_010).contains(&ms), "{ms}");
            // joining at 6.5 seconds must land in the seventh second
            let mut s = Song::open(d, Duration::from_millis(6500)).unwrap();
            let mut o = [0.0; 200];
            assert!(s.fill(&mut o));
            let sec = o[100] / 0.5 * 32768.0 / 1000.0;
            assert!((sec - 6.0).abs() < 0.05, "at {rate}: {sec}");
            let mut n = 1;
            while s.fill(&mut o) {
                n += 1;
            }
            let left = n as f32 * 100.0 / RATE as f32;
            assert!((left - 3.5).abs() < 0.1, "at {rate}: {left}");
        }
    }
    #[test]
    fn rubbish_is_refused() {
        assert!(probe(vec![7u8; 5000].into()).is_err());
        assert!(probe(b"RIFF".to_vec().into()).is_err());
        assert!(probe(Vec::new().into()).is_err());
    }
}
