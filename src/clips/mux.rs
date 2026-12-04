//! Annex-B H.264 → MP4 (puro Rust, sem recodificar).
use crate::clips::ring::{AudioPacket, Packet};
use mp4::{AacConfig, AudioObjectType, AvcConfig, ChannelConfig, MediaConfig, Mp4Config, Mp4Sample, Mp4Writer, SampleFreqIndex, TrackConfig, TrackType};
use std::{io::{Seek, Write}, path::Path};

/// Separa as NALs de um buffer Annex-B (start codes 00 00 01 / 00 00 00 01).
pub fn nals(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = vec![];
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = vec![];
    for (n, &s) in starts.iter().enumerate() {
        let mut e = starts.get(n + 1).map(|&x| x - 3).unwrap_or(data.len());
        while e > s && data[e - 1] == 0 { e -= 1; } // zeros finais do start code de 4 bytes
        out.push(&data[s..e]);
    }
    out
}

pub fn nal_type(n: &[u8]) -> u8 { n[0] & 0x1f }

/// Separa quadros ADTS (saída do encoder AAC do Windows) em quadros AAC brutos.
pub fn adts_frames(data: &[u8]) -> Vec<&[u8]> {
    let mut out = vec![];
    let mut i = 0;
    while i + 7 <= data.len() && data[i] == 0xFF && data[i + 1] & 0xF0 == 0xF0 {
        let len = ((data[i + 3] as usize & 3) << 11) | ((data[i + 4] as usize) << 3) | (data[i + 5] as usize >> 5);
        let hdr = if data[i + 1] & 1 == 0 { 9 } else { 7 }; // com CRC = 9 bytes
        if len < hdr || i + len > data.len() { break; }
        out.push(&data[i + hdr..i + len]);
        i += len;
    }
    out
}

/// Dimensões a partir do SPS (parser mínimo de exp-golomb).
pub fn sps_size(sps: &[u8]) -> Option<(u16, u16)> {
    // Remove emulation prevention bytes.
    let mut rbsp = Vec::with_capacity(sps.len());
    let mut z = 0;
    for &b in &sps[1..] {
        if z >= 2 && b == 3 { z = 0; continue; }
        z = if b == 0 { z + 1 } else { 0 };
        rbsp.push(b);
    }
    let mut r = Bits { d: &rbsp, p: 0 };
    let profile = r.u(8)?;
    r.u(16)?; // constraint flags + level
    r.ue()?;  // sps id
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        let chroma = r.ue()?;
        if chroma == 3 { r.u(1)?; }
        r.ue()?; r.ue()?; r.u(1)?;
        if r.u(1)? == 1 {
            for i in 0..(if chroma != 3 { 8 } else { 12 }) {
                if r.u(1)? == 1 {
                    let size = if i < 6 { 16 } else { 64 };
                    let (mut last, mut next) = (8i64, 8i64);
                    for _ in 0..size {
                        if next != 0 { next = (last + r.se()? + 256) % 256; }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    r.ue()?; // log2_max_frame_num
    match r.ue()? { // poc type
        0 => { r.ue()?; }
        1 => { r.u(1)?; r.se()?; r.se()?; for _ in 0..r.ue()? { r.se()?; } }
        _ => {}
    }
    r.ue()?; r.u(1)?;
    let w_mbs = r.ue()? + 1;
    let h_map = r.ue()? + 1;
    let frame_mbs_only = r.u(1)?;
    if frame_mbs_only == 0 { r.u(1)?; }
    r.u(1)?;
    let (mut cl, mut cr, mut ct, mut cb) = (0, 0, 0, 0);
    if r.u(1)? == 1 { cl = r.ue()?; cr = r.ue()?; ct = r.ue()?; cb = r.ue()?; }
    let w = w_mbs * 16 - (cl + cr) * 2;
    let h = (2 - frame_mbs_only) * h_map * 16 - (ct + cb) * 2 * (2 - frame_mbs_only);
    Some((w as u16, h as u16))
}

struct Bits<'a> { d: &'a [u8], p: usize }
impl Bits<'_> {
    fn u(&mut self, n: usize) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            let byte = *self.d.get(self.p / 8)?;
            v = (v << 1) | ((byte >> (7 - self.p % 8)) & 1) as u32;
            self.p += 1;
        }
        Some(v)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut z = 0;
        while self.u(1)? == 0 { z += 1; if z > 31 { return None; } }
        Some((1u32 << z) - 1 + self.u(z)?)
    }
    fn se(&mut self) -> Option<i64> {
        let k = self.ue()? as i64;
        Some(if k % 2 == 1 { (k + 1) / 2 } else { -(k / 2) })
    }
}

