//! Player dentro do app. O Windows (Media Engine) decodifica, toca o som e sincroniza; cada quadro
//! é copiado para uma textura da janela.
use crate::look::Palette;
use eframe::egui::{self, pos2, vec2, Color32, Rect, Sense};
use std::{path::Path, time::Duration};
use windows::{
    core::{Interface, BSTR},
    Win32::{
        Foundation::RECT,
        Graphics::{
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::{CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmap, IWICImagingFactory, WICBitmapCacheOnLoad},
        },
        Media::MediaFoundation::*,
        System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
    },
};

/// Largura máxima copiada por quadro: mais que isso só gasta CPU, o quadro na tela é menor.
const MAX_WIDTH: u32 = 1280;

#[windows_core::implement(IMFMediaEngineNotify)]
struct Notify(egui::Context);

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, _event: u32, _p1: usize, _p2: u32) -> windows_core::Result<()> {
        self.0.request_repaint();
        Ok(())
    }
}

pub struct Player {
    media: IMFMediaEngine,
    imaging: IWICImagingFactory,
    frame: Option<(IWICBitmap, u32, u32)>,
    texture: Option<egui::TextureHandle>,
    volume: f32,
}

impl Player {
    pub fn open(ctx: &egui::Context, path: &Path, volume: f32) -> Result<Self, String> {
        let open = || -> windows_core::Result<Self> {
            unsafe {
                // Repetir na mesma thread não tem problema.
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
                let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
                let mut attributes = None;
                MFCreateAttributes(&mut attributes, 2)?;
                let attributes = attributes.ok_or_else(windows_core::Error::empty)?;
                let notify: IMFMediaEngineNotify = Notify(ctx.clone()).into();
                attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
                attributes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
                let media = factory.CreateInstance(0, &attributes)?;
                media.SetVolume(f64::from(volume))?;
                media.SetAutoPlay(true)?;
                media.SetSource(&BSTR::from(path.to_string_lossy().as_ref()))?;
                let imaging = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
                Ok(Self { media, imaging, frame: None, texture: None, volume })
            }
        };
        open().map_err(|e| format!("Não consegui abrir o vídeo: {}", e.message()))
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Copia o quadro atual do vídeo, se houver um novo. `None` = nada novo.
    fn grab(&mut self) -> Option<egui::ColorImage> {
        unsafe {
            // "Sem quadro novo" é S_FALSE, que também vem como Ok: o tempo vem zerado ou repetido.
            self.media.OnVideoStreamTick().ok()?;
            let (mut w, mut h) = (0u32, 0u32);
            self.media.GetNativeVideoSize(Some(&mut w), Some(&mut h)).ok()?;
            if w == 0 || h == 0 {
                return None;
            }
            if w > MAX_WIDTH {
                (w, h) = (MAX_WIDTH, h * MAX_WIDTH / w);
            }
            if self.frame.as_ref().is_none_or(|f| (f.1, f.2) != (w, h)) {
                let bitmap = self.imaging.CreateBitmap(w, h, &GUID_WICPixelFormat32bppBGRA, WICBitmapCacheOnLoad).ok()?;
                self.frame = Some((bitmap, w, h));
            }
            let bitmap = &self.frame.as_ref()?.0;
            let target = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            self.media.TransferVideoFrame(&bitmap.cast::<windows_core::IUnknown>().ok()?, None, &target, None).ok()?;
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            bitmap.CopyPixels(std::ptr::null(), w * 4, &mut pixels).ok()?;
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255;
            }
            Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels))
        }
    }

    fn seek(&self, secs: f64) {
        unsafe {
            let end = self.media.GetDuration();
            let end = if end.is_finite() { end } else { 0.0 };
            let _ = self.media.SetCurrentTime(secs.clamp(0.0, end));
        }
    }

    fn toggle(&self) {
        unsafe {
            let _ = if self.media.IsPaused().as_bool() || self.media.IsEnded().as_bool() { self.media.Play() } else { self.media.Pause() };
        }
    }

    /// Vídeo, linha do tempo (com um marcador por evento) e controles.
    pub fn show(&mut self, ui: &mut egui::Ui, p: Palette, width: f32, events: &[(String, f64)]) {
        if let Some(image) = self.grab() {
            match &mut self.texture {
                Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                None => self.texture = Some(ui.ctx().load_texture("player", image, egui::TextureOptions::LINEAR)),
            }
        }
        let size = vec2(width, width * 9.0 / 16.0);
        let (rect, video) = ui.allocate_exact_size(size, Sense::click());
        ui.painter().rect_filled(rect, 8, Color32::BLACK);
        if let Some(t) = &self.texture {
            // Mantém a proporção do vídeo dentro do quadro 16:9.
            let [w, h] = t.resolution();
            let scale = (size.x / w as f32).min(size.y / h as f32);
            egui::Image::new((t.id(), size)).paint_at(ui, Rect::from_center_size(rect.center(), vec2(w as f32, h as f32) * scale));
        }
        if video.clicked() {
            self.toggle();
        }
        let (now, end, paused, failed) = unsafe { (self.media.GetCurrentTime(), self.media.GetDuration(), self.media.IsPaused().as_bool() || self.media.IsEnded().as_bool(), self.media.GetError().is_ok_and(|e| e.GetErrorCode() != 0)) };
        let end = if end.is_finite() && end > 0.0 { end } else { 0.0 };
        if failed {
            ui.colored_label(p.accent, "O Windows não conseguiu tocar este vídeo.");
        }

        let (bar, track) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click_and_drag());
        let at = |secs: f64| bar.left() + (if end > 0.0 { (secs / end).clamp(0.0, 1.0) as f32 } else { 0.0 }) * bar.width();
        let line = Rect::from_center_size(bar.center(), vec2(bar.width(), 6.0));
        ui.painter().rect_filled(line, 3, p.surface2);
        ui.painter().rect_filled(Rect::from_min_max(line.min, pos2(at(now), line.bottom())), 3, p.accent);
        for (_, secs) in events {
            ui.painter().rect_filled(Rect::from_center_size(pos2(at(*secs), bar.center().y), vec2(3.0, 16.0)), 1, p.text);
        }
        ui.painter().circle_filled(pos2(at(now), bar.center().y), 7.0, p.accent);
        if let Some(pointer) = track.interact_pointer_pos() {
            self.seek(f64::from((pointer.x - bar.left()) / bar.width()) * end);
        }

        let clock = |s: f64| format!("{}:{:02}", s as u64 / 60, s as u64 % 60);
        ui.horizontal(|ui| {
            if ui.add_sized([90.0, 30.0], egui::Button::new(if paused { "Tocar" } else { "Pausar" })).clicked() {
                self.toggle();
            }
            if ui.button("−5 s").clicked() {
                self.seek(now - 5.0);
            }
            if ui.button("+5 s").clicked() {
                self.seek(now + 5.0);
            }
            ui.label(format!("{} / {}", clock(now), clock(end)));
            ui.label("Volume");
            if ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false)).changed() {
                unsafe {
                    let _ = self.media.SetVolume(f64::from(self.volume));
                }
            }
        });
        if !events.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (kind, secs) in events {
                    // Começa um pouco antes, para ver a jogada acontecer.
                    if ui.button(format!("{kind} · {}", clock(*secs))).clicked() {
                        self.seek(secs - 3.0);
                    }
                }
            });
        }
        if !ui.ctx().egui_wants_keyboard_input() {
            let (space, left, right) = ui.input(|i| (i.key_pressed(egui::Key::Space), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
            if space {
                self.toggle();
            }
            if left {
                self.seek(now - 5.0);
            }
            if right {
                self.seek(now + 5.0);
            }
        }
        if !paused {
            ui.ctx().request_repaint_after(Duration::from_millis(15));
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self.media.Shutdown();
            let _ = MFShutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Precisa de um clip real: CLUTCH_CLIP=caminho cargo test player -- --ignored
    #[test]
    #[ignore]
    fn plays_a_real_clip() {
        let path = std::path::PathBuf::from(std::env::var_os("CLUTCH_CLIP").expect("defina CLUTCH_CLIP"));
        let mut player = Player::open(&egui::Context::default(), &path, 0.0).unwrap();
        let mut frame = None;
        for _ in 0..200 {
            std::thread::sleep(Duration::from_millis(50));
            if let Some(f) = player.grab() {
                if f.as_raw().chunks(4).any(|c| c[0] > 8 || c[1] > 8 || c[2] > 8) {
                    frame = Some(f);
                    break;
                }
            }
        }
        let frame = frame.expect("nenhum quadro com imagem");
        let (now, end) = unsafe { (player.media.GetCurrentTime(), player.media.GetDuration()) };
        println!("quadro {:?}, {now:.1} de {end:.1} s", frame.resolution());
        player.seek(end / 2.0);
        std::thread::sleep(Duration::from_millis(500));
        assert!(unsafe { player.media.GetCurrentTime() } >= end / 2.0 - 1.0);
    }
}
