use std::io::Cursor;

use lewton::inside_ogg::OggStreamReader;

pub const MAX_SAMPLE_VALUES: usize = 1 << 24;
const MIN_RATE: u32 = 4_000;
const MAX_RATE: u32 = 192_000;

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("vorbis: {0}")]
    Vorbis(#[from] lewton::VorbisError),
    #[error("unsupported audio: {0}")]
    Unsupported(&'static str),
}

#[derive(Debug, Clone)]
pub struct Sample {
    pub rate: u32,
    pub channels: u8,
    pub data: Vec<i16>,
}

impl Sample {
    pub fn frames(&self) -> usize {
        self.data.len() / usize::from(self.channels)
    }
}

fn check_format(channels: u8, rate: u32) -> Result<(), DecodeError> {
    if !(1..=2).contains(&channels) {
        return Err(DecodeError::Unsupported("only mono and stereo"));
    }
    if !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return Err(DecodeError::Unsupported("sample rate out of range"));
    }
    Ok(())
}

pub fn decode(bytes: &[u8]) -> Result<Sample, DecodeError> {
    let mut reader = OggStreamReader::new(Cursor::new(bytes))?;
    let channels = reader.ident_hdr.audio_channels;
    let rate = reader.ident_hdr.audio_sample_rate;
    check_format(channels, rate)?;
    let mut data = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl()? {
        if data.len() + packet.len() > MAX_SAMPLE_VALUES {
            return Err(DecodeError::Unsupported("sound is too long"));
        }
        data.extend_from_slice(&packet);
    }
    Ok(Sample {
        rate,
        channels,
        data,
    })
}

const WAV_PCM: u16 = 1;
const WAV_FLOAT: u16 = 3;
const WAV_EXTENSIBLE: u16 = 0xfffe;

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Decodes a RIFF WAVE file with 8, 16, 24 or 32 bit integer or 32 bit float samples, mono or stereo.
pub fn decode_wav(bytes: &[u8]) -> Result<Sample, DecodeError> {
    let bad = DecodeError::Unsupported("not a usable wav file");
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(bad);
    }
    let mut format = None;
    let mut data = None;
    let mut at = 12;
    while let (Some(id), Some(size)) = (bytes.get(at..at + 4), le32(bytes, at + 4)) {
        let start = at + 8;
        let end = start.saturating_add(size as usize).min(bytes.len());
        match id {
            b"fmt " => {
                let mut tag = le16(bytes, start).ok_or(DecodeError::Unsupported("wav header"))?;
                if tag == WAV_EXTENSIBLE {
                    tag = le16(bytes, start + 24).unwrap_or(0);
                }
                format = Some((
                    tag,
                    le16(bytes, start + 2).unwrap_or(0),
                    le32(bytes, start + 4).unwrap_or(0),
                    le16(bytes, start + 14).unwrap_or(0),
                ));
            }
            b"data" => {
                data = Some(&bytes[start.min(end)..end]);
                break;
            }
            _ => {}
        }
        at = end + (size as usize & 1);
    }
    let ((tag, channels, rate, bits), data) = format.zip(data).ok_or(bad)?;
    let channels = u8::try_from(channels).unwrap_or(0);
    check_format(channels, rate)?;
    let width = usize::from(bits / 8);
    if !matches!((tag, bits), (WAV_PCM, 8 | 16 | 24 | 32) | (WAV_FLOAT, 32)) {
        return Err(DecodeError::Unsupported("wav sample format"));
    }
    if data.len() / width > MAX_SAMPLE_VALUES {
        return Err(DecodeError::Unsupported("sound is too long"));
    }
    let samples = data.chunks_exact(width).map(|chunk| match (tag, bits) {
        (WAV_PCM, 8) => (i16::from(chunk[0]) - 128) << 8,
        (WAV_PCM, 16) => i16::from_le_bytes([chunk[0], chunk[1]]),
        (WAV_PCM, 24) => i16::from_le_bytes([chunk[1], chunk[2]]),
        (WAV_PCM, _) => i16::from_le_bytes([chunk[2], chunk[3]]),
        _ => {
            let value = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
        }
    });
    let mut data: Vec<i16> = samples.collect();
    data.truncate(data.len() - data.len() % usize::from(channels));
    Ok(Sample {
        rate,
        channels,
        data,
    })
}

/// Decodes a sound file by what it is: a RIFF WAVE file, else Ogg Vorbis.
pub fn decode_any(bytes: &[u8]) -> Result<Sample, DecodeError> {
    if bytes.starts_with(b"RIFF") {
        decode_wav(bytes)
    } else {
        decode(bytes)
    }
}

