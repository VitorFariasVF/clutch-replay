//! Gatilho por voz com frase fixa (rustpotter, 100% Rust, offline).
//!
//! Você grava 3 a 10 amostras da sua frase ("clipa isso"), o app treina um modelo
//! pequeno e passa a ouvir o microfone SÓ enquanto um jogo está aberto. O áudio é
//! processado na memória: nada é gravado nem enviado, exceto as amostras de treino
//! que você mesmo grava (ficam em %APPDATA%\clutch-replay\voice e podem ser apagadas).
use anyhow::{anyhow, Result};
use rustpotter::{
    AudioFmt, DetectorConfig, Endianness, Rustpotter, RustpotterConfig, SampleFormat,
    WakewordRef, WakewordRefBuildFromBuffers, WakewordSave,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub const SAMPLE_RATE: usize = 16_000;
pub const MIN_SAMPLES: usize = 3;
pub const MAX_SAMPLES: usize = 10;
const MFCC_SIZE: u16 = 16;
/// Quadros seguidos acima do limite para confirmar a frase (padrão do rustpotter).
const MIN_SCORES: usize = 5;

pub fn voice_dir() -> PathBuf {
    crate::base::config::config_path().parent().map(|p| p.join("voice")).unwrap_or_else(|| PathBuf::from("voice"))
}

pub fn model_path(dir: &Path) -> PathBuf {
    dir.join("frase.rpw")
}

pub fn list_samples(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "wav"))
        .collect();
    v.sort();
    v
}

pub fn next_sample_path(dir: &Path) -> Option<PathBuf> {
    let used = list_samples(dir).len();
    (used < MAX_SAMPLES).then(|| dir.join(format!("amostra_{:02}.wav", used + 1)))
}

/// Sensibilidade (0–100) → (threshold, avg_threshold). Maior = dispara mais fácil.
pub fn thresholds(sensitivity: u32) -> (f32, f32) {
    let t = 0.7 - (sensitivity.min(100) as f32 / 100.0) * 0.4;
    (t, t * 0.4)
}

/// f32 estéreo 48 kHz (formato da captura WASAPI) → f32 mono 16 kHz.
/// Média de 3 quadros × 2 canais: um filtro simples, suficiente para voz.
pub fn downmix_16k(stereo_48k: &[f32]) -> Vec<f32> {
    stereo_48k.chunks_exact(6).map(|c| c.iter().sum::<f32>() / 6.0).collect()
}

/// WAV PCM 16 bits mono 16 kHz.
pub fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    b.extend_from_slice(&(SAMPLE_RATE as u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    b
}

pub fn save_sample(dir: &Path, samples_16k: &[f32]) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = next_sample_path(dir).ok_or_else(|| anyhow!("limite de {MAX_SAMPLES} amostras; apague as amostras e grave de novo"))?;
    std::fs::write(&path, wav_bytes(samples_16k))?;
    Ok(path)
}

pub fn clear(dir: &Path) {
    for p in list_samples(dir) {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_file(model_path(dir));
}

/// Só o trecho com voz (blocos de 20 ms acima de 8% do mais alto, com 100 ms de folga).
/// Com o silêncio da gravação dentro, o modelo não reconhece a mesma frase dita de novo.
fn trim_silence(samples: &[f32]) -> Option<&[f32]> {
    const BLOCK: usize = SAMPLE_RATE / 50;
    let rms: Vec<f32> = samples.chunks(BLOCK).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let top = rms.iter().fold(0f32, |m, &x| m.max(x));
    // Abaixo disto é o ruído de um microfone parado, não uma fala.
    if top < 0.005 {
        return None;
    }
    let first = rms.iter().position(|&x| x > top * 0.08)?.saturating_sub(5);
    let last = rms.iter().rposition(|&x| x > top * 0.08)? + 6;
    Some(&samples[first * BLOCK..(last * BLOCK).min(samples.len())])
}

/// Treina o modelo a partir das amostras da pasta. Devolve quantas usou.
pub fn train(dir: &Path, phrase: &str) -> Result<usize> {
    let files = list_samples(dir);
    if files.len() < MIN_SAMPLES {
        return Err(anyhow!("Grave pelo menos {MIN_SAMPLES} amostras (você tem {}).", files.len()));
    }
    let mut samples = HashMap::new();
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        // O arquivo fica como foi gravado; só o treino usa o trecho cortado (WAV mono 16 bits).
        let pcm: Vec<f32> = std::fs::read(f)?.get(44..).unwrap_or_default().chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32767.0).collect();
        let voice = trim_silence(&pcm).ok_or_else(|| anyhow!("{name} está sem som: apague as amostras e grave de novo."))?;
        samples.insert(name, wav_bytes(voice));
    }
    // Limites ficam fora do modelo (None): a sensibilidade da tela vale ao vivo, sem retreinar.
    let wake = WakewordRef::new_from_sample_buffers(phrase.to_string(), None, None, samples, MFCC_SIZE)
        .map_err(|e| anyhow!("falha ao treinar: {e}"))?;
    wake.save_to_file(model_path(dir).to_str().ok_or_else(|| anyhow!("caminho inválido"))?)
        .map_err(|e| anyhow!("falha ao salvar o modelo: {e}"))?;
    Ok(files.len())
}

