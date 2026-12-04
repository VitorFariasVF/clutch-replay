//! Mixer de áudio: várias fontes (jogo, sistema, microfone) → 1 faixa estéreo.
//! Todas as fontes chegam em f32 estéreo 48 kHz (o WASAPI converte na captura).
use std::collections::VecDeque;

pub const RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
/// Amostras por quadro AAC.
pub const CHUNK: usize = 1024;
/// Latência máxima guardada por fonte (descarta o excedente para não acumular atraso).
const MAX_QUEUE: usize = RATE as usize / 2 * CHANNELS;

struct Src {
    gain: f32,
    q: VecDeque<f32>,
}

pub struct Mixer {
    srcs: Vec<Src>,
}

impl Mixer {
    pub fn new(sources: usize) -> Self {
        Self { srcs: (0..sources).map(|_| Src { gain: 1.0, q: VecDeque::new() }).collect() }
    }

    /// Ganho linear (1.0 = 100 %).
    pub fn set_gain(&mut self, i: usize, gain: f32) {
        if let Some(s) = self.srcs.get_mut(i) {
            s.gain = gain.clamp(0.0, 4.0);
        }
    }

    pub fn gain(&self, i: usize) -> f32 {
        self.srcs.get(i).map_or(0.0, |s| s.gain)
    }

    pub fn push(&mut self, i: usize, samples: &[f32]) {
        let Some(s) = self.srcs.get_mut(i) else { return };
        s.q.extend(samples.iter().copied());
        let extra = s.q.len().saturating_sub(MAX_QUEUE);
        s.q.drain(..extra);
    }

    /// Mistura um quadro (CHUNK × 2 amostras) em PCM 16 bits. Fonte sem dados vira silêncio.
    pub fn mix(&mut self) -> Vec<i16> {
        let n = CHUNK * CHANNELS;
        let mut acc = vec![0f32; n];
        for s in &mut self.srcs {
            for a in acc.iter_mut() {
                match s.q.pop_front() {
                    Some(v) => *a += v * s.gain,
                    None => break,
                }
            }
        }
        // Limitador suave: evita estouro seco quando várias fontes somam alto.
        acc.iter().map(|&v| (soft_clip(v) * 32767.0) as i16).collect()
    }
}

fn soft_clip(v: f32) -> f32 {
    if v.abs() <= 0.8 { v } else { v.signum() * (0.8 + 0.18 * ((v.abs() - 0.8) / 0.18).tanh()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(m: &mut Mixer, i: usize, v: f32) { m.push(i, &vec![v; CHUNK * CHANNELS]); }

    #[test]
    fn sums_sources_with_gain() {
        let mut m = Mixer::new(2);
        m.set_gain(1, 0.5);
        feed(&mut m, 0, 0.2);
        feed(&mut m, 1, 0.4); // 0.4 × 0.5 = 0.2
        let out = m.mix();
        let expect = (0.4 * 32767.0) as i16;
        assert!((out[0] - expect).abs() <= 1 && (out[2047] - expect).abs() <= 1);
    }

    #[test]
    fn mute_and_missing_source_are_silent() {
        let mut m = Mixer::new(2);
        m.set_gain(0, 0.0);
        feed(&mut m, 0, 0.9);
        assert!(m.mix().iter().all(|&s| s == 0), "mudo e fonte sem dados = silêncio");
    }

    #[test]
    fn never_clips_hard() {
        let mut m = Mixer::new(3);
        for i in 0..3 { feed(&mut m, i, 0.9); }
        assert!(m.mix().iter().all(|&s| s < 32767 && s > 0));
    }

    #[test]
    fn caps_queue_to_avoid_drift() {
        let mut m = Mixer::new(1);
        for _ in 0..200 { feed(&mut m, 0, 0.1); }
        assert!(m.srcs[0].q.len() <= MAX_QUEUE);
    }
}
