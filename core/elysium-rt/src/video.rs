//! `game.video(name, x, y, w, h)`: an MP4 from the game's assets, played
//! natively (decision 30). Its pictures are H.264 (Baseline, what every
//! platform decodes) read with the `mp4` crate and decoded by OpenH264; its
//! sound is AAC, decoded by Symphonia once and mixed with the game's sounds.
//!
//! A video starts the first time it is drawn and follows the game's clock
//! (`game.time()`), not the wall clock: a slow frame shows a later picture,
//! and an offscreen capture always shows the same one.

use std::io::Cursor;

/// An MP4, opened: its pictures (presentation time in seconds, the H.264
/// data with start codes) and its sound.
pub(crate) struct Movie {
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    samples: Vec<(f64, Vec<u8>)>,
    next: usize,
    decoder: openh264::decoder::Decoder,
    /// Mono samples and their rate, if the file has sound.
    pub sound: Option<(Vec<f32>, u32)>,
}

const BASELINE: &str = "videos are H.264 Baseline with AAC sound in an MP4 (ffmpeg: -c:v libx264 -profile:v baseline -pix_fmt yuv420p -c:a aac)";

impl Movie {
    pub fn open(bytes: Vec<u8>) -> Result<Movie, String> {
        let size = bytes.len() as u64;
        let mut mp4 = mp4::Mp4Reader::read_header(Cursor::new(&bytes), size).map_err(|e| format!("not an MP4 file ({})", e))?;
        let (id, track) = mp4
            .tracks()
            .iter()
            .find(|(_, t)| matches!(t.media_type(), Ok(mp4::MediaType::H264)))
            .map(|(id, t)| (*id, t))
            .ok_or_else(|| format!("it has no H.264 pictures: {}", BASELINE))?;
        let (width, height) = (track.width() as u32, track.height() as u32);
        let scale = track.timescale().max(1) as f64;
        // Parameter sets first, then each sample's units with start codes
        // in place of their lengths.
        let mut head = Vec::new();
        for set in [track.sequence_parameter_set(), track.picture_parameter_set()] {
            let set = set.map_err(|e| format!("its H.264 settings can't be read ({})", e))?;
            head.extend_from_slice(&[0, 0, 0, 1]);
            head.extend_from_slice(set);
        }
        let count = track.sample_count();
        let mut samples = Vec::with_capacity(count as usize);
        let mut duration = 0.0f64;
        for n in 1..=count {
            let Some(s) = mp4.read_sample(id, n).map_err(|e| format!("a picture can't be read ({})", e))? else { continue };
            let at = (s.start_time as i64 + s.rendering_offset as i64) as f64 / scale;
            duration = duration.max((s.start_time + s.duration as u64) as f64 / scale);
            let mut data = if samples.is_empty() { head.clone() } else { Vec::new() };
            let mut rest: &[u8] = &s.bytes;
            while rest.len() >= 4 {
                let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
                if rest.len() < 4 + len {
                    break;
                }
                data.extend_from_slice(&[0, 0, 0, 1]);
                data.extend_from_slice(&rest[4..4 + len]);
                rest = &rest[4 + len..];
            }
            samples.push((at, data));
        }
        let decoder = openh264::decoder::Decoder::new().map_err(|e| format!("the H.264 decoder didn't start ({})", e))?;
        let sound = aac(bytes)?;
        Ok(Movie { width, height, duration, samples, next: 0, decoder, sound })
    }

    /// Decode up to time `t` (seconds into the video); the newest picture
    /// goes into `rgba`. False when there was nothing new.
    pub fn advance(&mut self, t: f64, rgba: &mut [u8]) -> Result<bool, String> {
        let mut fresh = false;
        while self.next < self.samples.len() && self.samples[self.next].0 <= t + 1e-6 {
            let data = std::mem::take(&mut self.samples[self.next].1);
            self.next += 1;
            for unit in openh264::nal_units(&data) {
                let picture = self.decoder.decode(unit).map_err(|e| format!("a picture can't be decoded ({}): {}", e, BASELINE))?;
                if let Some(yuv) = picture {
                    use openh264::formats::YUVSource;
                    let (w, h) = yuv.dimensions();
                    if w as u32 == self.width && h as u32 == self.height {
                        yuv.write_rgba8(rgba);
                        fresh = true;
                    }
                }
            }
        }
        Ok(fresh)
    }
}

/// The file's AAC sound as mono samples and their rate (None without one).
fn aac(bytes: Vec<u8>) -> Result<Option<(Vec<f32>, u32)>, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_AAC};
    use symphonia::core::formats::FormatReader;
    use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), MediaSourceStreamOptions::default());
    let mut format = symphonia::default::formats::IsoMp4Reader::try_new(stream, &Default::default())
        .map_err(|e| format!("its sound can't be read ({})", e))?;
    let Some(track) = format.tracks().iter().find(|t| t.codec_params.codec == CODEC_TYPE_AAC).cloned() else {
        return Ok(None);
    };
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("its sound can't be decoded ({})", e))?;
    let mut rate = track.codec_params.sample_rate.unwrap_or(44100);
    let mut out = Vec::new();
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track.id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let spec = *decoded.spec();
        rate = spec.rate;
        let channels = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        out.extend(buf.samples().chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32));
    }
    Ok(Some((out, rate)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    }

    #[test]
    fn plays_pictures_by_time_and_reads_the_sound() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/redblue.mp4")).unwrap();
        let mut m = Movie::open(bytes).unwrap();
        assert_eq!((m.width, m.height), (160, 120));
        assert!((m.duration - 2.0).abs() < 0.05, "{}", m.duration);
        let mut rgba = vec![0u8; (m.width * m.height * 4) as usize];
        assert!(m.advance(0.0, &mut rgba).unwrap());
        let [r, g, b] = pixel(&rgba, m.width, 80, 60);
        assert!(r > 200 && g < 60 && b < 60, "first second is red: {:?}", [r, g, b]);
        assert!(!m.advance(0.0, &mut rgba).unwrap(), "nothing new at the same time");
        assert!(m.advance(1.5, &mut rgba).unwrap());
        let [r, g, b] = pixel(&rgba, m.width, 80, 60);
        assert!(b > 200 && r < 60 && g < 60, "second second is blue: {:?}", [r, g, b]);
        let (sound, rate) = m.sound.unwrap();
        assert_eq!(rate, 44100);
        let secs = sound.len() as f64 / rate as f64;
        assert!((secs - 2.0).abs() < 0.1, "{} s of sound", secs);
    }

    #[test]
    fn says_what_a_video_must_be() {
        match Movie::open(b"not a video".to_vec()) {
            Err(e) => assert!(e.contains("not an MP4"), "{}", e),
            Ok(_) => panic!("text isn't a video"),
        }
    }
}