/// Grava os pacotes (já a partir de um keyframe) num MP4.
pub fn write_mp4<W: Write + Seek>(out: W, packets: &[Packet], audio: &[AudioPacket], audio_kbps: u32) -> anyhow::Result<()> {
    let first = packets.first().ok_or_else(|| anyhow::anyhow!("sem pacotes"))?;
    let mut sps = None;
    let mut pps = None;
    for p in packets.iter().filter(|p| p.key) {
        for n in nals(&p.data) {
            match nal_type(n) { 7 if sps.is_none() => sps = Some(n.to_vec()), 8 if pps.is_none() => pps = Some(n.to_vec()), _ => {} }
        }
        if sps.is_some() && pps.is_some() { break; }
    }
    let (sps, pps) = sps.zip(pps).ok_or_else(|| anyhow::anyhow!("SPS/PPS não encontrados no keyframe"))?;
    let (width, height) = sps_size(&sps).ok_or_else(|| anyhow::anyhow!("SPS inválido"))?;

    let timescale = 1_000_000;
    let mut w = Mp4Writer::write_start(out, &Mp4Config {
        major_brand: "isom".parse()?, minor_version: 512,
        compatible_brands: vec!["isom".parse()?, "avc1".parse()?, "mp41".parse()?], timescale: 1000,
    })?;
    w.add_track(&TrackConfig {
        track_type: TrackType::Video, timescale, language: "und".into(),
        media_conf: MediaConfig::AvcConfig(AvcConfig { width, height, seq_param_set: sps, pic_param_set: pps }),
    })?;
    let has_audio = !audio.is_empty();
    if has_audio {
        w.add_track(&TrackConfig {
            track_type: TrackType::Audio, timescale: 48_000, language: "und".into(),
            media_conf: MediaConfig::AacConfig(AacConfig {
                bitrate: audio_kbps * 1000, profile: AudioObjectType::AacLowComplexity,
                freq_index: SampleFreqIndex::Freq48000, chan_conf: ChannelConfig::Stereo,
            }),
        })?;
    }
    // Deslocamento do primeiro quadro de áudio em relação ao início do vídeo.
    let a0 = audio.first().map(|a| (a.pts_us.saturating_sub(first.pts_us)) * 48_000 / 1_000_000).unwrap_or(0);
    let mut ai = 0usize;
    for (i, p) in packets.iter().enumerate() {
        // Intercala o áudio que já "aconteceu" antes deste quadro de vídeo (melhor para tocar/streaming).
        while ai < audio.len() && audio[ai].pts_us <= p.pts_us {
            w.write_sample(2, &Mp4Sample { start_time: a0 + ai as u64 * 1024, duration: 1024, rendering_offset: 0, is_sync: true, bytes: audio[ai].data.clone().into() })?;
            ai += 1;
        }
        // Annex-B → AVCC (prefixo de 4 bytes com o tamanho), sem SPS/PPS/AUD.
        let mut bytes = vec![];
        for n in nals(&p.data).into_iter().filter(|n| !matches!(nal_type(n), 7 | 8 | 9)) {
            bytes.extend_from_slice(&(n.len() as u32).to_be_bytes());
            bytes.extend_from_slice(n);
        }
        let next = packets.get(i + 1).map(|n| n.pts_us).unwrap_or(p.pts_us + 16_667);
        w.write_sample(1, &Mp4Sample {
            start_time: p.pts_us - first.pts_us, duration: (next - p.pts_us) as u32,
            rendering_offset: 0, is_sync: p.key, bytes: bytes.into(),
        })?;
    }
    while ai < audio.len() {
        w.write_sample(2, &Mp4Sample { start_time: a0 + ai as u64 * 1024, duration: 1024, rendering_offset: 0, is_sync: true, bytes: audio[ai].data.clone().into() })?;
        ai += 1;
    }
    w.write_end()?;
    Ok(())
}