pub struct Detector {
    rp: Rustpotter,
    frame: usize,
    buf: Vec<f32>,
}

impl Detector {
    /// Carrega o modelo treinado. `sensitivity` é aplicada ao vivo, sem retreinar.
    pub fn new(model: &Path, sensitivity: u32) -> Result<Self> {
        Self::with_min_scores(model, sensitivity, MIN_SCORES)
    }

    pub(crate) fn with_min_scores(model: &Path, sensitivity: u32, min_scores: usize) -> Result<Self> {
        let (threshold, avg_threshold) = thresholds(sensitivity);
        let cfg = RustpotterConfig {
            fmt: AudioFmt { sample_rate: SAMPLE_RATE, sample_format: SampleFormat::F32, channels: 1, endianness: Endianness::Little },
            detector: DetectorConfig { threshold, avg_threshold, min_scores, ..DetectorConfig::default() },
            ..RustpotterConfig::default()
        };
        let mut rp = Rustpotter::new(&cfg).map_err(|e| anyhow!("{e}"))?;
        rp.add_wakeword_from_file("frase", model.to_str().ok_or_else(|| anyhow!("caminho inválido"))?)
            .map_err(|e| anyhow!("não consegui carregar o modelo: {e}"))?;
        let frame = rp.get_samples_per_frame();
        Ok(Self { rp, frame, buf: vec![] })
    }

    /// Alimenta com áudio mono 16 kHz; true se a frase foi detectada.
    pub fn feed(&mut self, mono_16k: &[f32]) -> bool {
        self.buf.extend_from_slice(mono_16k);
        let mut hit = false;
        while self.buf.len() >= self.frame {
            let chunk: Vec<f32> = self.buf.drain(..self.frame).collect();
            if self.rp.process_samples::<f32>(chunk).is_some() {
                hit = true;
                self.rp.reset();
                self.buf.clear();
                break;
            }
        }
        hit
    }
}

/// A frase aparece nesta gravação? O silêncio em volta é para o detector aquecer e confirmar.
pub fn heard(det: &mut Detector, samples_16k: &[f32]) -> bool {
    let mut audio = vec![0.0; SAMPLE_RATE / 2];
    audio.extend_from_slice(samples_16k);
    audio.resize(audio.len() + SAMPLE_RATE * 2, 0.0);
    det.feed(&audio)
}

