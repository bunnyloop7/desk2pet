use std::f32::consts::TAU;

use pet_core::{PetSpecies, SoundCue};

pub const SAMPLE_RATE: u32 = 22_050;

fn envelope(t: f32, duration: f32, attack: f32) -> f32 {
    if t <= 0.0 || t >= duration {
        return 0.0;
    }
    let up = (t / attack.max(0.001)).min(1.0);
    let down = ((duration - t) / (duration - attack).max(0.001)).clamp(0.0, 1.0);
    let smooth = |x: f32| x * x * (3.0 - 2.0 * x);
    smooth(up) * smooth(down)
}

#[derive(Clone, Copy)]
struct Tone {
    start_s: f32,
    duration_s: f32,
    f0: f32,
    f1: f32,
    amp: f32,
    harmonic2: f32,
    am_hz: f32,
}

fn push_tone(out: &mut Vec<f32>, tone: Tone) {
    let start = (tone.start_s * SAMPLE_RATE as f32).round() as usize;
    let count = (tone.duration_s * SAMPLE_RATE as f32).round() as usize;
    if out.len() < start + count {
        out.resize(start + count, 0.0);
    }
    let mut phase = 0.0_f32;
    let dt = 1.0 / SAMPLE_RATE as f32;
    for i in 0..count {
        let t = i as f32 * dt;
        let u = (t / tone.duration_s.max(0.001)).clamp(0.0, 1.0);
        let freq = tone.f0 + (tone.f1 - tone.f0) * u;
        phase += TAU * freq * dt;
        let mod_gain = if tone.am_hz > 0.0 {
            0.55 + 0.45 * (TAU * tone.am_hz * t).sin()
        } else {
            1.0
        };
        let wave = phase.sin() + tone.harmonic2 * (2.0 * phase).sin();
        let env = envelope(t, tone.duration_s, (tone.duration_s * 0.16).min(0.025));
        out[start + i] += wave * env * tone.amp * mod_gain;
    }
}

pub fn synthesize_pcm(cue: SoundCue) -> Vec<i16> {
    let mut buf = Vec::new();
    let mut add = |start_s, duration_s, f0, f1, amp, harmonic2, am_hz| {
        push_tone(
            &mut buf,
            Tone {
                start_s,
                duration_s,
                f0,
                f1,
                amp,
                harmonic2,
                am_hz,
            },
        );
    };
    match cue {
        SoundCue::Stroke(species) => match species {
            PetSpecies::Cat => {
                add(0.0, 0.24, 138.0, 148.0, 0.16, 0.35, 26.0);
                add(0.02, 0.20, 276.0, 290.0, 0.06, 0.2, 26.0);
            }
            PetSpecies::Dog => {
                add(0.0, 0.08, 320.0, 420.0, 0.15, 0.25, 0.0);
                add(0.10, 0.09, 360.0, 460.0, 0.13, 0.20, 0.0);
            }
            PetSpecies::Rabbit => {
                add(0.0, 0.06, 620.0, 740.0, 0.13, 0.15, 0.0);
                add(0.08, 0.06, 680.0, 790.0, 0.11, 0.15, 0.0);
            }
            PetSpecies::Fox => {
                add(0.0, 0.14, 520.0, 760.0, 0.14, 0.25, 18.0);
            }
            PetSpecies::Bear => {
                add(0.0, 0.22, 115.0, 132.0, 0.18, 0.30, 12.0);
            }
            PetSpecies::Hamster => {
                add(0.0, 0.05, 880.0, 1080.0, 0.12, 0.10, 0.0);
                add(0.07, 0.05, 960.0, 1160.0, 0.11, 0.10, 0.0);
            }
        },
        SoundCue::PawTap(species) => {
            let base = match species {
                PetSpecies::Cat => 540.0,
                PetSpecies::Dog => 390.0,
                PetSpecies::Rabbit => 640.0,
                PetSpecies::Fox => 610.0,
                PetSpecies::Bear => 260.0,
                PetSpecies::Hamster => 860.0,
            };
            add(0.0, 0.075, base, base * 1.24, 0.15, 0.20, 0.0);
        }
        SoundCue::Grab(species) => {
            let (f0, f1) = match species {
                PetSpecies::Cat => (460.0, 650.0),
                PetSpecies::Dog => (310.0, 440.0),
                PetSpecies::Rabbit => (560.0, 720.0),
                PetSpecies::Fox => (520.0, 780.0),
                PetSpecies::Bear => (200.0, 265.0),
                PetSpecies::Hamster => (780.0, 1040.0),
            };
            add(0.0, 0.11, f0, f1, 0.15, 0.22, 0.0);
        }
        SoundCue::Land => {
            add(0.0, 0.075, 165.0, 78.0, 0.17, 0.15, 0.0);
        }
        SoundCue::Summon => {
            add(0.0, 0.11, 523.25, 523.25, 0.14, 0.15, 0.0);
            add(0.09, 0.14, 659.25, 659.25, 0.15, 0.15, 0.0);
        }
        SoundCue::FocusDone => {
            add(0.0, 0.16, 523.25, 523.25, 0.15, 0.18, 0.0);
            add(0.12, 0.18, 659.25, 659.25, 0.15, 0.18, 0.0);
            add(0.24, 0.26, 783.99, 783.99, 0.14, 0.12, 0.0);
        }
    }
    buf.into_iter()
        .map(|s| (s.clamp(-0.9, 0.9) * i16::MAX as f32).round() as i16)
        .collect()
}

pub fn encode_wav(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

pub fn synthesize_wav(cue: SoundCue) -> Vec<u8> {
    encode_wav(&synthesize_pcm(cue), SAMPLE_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_cue_produces_valid_soft_wav() {
        let cues = [
            SoundCue::Stroke(PetSpecies::Cat),
            SoundCue::Stroke(PetSpecies::Dog),
            SoundCue::Stroke(PetSpecies::Rabbit),
            SoundCue::Stroke(PetSpecies::Fox),
            SoundCue::Stroke(PetSpecies::Bear),
            SoundCue::Stroke(PetSpecies::Hamster),
            SoundCue::PawTap(PetSpecies::Cat),
            SoundCue::Grab(PetSpecies::Fox),
            SoundCue::Land,
            SoundCue::Summon,
            SoundCue::FocusDone,
        ];
        for cue in cues {
            let pcm = synthesize_pcm(cue);
            assert!(pcm.len() >= 800 && pcm.len() <= 20_000, "{cue:?}");
            let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            assert!(peak > 500 && peak < 16_000, "{cue:?} peak={peak}");
            let wav = encode_wav(&pcm, SAMPLE_RATE);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(wav.len(), 44 + pcm.len() * 2);
        }
    }
}
