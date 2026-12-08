//! Quadros de um vídeo, lidos pelo próprio Windows (Media Foundation). Serve para a miniatura do
//! clip e para testar um gatilho de tela no vídeo inteiro.
use std::path::Path;
use windows::{
    core::{GUID, HSTRING},
    Win32::{
        Media::MediaFoundation::*,
        System::{
            Com::{CoInitializeEx, StructuredStorage::PROPVARIANT, COINIT_MULTITHREADED},
            Variant::VT_I8,
        },
    },
};

/// Um quadro em RGBA.
pub struct Rgba {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

pub struct Frames {
    reader: IMFSourceReader,
    w: usize,
    h: usize,
    /// Cada linha do buffer é uma linha da imagem, de baixo para cima.
    bottom_up: bool,
    /// Duração do vídeo, em segundos (0 se o arquivo não disser).
    pub duration: f64,
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

impl Frames {
    pub fn open(path: &Path) -> Result<Self, String> {
        let open = || -> windows::core::Result<Self> {
            unsafe {
                // Cada thread inicia o seu; repetir não tem problema.
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
                let mut attrs = None;
                MFCreateAttributes(&mut attrs, 1)?;
                let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
                // Deixa o Windows converter o vídeo para RGB.
                attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
                let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)?;
                reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
                reader.SetStreamSelection(VIDEO, true)?;
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                reader.SetCurrentMediaType(VIDEO, None, &kind)?;
                let current = reader.GetCurrentMediaType(VIDEO)?;
                let size = current.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(0) as i32;
                let duration = reader
                    .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                    .map(|v| v.Anonymous.Anonymous.Anonymous.uhVal as f64 / 10_000_000.0)
                    .unwrap_or(0.0);
                Ok(Self { reader, w: (size >> 32) as usize, h: (size & 0xFFFF_FFFF) as usize, bottom_up: stride < 0, duration })
            }
        };
        open().map_err(|e| format!("Não consegui abrir o vídeo: {}", e.message()))
    }

    pub fn seek(&mut self, secs: f64) {
        unsafe {
            let mut at = PROPVARIANT::default();
            let inner = &mut *at.Anonymous.Anonymous;
            inner.vt = VT_I8;
            inner.Anonymous.hVal = (secs.max(0.0) * 10_000_000.0) as i64;
            let _ = self.reader.SetCurrentPosition(&GUID::zeroed(), &at);
        }
    }

    /// Próximo quadro e o instante dele em segundos; `None` no fim do vídeo.
    #[cfg(test)]
    pub fn next(&mut self) -> Option<(f64, Rgba)> {
        self.next_from(f64::NEG_INFINITY)
    }

    /// Como `next`, mas pula (sem converter a imagem, que é a parte cara) os quadros antes de `min_secs`.
    pub fn next_from(&mut self, min_secs: f64) -> Option<(f64, Rgba)> {
        unsafe {
            loop {
                let (mut flags, mut stamp, mut sample) = (0u32, 0i64, None);
                self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut stamp), Some(&mut sample)).ok()?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    return None;
                }
                let Some(sample) = sample else { continue };
                if (stamp as f64 / 10_000_000.0) < min_secs {
                    continue;
                }
                let buffer = sample.ConvertToContiguousBuffer().ok()?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
                buffer.Lock(&mut data, None, Some(&mut len)).ok()?;
                let row = self.w * 4;
                let src = std::slice::from_raw_parts(data, len as usize);
                let mut px = vec![0u8; row * self.h];
                if src.len() >= px.len() {
                    for y in 0..self.h {
                        let from = if self.bottom_up { self.h - 1 - y } else { y };
                        for (d, s) in px[y * row..(y + 1) * row].chunks_exact_mut(4).zip(src[from * row..(from + 1) * row].chunks_exact(4)) {
                            // BGRX do Windows para RGBA
                            d.copy_from_slice(&[s[2], s[1], s[0], 255]);
                        }
                    }
                }
                let _ = buffer.Unlock();
                return Some((stamp as f64 / 10_000_000.0, Rgba { w: self.w, h: self.h, px }));
            }
        }
    }

    /// O primeiro quadro em `secs` ou depois (a busca cai no quadro-chave anterior e anda até lá).
    pub fn frame_at(&mut self, secs: f64) -> Option<Rgba> {
        self.seek(secs);
        self.next_from(secs - 0.02).map(|(_, frame)| frame)
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

impl Rgba {
    /// Cópia reduzida (vizinho mais próximo) com a largura pedida.
    pub fn scaled(&self, width: usize) -> Rgba {
        let h = (self.h * width / self.w.max(1)).max(1);
        let mut px = Vec::with_capacity(width * h * 4);
        for y in 0..h {
            for x in 0..width {
                let o = ((y * self.h / h) * self.w + x * self.w / width) * 4;
                px.extend_from_slice(&self.px[o..o + 4]);
            }
        }
        Rgba { w: width, h, px }
    }
}

/// Quadro em cinza de 640x360, com a mesma conta da captura ao vivo.
pub fn gray_of(frame: &Rgba) -> clutch_core::triggers::pubg::Gray {
    use clutch_core::triggers::pubg::{Gray, H, W};
    let px = (0..W * H)
        .map(|i| {
            let (x, y) = ((i % W) * frame.w / W, (i / W) * frame.h / H);
            let o = (y * frame.w + x) * 4;
            ((u32::from(frame.px[o]) * 299 + u32::from(frame.px[o + 1]) * 587 + u32::from(frame.px[o + 2]) * 114) / 1000) as u8
        })
        .collect();
    Gray { w: W, h: H, px }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Precisa de um clip real: CLUTCH_CLIP=caminho cargo test frames -- --ignored --nocapture
    #[test]
    #[ignore]
    fn le_quadros_de_um_clip_real() {
        let path = std::path::PathBuf::from(std::env::var_os("CLUTCH_CLIP").expect("defina CLUTCH_CLIP"));
        let mut frames = Frames::open(&path).unwrap();
        println!("duração {:.1} s, {}x{}, de baixo para cima: {}", frames.duration, frames.w, frames.h, frames.bottom_up);
        let t = (frames.duration / 2.0).min(10.0);
        let full = frames.frame_at(t).expect("um quadro");
        let (mut x0, mut y0, mut x1, mut y1) = (full.w, full.h, 0, 0);
        for y in 0..full.h {
            for x in 0..full.w {
                let o = (y * full.w + x) * 4;
                if u32::from(full.px[o]) + u32::from(full.px[o + 1]) + u32::from(full.px[o + 2]) > 24 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
        println!("área com imagem no quadro {}x{}: x {x0}..{x1}, y {y0}..{y1}", full.w, full.h);
        let frame = full.scaled(320);
        image::RgbaImage::from_raw(frame.w as u32, frame.h as u32, frame.px).unwrap().save(std::env::temp_dir().join("clutch-thumb.png")).unwrap();
        // leitura em sequência: conta quadros dos primeiros segundos
        let mut frames = Frames::open(&path).unwrap();
        let n = std::iter::from_fn(|| frames.next()).take_while(|(t, _)| *t < 3.0).count();
        println!("quadros nos 3 primeiros segundos: {n}");
        assert!(n > 20);
    }
}