pub fn status(dir: &Path) -> (usize, bool) {
    (list_samples(dir).len(), model_path(dir).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Frase" sintética parecida com fala: frequência fundamental que desliza de forma contínua
    /// entre pontos (fase contínua), com harmônicos e envelope de sílabas. `seed` varia cada gravação.
    fn phrase(freqs: &[f32], seed: u32) -> Vec<f32> {
        let mut rng = seed.wrapping_mul(2654435761).max(1);
        let mut rnd = move || { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; (rng % 1000) as f32 / 1000.0 };
        let jitter = 1.0 + (rnd() - 0.5) * 0.04;
        let seg = SAMPLE_RATE * 25 / 100; // 0,25 s por ponto
        let total = seg * (freqs.len() - 1);
        let (mut out, mut phase) = (Vec::with_capacity(total), 0.0f32);
        for i in 0..total {
            let (k, frac) = (i / seg, (i % seg) as f32 / seg as f32);
            let f = (freqs[k] + (freqs[k + 1] - freqs[k]) * frac) * jitter;
            phase += 2.0 * std::f32::consts::PI * f / SAMPLE_RATE as f32;
            let syll = 0.55 + 0.45 * (2.0 * std::f32::consts::PI * 4.0 * i as f32 / SAMPLE_RATE as f32).sin().abs();
            let edge = (i.min(total - i) as f32 / 2000.0).min(1.0);
            let s = (phase.sin() + 0.5 * (2.0 * phase).sin() + 0.25 * (3.0 * phase).sin()) / 1.75;
            out.push(s * syll * edge * 0.6 + (rnd() - 0.5) * 0.02);
        }
        out
    }
    fn silence(secs: f32) -> Vec<f32> { vec![0.0; (SAMPLE_RATE as f32 * secs) as usize] }
    const A: [f32; 6] = [180.0, 320.0, 260.0, 420.0, 300.0, 200.0];
    const B: [f32; 6] = [400.0, 150.0, 380.0, 120.0, 350.0, 500.0];

    fn trained(dir: &Path, sens: u32) -> Detector {
        let _ = std::fs::remove_dir_all(dir);
        for s in 0..5 {
            let mut a = silence(0.3);
            a.extend(phrase(&A, s + 1));
            a.extend(silence(0.3));
            save_sample(dir, &a).unwrap();
        }
        assert_eq!(train(dir, "teste").unwrap(), 5);
        // min_scores = 1: o sinal sintético é rígido demais para os 5 quadros seguidos que
        // a fala real produz; aqui validamos o fluxo e a rejeição de falsos positivos.
        Detector::with_min_scores(&model_path(dir), sens, 1).unwrap()
    }

    #[test]
    fn detects_trained_phrase_and_ignores_others() {
        let dir = std::env::temp_dir().join("clutch-replay-voice-test");
        let mut d = trained(&dir, 50);
        // Frase certa no meio de silêncio → dispara.
        let mut audio = silence(1.0);
        audio.extend(phrase(&A, 99));
        audio.extend(silence(3.0)); // a confirmação vem alguns décimos depois da frase
        assert!(d.feed(&audio), "devia detectar a frase treinada");
        // Outra "frase" e silêncio → não dispara.
        let mut d = Detector::with_min_scores(&model_path(&dir), 50, 1).unwrap();
        let mut other = silence(1.0);
        other.extend(phrase(&B, 7));
        other.extend(silence(2.0));
        assert!(!d.feed(&other), "não devia disparar com outra frase");
        assert!(!d.feed(&silence(3.0)), "silêncio não dispara");
    }

    #[test]
    fn heard_confirms_a_recording_without_surrounding_silence() {
        let dir = std::env::temp_dir().join("clutch-replay-voice-test-heard");
        let mut d = trained(&dir, 50);
        assert!(heard(&mut d, &phrase(&A, 99)), "a gravação do teste devia ser reconhecida");
        let mut d = Detector::with_min_scores(&model_path(&dir), 50, 1).unwrap();
        assert!(!heard(&mut d, &phrase(&B, 7)));
    }

    #[test]
    fn trims_silence_around_the_phrase() {
        let mut audio = silence(1.0);
        audio.extend(phrase(&A, 1));
        audio.extend(silence(1.0));
        let cut = trim_silence(&audio).unwrap().len();
        let spoken = phrase(&A, 1).len();
        assert!(cut >= spoken * 9 / 10 && cut <= spoken + SAMPLE_RATE / 4, "{cut} x {spoken}");
        assert!(trim_silence(&silence(2.0)).is_none());
    }

    #[test]
    fn train_needs_minimum_samples() {
        let dir = std::env::temp_dir().join("clutch-replay-voice-test-min");
        let _ = std::fs::remove_dir_all(&dir);
        save_sample(&dir, &phrase(&A, 1)).unwrap();
        assert!(train(&dir, "x").unwrap_err().to_string().contains("pelo menos"));
    }

    #[test]
    fn sample_limit_and_clear() {
        let dir = std::env::temp_dir().join("clutch-replay-voice-test-lim");
        let _ = std::fs::remove_dir_all(&dir);
        for _ in 0..MAX_SAMPLES { save_sample(&dir, &phrase(&A, 1)).unwrap(); }
        assert!(save_sample(&dir, &phrase(&A, 1)).is_err());
        clear(&dir);
        assert_eq!(status(&dir), (0, false));
    }

    #[test]
    fn sensitivity_maps_to_threshold_and_downmix_works() {
        assert!(thresholds(100).0 < thresholds(50).0 && thresholds(50).0 < thresholds(0).0);
        assert!((thresholds(50).0 - 0.5).abs() < 1e-6, "50% = padrão do rustpotter");
        let d = downmix_16k(&[0.6; 12]);
        assert!(d.len() == 2 && d.iter().all(|v| (v - 0.6).abs() < 1e-5));
    }
}
