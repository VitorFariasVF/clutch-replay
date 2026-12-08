//! Cortar e juntar clips direto nos arquivos MP4, sem recodificar: a imagem e o som não perdem
//! qualidade e o resultado sai na hora.
//!
//! Limite do corte sem recodificar: o vídeo só pode começar num quadro-chave, então o trecho
//! começa no quadro-chave anterior ao ponto pedido (costuma ser menos de 1 s antes).
use mp4::{AacConfig, AudioObjectType, AvcConfig, ChannelConfig, MediaConfig, Mp4Config, Mp4Reader, Mp4Sample, Mp4Writer, SampleFreqIndex, TrackConfig, TrackType};
use std::{fs::File, io::BufReader, path::Path};

type Reader = Mp4Reader<BufReader<File>>;

/// O que o arquivo diz sobre as trilhas, para recriar o mesmo formato na saída.
struct Meta {
    video: u32,
    audio: Option<u32>,
    width: u16,
    height: u16,
    sps: Vec<u8>,
    pps: Vec<u8>,
    video_scale: u32,
    audio_scale: u32,
    aac: Option<(AudioObjectType, SampleFreqIndex, ChannelConfig, u32)>,
}

fn open(path: &Path) -> anyhow::Result<(Reader, Meta)> {
    let size = std::fs::metadata(path)?.len();
    let reader = Mp4Reader::read_header(BufReader::new(File::open(path)?), size)?;
    let mut meta = Meta { video: 0, audio: None, width: 0, height: 0, sps: vec![], pps: vec![], video_scale: 0, audio_scale: 48_000, aac: None };
    for (id, t) in reader.tracks() {
        match t.track_type()? {
            TrackType::Video if meta.video == 0 => {
                (meta.video, meta.width, meta.height, meta.video_scale) = (*id, t.width(), t.height(), t.timescale());
                meta.sps = t.sequence_parameter_set()?.to_vec();
                meta.pps = t.picture_parameter_set()?.to_vec();
            }
            TrackType::Audio if meta.audio.is_none() => {
                meta.audio = Some(*id);
                meta.audio_scale = t.timescale();
                meta.aac = Some((t.audio_profile()?, t.sample_freq_index()?, t.channel_config()?, t.bitrate()));
            }
            _ => {}
        }
    }
    anyhow::ensure!(meta.video != 0, "o arquivo não tem vídeo");
    Ok((reader, meta))
}

fn samples(reader: &mut Reader, track: u32) -> anyhow::Result<Vec<Mp4Sample>> {
    let n = reader.sample_count(track)?;
    (1..=n).map(|i| reader.read_sample(track, i)?.ok_or_else(|| anyhow::anyhow!("amostra {i} ausente"))).collect()
}

/// Amostras com um instante (µs) já calculado, para intercalar vídeo e áudio ao escrever.
struct Timed {
    us: u64,
    video: bool,
    sample: Mp4Sample,
}

fn write(dst: &Path, meta: &Meta, items: Vec<Timed>) -> anyhow::Result<()> {
    let mut items = items;
    // Estável: vídeo e áudio do mesmo instante mantêm a ordem.
    items.sort_by_key(|t| t.us);
    let mut w = Mp4Writer::write_start(
        std::io::BufWriter::new(File::create(dst)?),
        &Mp4Config { major_brand: "isom".parse()?, minor_version: 512, compatible_brands: vec!["isom".parse()?, "avc1".parse()?, "mp41".parse()?], timescale: 1000 },
    )?;
    w.add_track(&TrackConfig {
        track_type: TrackType::Video,
        timescale: meta.video_scale,
        language: "und".into(),
        media_conf: MediaConfig::AvcConfig(AvcConfig { width: meta.width, height: meta.height, seq_param_set: meta.sps.clone(), pic_param_set: meta.pps.clone() }),
    })?;
    if let Some((profile, freq_index, chan_conf, bitrate)) = meta.aac {
        w.add_track(&TrackConfig { track_type: TrackType::Audio, timescale: meta.audio_scale, language: "und".into(), media_conf: MediaConfig::AacConfig(AacConfig { bitrate, profile, freq_index, chan_conf }) })?;
    }
    for t in items {
        w.write_sample(if t.video { 1 } else { 2 }, &t.sample)?;
    }
    w.write_end()?;
    Ok(())
}

fn us(ticks: u64, scale: u32) -> u64 {
    ticks * 1_000_000 / u64::from(scale.max(1))
}

