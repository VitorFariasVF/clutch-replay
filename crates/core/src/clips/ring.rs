//! Buffer circular em RAM de pacotes H.264 (Annex-B) já codificados.
use std::{collections::VecDeque, sync::{Arc, Mutex}};

#[derive(Clone)]
pub struct Packet {
    pub data: Vec<u8>,
    /// Instante de captura em microssegundos (relógio monotônico do capturador).
    pub pts_us: u64,
    pub key: bool,
}

/// Quadro AAC bruto (sem cabeçalho ADTS), 1024 amostras a 48 kHz.
#[derive(Clone)]
pub struct AudioPacket {
    pub data: Vec<u8>,
    pub pts_us: u64,
}

pub struct Ring {
    packets: VecDeque<Packet>,
    audio: VecDeque<AudioPacket>,
    keep_us: u64,
}

pub type SharedRing = Arc<Mutex<Ring>>;

impl Ring {
    pub fn new(keep_secs: u64) -> Self {
        Self { packets: VecDeque::new(), audio: VecDeque::new(), keep_us: keep_secs * 1_000_000 }
    }

    pub fn push_audio(&mut self, p: AudioPacket) {
        let newest = p.pts_us;
        self.audio.push_back(p);
        // Guarda um pouco além do vídeo; o corte exato é feito na hora do clip.
        while self.audio.front().is_some_and(|f| newest.saturating_sub(f.pts_us) > self.keep_us + 5_000_000) {
            self.audio.pop_front();
        }
    }

    /// Vídeo + áudio de [from_us, to_us]; o áudio começa onde o vídeo (keyframe) começa.
    pub fn clip(&self, from_us: u64, to_us: u64) -> (Vec<Packet>, Vec<AudioPacket>) {
        let video = self.window(from_us, to_us);
        let Some(first) = video.first().map(|p| p.pts_us) else { return (video, vec![]) };
        let audio = self.audio.iter().filter(|a| a.pts_us >= first && a.pts_us <= to_us).cloned().collect();
        (video, audio)
    }

    /// Joga fora o vídeo guardado: usado quando resolução/FPS/bitrate mudam, porque um MP4
    /// não pode misturar dois formatos.
    pub fn clear_video(&mut self) {
        self.packets.clear();
    }

    pub fn set_keep(&mut self, secs: u64) {
        self.keep_us = secs * 1_000_000;
    }

    pub fn push(&mut self, p: Packet) {
        let newest = p.pts_us;
        self.packets.push_back(p);
        // Descarta GOPs inteiros: só remove o primeiro GOP quando o próximo
        // keyframe já está além da janela, então o buffer começa sempre num
        // keyframe e sempre cobre pelo menos `keep_us`.
        while let Some(k) = self.packets.iter().skip(1).position(|p| p.key).map(|i| i + 1) {
            if newest.saturating_sub(self.packets[k].pts_us) >= self.keep_us {
                self.packets.drain(..k);
            } else {
                break;
            }
        }
    }

    /// Pacotes de [from_us, to_us], recuando até o keyframe anterior.
    pub fn window(&self, from_us: u64, to_us: u64) -> Vec<Packet> {
        let start = self
            .packets
            .iter()
            .rposition(|p| p.key && p.pts_us <= from_us)
            .or_else(|| self.packets.iter().position(|p| p.key));
        let Some(start) = start else { return vec![] };
        self.packets.iter().skip(start).take_while(|p| p.pts_us <= to_us).cloned().collect()
    }

    #[allow(dead_code)]
    pub fn newest_us(&self) -> Option<u64> {
        self.packets.back().map(|p| p.pts_us)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pk(sec: u64, key: bool) -> Packet {
        Packet { data: vec![], pts_us: sec * 1_000_000, key }
    }

    #[test]
    fn window_starts_at_previous_keyframe() {
        let mut r = Ring::new(100);
        for s in 0..10 { r.push(pk(s, s % 4 == 0)); } // keys em 0,4,8
        let w = r.window(6_000_000, 8_000_000);
        assert_eq!(w.first().unwrap().pts_us, 4_000_000);
        assert_eq!(w.last().unwrap().pts_us, 8_000_000);
    }

    #[test]
    fn clip_aligns_audio_to_video_start() {
        let mut r = Ring::new(100);
        for s in 0..10 { r.push(pk(s, s % 4 == 0)); }
        for s in 0..20 { r.push_audio(AudioPacket { data: vec![1], pts_us: s * 500_000 }); }
        let (v, a) = r.clip(6_000_000, 8_000_000);
        assert_eq!(v.first().unwrap().pts_us, 4_000_000);
        assert_eq!(a.first().unwrap().pts_us, 4_000_000);
        assert_eq!(a.last().unwrap().pts_us, 8_000_000);
    }

    #[test]
    fn evicts_old_but_stays_decodable() {
        let mut r = Ring::new(5);
        for s in 0..30 { r.push(pk(s, s % 4 == 0)); }
        assert!(r.packets.front().unwrap().key);
        assert!(r.packets.len() <= 12);
        assert_eq!(r.newest_us(), Some(29_000_000));
    }
}