pub struct OggStream {
    reader: OggStreamReader<Cursor<Vec<u8>>>,
    pub rate: u32,
    pub channels: u8,
}

impl OggStream {
    pub fn open(bytes: Vec<u8>) -> Result<Self, DecodeError> {
        let reader = OggStreamReader::new(Cursor::new(bytes))?;
        let channels = reader.ident_hdr.audio_channels;
        let rate = reader.ident_hdr.audio_sample_rate;
        check_format(channels, rate)?;
        Ok(Self {
            reader,
            rate,
            channels,
        })
    }

    pub fn next_packet(&mut self) -> Result<Option<Vec<i16>>, DecodeError> {
        Ok(self.reader.read_dec_packet_itl()?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const MONO: &[u8] = include_bytes!("../tests/fixtures/sine-mono.ogg");
    const STEREO: &[u8] = include_bytes!("../tests/fixtures/sine-stereo.ogg");

    #[test]
    fn decodes_mono_fixture() {
        let sample = decode(MONO).unwrap();
        assert_eq!((sample.rate, sample.channels), (22_050, 1));
        let expected = 11_025usize;
        assert!(sample.frames().abs_diff(expected) < 2_048);
        let peak = sample.data.iter().map(|v| v.unsigned_abs()).max().unwrap();
        assert!(peak > 4_000, "peak {peak}");
    }

    #[test]
    fn decodes_stereo_fixture_interleaved() {
        let sample = decode(STEREO).unwrap();
        assert_eq!((sample.rate, sample.channels), (44_100, 2));
        assert_eq!(sample.data.len() % 2, 0);
        assert!(sample.frames().abs_diff(13_230) < 2_048);
    }

    #[test]
    fn streams_the_same_samples() {
        let whole = decode(STEREO).unwrap();
        let mut stream = OggStream::open(STEREO.to_vec()).unwrap();
        let mut joined = Vec::new();
        while let Some(packet) = stream.next_packet().unwrap() {
            joined.extend(packet);
        }
        assert_eq!(joined, whole.data);
    }

    fn wav(tag: u16, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let width = bits / 8;
        let mut out = b"RIFF".to_vec();
        out.extend((36 + data.len() as u32).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(tag.to_le_bytes());
        out.extend(channels.to_le_bytes());
        out.extend(8_000u32.to_le_bytes());
        out.extend((8_000 * u32::from(channels) * u32::from(width)).to_le_bytes());
        out.extend((channels * width).to_le_bytes());
        out.extend(bits.to_le_bytes());
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    #[test]
    fn decodes_wav_of_each_width() {
        let sixteen = decode_any(&wav(1, 1, 16, &[0x00, 0x40, 0x00, 0xc0])).unwrap();
        assert_eq!((sixteen.rate, sixteen.channels), (8_000, 1));
        assert_eq!(sixteen.data, [0x4000, -0x4000]);
        assert_eq!(
            decode_wav(&wav(1, 1, 8, &[128, 255])).unwrap().data,
            [0, 127 << 8]
        );
        assert_eq!(
            decode_wav(&wav(1, 2, 24, &[0, 0x00, 0x20, 0, 0x00, 0xe0]))
                .unwrap()
                .data,
            [0x2000, -0x2000]
        );
        assert_eq!(
            decode_wav(&wav(1, 1, 32, &[0, 0, 0, 0x10])).unwrap().data,
            [0x1000]
        );
        let float = decode_wav(&wav(
            3,
            1,
            32,
            &[&0.5f32.to_le_bytes()[..], &2.0f32.to_le_bytes()].concat(),
        ))
        .unwrap();
        assert_eq!(float.data, [16_383, i16::MAX]);
    }

    #[test]
    fn refuses_odd_wav_files() {
        assert!(decode_wav(b"RIFF").is_err());
        assert!(decode_wav(&wav(2, 1, 4, &[0, 0])).is_err());
        assert!(decode_wav(&wav(1, 6, 16, &[0; 12])).is_err());
        assert!(decode_wav(&wav(1, 1, 16, &[])).unwrap().data.is_empty());
        let mut cut = wav(1, 1, 16, &[1, 2, 3, 4]);
        cut.truncate(cut.len() - 1);
        assert_eq!(decode_wav(&cut).unwrap().data.len(), 1);
        assert!(decode_any(MONO).is_ok());
    }

    #[test]
    fn rejects_garbage_and_truncated_files() {
        assert!(decode(b"not ogg at all").is_err());
        assert!(decode(&[]).is_err());
        assert!(decode(&MONO[..60]).is_err());
        assert!(OggStream::open(vec![1, 2, 3]).is_err());
    }
}
