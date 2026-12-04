use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;

const SAMPLE_RATE: u32 = 22_050;
const SFX_DIR: &str = "/tmp/daijiro-desk-sfx";

#[derive(Debug, Clone, Copy)]
pub enum Sfx {
    Start,
    Complete,
    Pet,
}

impl Sfx {
    fn filename(self) -> &'static str {
        match self {
            Sfx::Start => "start.wav",
            Sfx::Complete => "complete.wav",
            Sfx::Pet => "pet.wav",
        }
    }

    fn path(self) -> PathBuf {
        PathBuf::from(SFX_DIR).join(self.filename())
    }
}

pub fn init_sfx() {
    let _ = fs::create_dir_all(SFX_DIR);
    write_notes(Sfx::Start, &[(440.0, 50), (554.0, 55), (659.0, 80)], 0.15);
    write_notes(
        Sfx::Complete,
        &[(523.0, 65), (659.0, 65), (784.0, 65), (1046.0, 140)],
        0.17,
    );
    write_notes(Sfx::Pet, &[(660.0, 50), (880.0, 70)], 0.14);
}

pub fn play(sfx: Sfx, muted: bool) {
    if muted {
        return;
    }
    let path = sfx.path();
    thread::spawn(move || {
        for player in ["pw-play", "paplay", "aplay"] {
            if let Ok(status) = Command::new(player)
                .arg(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                && status.success()
            {
                return;
            }
        }
    });
}

fn write_notes(sfx: Sfx, notes: &[(f32, u32)], volume: f32) {
    let mut pcm: Vec<i16> = Vec::new();
    for &(freq, ms) in notes {
        let samples = (SAMPLE_RATE as u64 * ms as u64 / 1000) as usize;
        for i in 0..samples {
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = 1.0 - (i as f32 / samples as f32) * 0.45;
            let wave = if (t * freq * 2.0 * std::f32::consts::PI).sin() >= 0.0 {
                1.0
            } else {
                -1.0
            };
            pcm.push((wave * env * volume * i16::MAX as f32) as i16);
        }
    }
    let _ = fs::write(sfx.path(), encode_wav(&pcm));
}

fn encode_wav(samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}