/// Grava em `dst` o trecho de `src` entre `start` e `end` (segundos).
pub fn trim(src: &Path, dst: &Path, start: f64, end: f64) -> anyhow::Result<()> {
    anyhow::ensure!(end > start && start >= 0.0, "o fim precisa ser depois do início");
    let (mut reader, meta) = open(src)?;
    let video = samples(&mut reader, meta.video)?;
    let (start_t, end_t) = ((start * f64::from(meta.video_scale)) as u64, (end * f64::from(meta.video_scale)) as u64);
    let total = video.last().map_or(0, |s| s.start_time + u64::from(s.duration));
    anyhow::ensure!(start_t < total, "o início está depois do fim do vídeo");
    // Começa no último quadro-chave antes do ponto pedido.
    let first = video.iter().rposition(|s| s.is_sync && s.start_time <= start_t).or_else(|| video.iter().position(|s| s.is_sync)).ok_or_else(|| anyhow::anyhow!("o vídeo não tem quadro-chave"))?;
    let last = video.iter().rposition(|s| s.start_time < end_t).filter(|&l| l >= first).ok_or_else(|| anyhow::anyhow!("o trecho está fora do vídeo"))?;
    let base = video[first].start_time;
    let base_us = us(base, meta.video_scale);
    let end_us = us(video[last].start_time + u64::from(video[last].duration), meta.video_scale);
    let mut items: Vec<Timed> = video[first..=last].iter().map(|s| Timed { us: us(s.start_time - base, meta.video_scale), video: true, sample: Mp4Sample { start_time: s.start_time - base, bytes: s.bytes.clone(), duration: s.duration, rendering_offset: s.rendering_offset, is_sync: s.is_sync } }).collect();
    if let Some(a) = meta.audio {
        let audio = samples(&mut reader, a)?;
        let a_base = audio.iter().find(|s| us(s.start_time, meta.audio_scale) >= base_us).map_or(0, |s| s.start_time);
        items.extend(audio.into_iter().filter(|s| (base_us..end_us).contains(&us(s.start_time, meta.audio_scale))).map(|s| Timed { us: us(s.start_time - a_base, meta.audio_scale), video: false, sample: Mp4Sample { start_time: s.start_time - a_base, ..s } }));
    }
    write(dst, &meta, items)
}

