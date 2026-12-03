use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;

const SAMPLE_RATE: u32 = 22_050;
const SFX_DIR: &str = "/tmp/daijiro-desk-sfx";

#[derive(Debug, Clone, Copy)]
pub enum Sfx {
    Pet,
    Wake,
    Slump,
    Nudge,
    Celebrate,
    Eat,
    PopIn,
    PopOut,
    Angry,
}

impl Sfx {
    fn filename(self) -> &'static str {
        match self {
            Sfx::Pet => "pet.wav",
            Sfx::Wake => "wake.wav",
            Sfx::Slump => "slump.wav",
            Sfx::Nudge => "nudge.wav",
            Sfx::Celebrate => "celebrate.wav",
            Sfx::Eat => "eat.wav",
            Sfx::PopIn => "pop_in.wav",
            Sfx::PopOut => "pop_out.wav",
            Sfx::Angry => "angry.wav",
        }
    }

    fn path(self) -> PathBuf {
        PathBuf::from(SFX_DIR).join(self.filename())
    }
}

pub fn init_sfx() {
    let _ = fs::create_dir_all(SFX_DIR);

    write_notes(
        Sfx::Pet,
        &[(1046.5, 55, 0.16), (1318.5, 55, 0.16), (1568.0, 95, 0.14)],
        Wave::Triangle,
    );
    write_notes(
        Sfx::Wake,
        &[(784.0, 65, 0.15), (1046.5, 110, 0.16)],
        Wave::SquareSoft,
    );
    write_notes(
        Sfx::Slump,
        &[(659.25, 90, 0.12), (523.25, 130, 0.11)],
        Wave::Triangle,
    );
    write_notes(
        Sfx::Nudge,
        &[(880.0, 65, 0.14), (0.0, 45, 0.0), (880.0, 85, 0.14)],
        Wave::SquareSoft,
    );
    write_notes(
        Sfx::Celebrate,
        &[
            (1046.5, 70, 0.15),
            (1318.5, 70, 0.15),
            (1568.0, 75, 0.15),
            (2093.0, 160, 0.14),
        ],
        Wave::Triangle,
    );
    write_notes(
        Sfx::Eat,
        &[
            (587.3, 45, 0.15),
            (0.0, 25, 0.0),
            (784.0, 45, 0.15),
            (0.0, 25, 0.0),
            (1174.7, 90, 0.16),
        ],
        Wave::SquareSoft,
    );
    write_notes(
        Sfx::PopIn,
        &[(523.25, 45, 0.14), (784.0, 50, 0.15), (1318.5, 80, 0.16)],
        Wave::Triangle,
    );
    write_notes(
        Sfx::PopOut,
        &[(987.7, 45, 0.13), (659.25, 50, 0.12), (440.0, 70, 0.11)],
        Wave::Triangle,
    );
    // Daijiro bravinho cobrando lembrete: grunhidinho 8-bit impaciente!
    write_notes(
        Sfx::Angry,
        &[
            (440.0, 55, 0.17),
            (0.0, 25, 0.0),
            (392.0, 55, 0.17),
            (0.0, 25, 0.0),
            (330.0, 110, 0.18),
        ],
        Wave::SquareSoft,
    );
}

pub fn play(sfx: Sfx, muted: bool) {
    if muted {
        return;
    }
    let path = sfx.path();
    thread::spawn(move || {
        for player in ["pw-play", "paplay", "aplay"] {
            let status = Command::new(player)
                .arg(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if let Ok(s) = status {
                if s.success() {
                    return;
                }
            }
        }
    });
}

#[derive(Clone, Copy)]
enum Wave {
    Triangle,
    SquareSoft,
}

fn write_notes(sfx: Sfx, notes: &[(f32, u32, f32)], wave: Wave) {
    let mut samples: Vec<i16> = Vec::new();
    for &(freq, dur_ms, vol) in notes {
        let count = (SAMPLE_RATE as u64 * dur_ms as u64 / 1000) as usize;
        for i in 0..count {
            if freq <= 0.0 {
                samples.push(0);
                continue;
            }
            let t = i as f32 / SAMPLE_RATE as f32;
            let phase = (t * freq).fract();
            let progress = i as f32 / count.max(1) as f32;
            let attack = (i as f32 / 80.0).min(1.0);
            let release = ((1.0 - progress) * 3.5).min(1.0);
            let env = attack * release;

            let raw = match wave {
                Wave::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
                Wave::SquareSoft => {
                    let sq = if phase < 0.25 { 1.0 } else { -0.5 };
                    let tri = 1.0 - 4.0 * (phase - 0.5).abs();
                    sq * 0.45 + tri * 0.55
                }
            };

            let val = (raw * vol * env * i16::MAX as f32).clamp(i16::MIN as f32, i16::MAX as f32);
            samples.push(val as i16);
        }
    }
    let wav = encode_wav(&samples, SAMPLE_RATE);
    let _ = fs::write(sfx.path(), wav);
}

fn encode_wav(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut buf = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}