pub fn save(path: &Path, packets: &[Packet], audio: &[AudioPacket], audio_kbps: u32) -> anyhow::Result<()> {
    write_mp4(std::io::BufWriter::new(std::fs::File::create(path)?), packets, audio, audio_kbps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// Gera H.264 real com o ffmpeg (só no teste) e confere que o MP4 sai válido.
    #[test]
    fn muxes_real_h264() {
        let dir = std::env::temp_dir().join("clutch-replay-mux-test");
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("in.h264");
        let ok = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=d=3:s=640x360:r=30",
                   "-c:v", "libx264", "-g", "30", "-bf", "0", "-bsf:v", "h264_metadata=aud=insert", "-f", "h264"])
            .arg(&raw).status().map(|s| s.success()).unwrap_or(false);
        if !ok { return eprintln!("ffmpeg ausente: teste ignorado"); }
        // Separa em access units pelo AUD (NAL 9).
        let data = std::fs::read(&raw).unwrap();
        let mut packets: Vec<Packet> = vec![];
        let mut cur: Vec<u8> = vec![];
        let mut starts = vec![];
        for (i, w) in data.windows(4).enumerate() {
            if w == [0, 0, 0, 1] && data.get(i + 4).map(|b| b & 0x1f) == Some(9) { starts.push(i); }
        }
        starts.push(data.len());
        for (n, win) in starts.windows(2).enumerate() {
            cur.clear(); cur.extend_from_slice(&data[win[0]..win[1]]);
            let key = nals(&cur).iter().any(|x| nal_type(x) == 5);
            packets.push(Packet { data: cur.clone(), pts_us: n as u64 * 33_333, key });
        }
        assert_eq!(packets.len(), 90);
        let out = dir.join("out.mp4");
        save(&out, &packets, &[], 160).unwrap();
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-show_entries", "stream=width,height,nb_read_frames", "-of", "csv=p=0"])
            .arg(&out).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "640,360,90");
    }

    #[test]
    fn muxes_video_with_aac_track() {
        let dir = std::env::temp_dir().join("clutch-replay-mux-test-av");
        std::fs::create_dir_all(&dir).unwrap();
        let (raw, aac) = (dir.join("in.h264"), dir.join("in.aac"));
        let run = |args: &[&str]| Command::new("ffmpeg").args(["-loglevel", "error", "-y"]).args(args).status().map(|s| s.success()).unwrap_or(false);
        let ok = run(&["-f", "lavfi", "-i", "testsrc=d=3:s=320x240:r=30", "-c:v", "libx264", "-g", "30", "-bf", "0", "-bsf:v", "h264_metadata=aud=insert", "-f", "h264", raw.to_str().unwrap()])
            && run(&["-f", "lavfi", "-i", "sine=f=440:d=3:r=48000", "-ac", "2", "-c:a", "aac", "-b:a", "160k", "-f", "adts", aac.to_str().unwrap()]);
        if !ok { return eprintln!("ffmpeg ausente: teste ignorado"); }
        let data = std::fs::read(&raw).unwrap();
        let mut starts: Vec<usize> = data.windows(5).enumerate().filter(|(_, w)| w[..4] == [0, 0, 0, 1] && w[4] & 0x1f == 9).map(|(i, _)| i).collect();
        starts.push(data.len());
        let packets: Vec<Packet> = starts.windows(2).enumerate().map(|(n, w)| {
            let d = data[w[0]..w[1]].to_vec();
            let key = nals(&d).iter().any(|x| nal_type(x) == 5);
            Packet { data: d, pts_us: n as u64 * 33_333, key }
        }).collect();
        let adts = std::fs::read(&aac).unwrap();
        let frames = adts_frames(&adts);
        assert!(frames.len() > 100, "AAC de 3 s ≈ 140 quadros, veio {}", frames.len());
        let audio: Vec<AudioPacket> = frames.iter().enumerate().map(|(i, f)| AudioPacket { data: f.to_vec(), pts_us: i as u64 * 21_333 }).collect();
        let out = dir.join("out.mp4");
        save(&out, &packets, &audio, 160).unwrap();
        let probe = Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=codec_name,channels,sample_rate", "-of", "csv=p=0"]).arg(&out).output().unwrap();
        let s = String::from_utf8_lossy(&probe.stdout).to_string();
        assert!(s.contains("h264") && s.contains("aac,48000,2"), "streams: {s}");
        // O áudio precisa decodificar de ponta a ponta sem erro.
        let dec = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&out).args(["-f", "null", "-"]).output().unwrap();
        assert!(dec.stderr.is_empty(), "erros ao decodificar: {}", String::from_utf8_lossy(&dec.stderr));
    }
}