/// Une os clips, na ordem dada, num arquivo só. Todos precisam ter a mesma resolução e configuração.
pub fn join(srcs: &[&Path], dst: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(srcs.len() >= 2, "são precisos pelo menos dois clips");
    let mut items = Vec::new();
    let mut first: Option<Meta> = None;
    let (mut video_end, mut audio_end) = (0u64, 0u64);
    for src in srcs {
        let (mut reader, meta) = open(src)?;
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(f) = &first {
            anyhow::ensure!((f.width, f.height, &f.sps, &f.pps, f.video_scale, f.audio_scale, f.audio.is_some()) == (meta.width, meta.height, &meta.sps, &meta.pps, meta.video_scale, meta.audio_scale, meta.audio.is_some()), "{name} tem resolução ou configuração diferente dos outros; não dá para juntar sem recodificar");
        }
        let mut video = samples(&mut reader, meta.video)?;
        // O último quadro do clip tem duração só estimada: vale a do quadro anterior. O MP4 guarda
        // só durações, então é isto que decide onde o clip seguinte começa.
        if let [.., before, _] = video.as_slice() {
            let d = before.duration;
            video.last_mut().expect("tem quadros").duration = d;
        }
        let video_len = video.last().map_or(0, |s| s.start_time + u64::from(s.duration));
        // O áudio de cada clip começa junto com o vídeo dele: o fim do anterior vale para os dois.
        let audio = match meta.audio {
            Some(a) => samples(&mut reader, a)?,
            None => vec![],
        };
        let audio_len = audio.last().map_or(0, |s| s.start_time + u64::from(s.duration));
        let (vo, ao) = (video_end, audio_end);
        items.extend(video.into_iter().map(|s| Timed { us: us(vo + s.start_time, meta.video_scale), video: true, sample: Mp4Sample { start_time: vo + s.start_time, ..s } }));
        items.extend(audio.into_iter().map(|s| Timed { us: us(ao + s.start_time, meta.audio_scale), video: false, sample: Mp4Sample { start_time: ao + s.start_time, ..s } }));
        video_end += video_len;
        // Sem áudio no clip, mantém o áudio alinhado com o vídeo.
        audio_end = if audio_len > 0 { audio_end + audio_len } else { audio_end + video_len * u64::from(meta.audio_scale) / u64::from(meta.video_scale.max(1)) };
        first.get_or_insert(meta);
    }
    write(dst, first.as_ref().ok_or_else(|| anyhow::anyhow!("sem clips"))?, items)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Escreve bits (para montar um SPS de verdade, que o leitor de MP4 valida).
    struct BitWriter(Vec<u8>, usize);
    impl BitWriter {
        fn bit(&mut self, b: u32) {
            if self.1 % 8 == 0 {
                self.0.push(0);
            }
            if b == 1 {
                *self.0.last_mut().unwrap() |= 0x80 >> (self.1 % 8);
            }
            self.1 += 1;
        }
        fn bits(&mut self, v: u32, n: usize) {
            (0..n).rev().for_each(|i| self.bit((v >> i) & 1));
        }
        fn ue(&mut self, v: u32) {
            let x = v + 1;
            let len = 32 - x.leading_zeros() as usize;
            self.bits(0, len - 1);
            self.bits(x, len);
        }
    }

    fn sps() -> Vec<u8> {
        let mut b = BitWriter(vec![], 0);
        b.bits(66, 8); // baseline
        b.bits(0, 8);
        b.bits(30, 8);
        b.ue(0); // id
        b.ue(0); // log2_max_frame_num - 4
        b.ue(2); // poc type
        b.ue(1); // refs
        b.bit(0);
        b.ue(39); // 640 px
        b.ue(22); // 368 px
        b.bit(1); // só quadros
        b.bit(1); // direct 8x8
        b.bit(0); // sem corte
        b.bit(0); // sem VUI
        b.bit(1); // bit final
        let mut out = vec![0x67];
        out.extend(b.0);
        out
    }

    /// 6 s de vídeo falso a 10 quadros por segundo, com um quadro-chave por segundo, e áudio.
    fn fake(dir: &Path, name: &str, with_audio: bool) -> std::path::PathBuf {
        use crate::clips::ring::{AudioPacket, Packet};
        let annexb = |nal: &[u8]| [&[0, 0, 0, 1][..], nal].concat();
        let packets: Vec<Packet> = (0..60u64)
            .map(|i| {
                let key = i % 10 == 0;
                let mut data = vec![];
                if key {
                    data.extend(annexb(&sps()));
                    data.extend(annexb(&[0x68, 0xCE, 0x3C, 0x80]));
                }
                data.extend(annexb(&[if key { 0x65 } else { 0x41 }, i as u8, 1, 2, 3]));
                Packet { data, pts_us: 1_000_000 + i * 100_000, key }
            })
            .collect();
        let audio: Vec<AudioPacket> = (0..280u64).map(|i| AudioPacket { data: vec![i as u8; 8], pts_us: 1_000_000 + i * 21_333 }).collect();
        let path = dir.join(name);
        crate::clips::mux::save(&path, &packets, if with_audio { &audio } else { &[] }, 160).unwrap();
        path
    }

    #[test]
    fn corta_no_quadro_chave_anterior_e_junta_em_ordem() {
        let dir = std::env::temp_dir().join(format!("cr-edit-mp4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = fake(&dir, "a.mp4", true);
        let out = dir.join("corte.mp4");
        trim(&a, &out, 2.5, 4.0).unwrap();
        let (mut r, m) = open(&out).unwrap();
        let v = samples(&mut r, m.video).unwrap();
        // pedido em 2,5 s: começa no quadro-chave de 2 s e vai até antes de 4 s = 20 quadros
        assert_eq!((v.len(), v[0].is_sync, v[0].start_time), (20, true, 0));
        let au = samples(&mut r, m.audio.unwrap()).unwrap();
        assert!(!au.is_empty() && au[0].start_time == 0 && au.len() < 140, "áudio acompanha o trecho: {}", au.len());
        assert!(trim(&a, &dir.join("x.mp4"), 4.0, 3.0).is_err());
        assert!(trim(&a, &dir.join("x.mp4"), 90.0, 95.0).is_err(), "fora do vídeo");

        let b = fake(&dir, "b.mp4", true);
        let joined = dir.join("junto.mp4");
        join(&[&a, &b], &joined).unwrap();
        let (mut r, m) = open(&joined).unwrap();
        let v = samples(&mut r, m.video).unwrap();
        assert_eq!(v.len(), 120);
        assert_eq!(v[60].start_time, 6_000_000, "o segundo clip começa onde o primeiro acaba");
        assert!(v[60].is_sync);
        let sem_audio = fake(&dir, "c.mp4", false);
        assert!(join(&[&a, &sem_audio], &dir.join("y.mp4")).is_err(), "formatos diferentes não se juntam");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod real {
    use super::*;

    /// Precisa de clips reais: CLUTCH_CLIP=a.mp4 CLUTCH_CLIP2=b.mp4 cargo test real -- --ignored --nocapture
    #[test]
    #[ignore]
    fn corta_e_junta_clips_reais() {
        let a = std::path::PathBuf::from(std::env::var_os("CLUTCH_CLIP").expect("defina CLUTCH_CLIP"));
        let out = std::env::temp_dir().join("clutch-corte-real.mp4");
        trim(&a, &out, 5.0, 15.0).unwrap();
        let (mut r, m) = open(&out).unwrap();
        let v = samples(&mut r, m.video).unwrap();
        println!("corte: {} quadros, {} bytes", v.len(), std::fs::metadata(&out).unwrap().len());
        let (mut r0, m0) = open(&a).unwrap();
        let all = samples(&mut r0, m0.video).unwrap();
        let keys: Vec<String> = all.iter().filter(|s| s.is_sync).map(|s| format!("{:.1}", s.start_time as f64 / f64::from(m0.video_scale))).collect();
        println!("quadros-chave de {}: {keys:?}", a.display());
        let b = std::path::PathBuf::from(std::env::var_os("CLUTCH_CLIP2").expect("defina CLUTCH_CLIP2"));
        let joined = std::env::temp_dir().join("clutch-junto-real.mp4");
        join(&[&a, &b], &joined).unwrap();
        println!("junto: {} bytes", std::fs::metadata(&joined).unwrap().len());
    }
}
