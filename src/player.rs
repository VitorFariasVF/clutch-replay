//! Player dentro do app. O Windows (Media Engine) decodifica, toca o som e sincroniza; cada quadro
//! é copiado para uma textura da janela.
use crate::look::Palette;
use clutch_core::triggers::pubg::{self, Gray};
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
    /// Último quadro copiado (para treinar gatilhos nele).
    last: Option<egui::ColorImage>,
    volume: f32,
    speed: f64,
    /// Início e fim do corte, em segundos.
    cut: (Option<f64>, Option<f64>),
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
                Ok(Self { media, imaging, frame: None, texture: None, last: None, volume, speed: 1.0, cut: (None, None) })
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

    /// Último quadro mostrado, em cinza 640x360, para treinar um gatilho nele.
    pub fn gray_frame(&self) -> Option<Gray> {
        let image = self.last.as_ref()?;
        let [w, h] = image.resolution();
        let raw = image.as_raw();
        let px = (0..pubg::W * pubg::H)
            .map(|i| {
                let (x, y) = ((i % pubg::W) * w / pubg::W, (i / pubg::W) * h / pubg::H);
                let o = (y * w + x) * 4;
                ((u32::from(raw[o]) * 299 + u32::from(raw[o + 1]) * 587 + u32::from(raw[o + 2]) * 114) / 1000) as u8
            })
            .collect();
        Some(Gray { w: pubg::W, h: pubg::H, px })
    }

    /// Posição atual, em segundos.
    pub fn position(&self) -> f64 {
        unsafe { self.media.GetCurrentTime() }
    }

    pub fn pause(&self) {
        unsafe {
            let _ = self.media.Pause();
        }
    }

    fn step(&self, forward: bool) {
        unsafe {
            self.pause();
            if forward {
                if let Ok(ex) = self.media.cast::<IMFMediaEngineEx>() {
                    let _ = ex.FrameStep(true);
                }
            } else {
                // Um quadro para trás: o Windows só anda para a frente, então volta 1/30 s.
                self.seek(self.media.GetCurrentTime() - 1.0 / 30.0);
            }
        }
    }

    fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
        unsafe {
            let _ = self.media.SetPlaybackRate(speed);
        }
    }

    /// Vídeo, linha do tempo (com um marcador por evento), controles, corte e tela cheia.
    pub fn show(&mut self, ui: &mut egui::Ui, p: Palette, width: f32, events: &[(String, f64)], zoomed: bool) -> Action {
        let mut action = Action::None;
        if let Some(image) = self.grab() {
            match &mut self.texture {
                Some(t) => t.set(image.clone(), egui::TextureOptions::LINEAR),
                None => self.texture = Some(ui.ctx().load_texture("player", image.clone(), egui::TextureOptions::LINEAR)),
            }
            self.last = Some(image);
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
        if video.double_clicked() {
            action = Action::Fullscreen(!zoomed);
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
        // O trecho do corte aparece sobre a barra.
        if let (Some(a), Some(b)) = (self.cut.0, self.cut.1) {
            ui.painter().rect_filled(Rect::from_min_max(pos2(at(a.min(b)), bar.top() + 2.0), pos2(at(a.max(b)), bar.bottom() - 2.0)), 2, p.accent.gamma_multiply(0.35));
        }
        for mark in [self.cut.0, self.cut.1].into_iter().flatten() {
            ui.painter().rect_filled(Rect::from_center_size(pos2(at(mark), bar.center().y), vec2(2.0, 20.0)), 0, p.text);
        }
        for (_, secs) in events {
            ui.painter().rect_filled(Rect::from_center_size(pos2(at(*secs), bar.center().y), vec2(3.0, 16.0)), 1, p.text);
        }
        ui.painter().circle_filled(pos2(at(now), bar.center().y), 7.0, p.accent);
        if let Some(pointer) = track.interact_pointer_pos() {
            self.seek(f64::from((pointer.x - bar.left()) / bar.width()) * end);
        }

        let clock = |s: f64| format!("{}:{:02}", s as u64 / 60, s as u64 % 60);
        ui.horizontal_wrapped(|ui| {
            if ui.add_sized([90.0, crate::look::CONTROL_HEIGHT], egui::Button::new(if paused { "Tocar" } else { "Pausar" })).clicked() {
                self.toggle();
            }
            if ui.button("−5 s").clicked() {
                self.seek(now - 5.0);
            }
            if ui.button("+5 s").clicked() {
                self.seek(now + 5.0);
            }
            if ui.button("‹ quadro").on_hover_text("Um quadro para trás").clicked() {
                self.step(false);
            }
            if ui.button("quadro ›").on_hover_text("Um quadro para a frente").clicked() {
                self.step(true);
            }
            ui.label(format!("{} / {}", clock(now), clock(end)));
            let mut speed = self.speed;
            egui::ComboBox::from_id_salt("velocidade").width(80.0).selected_text(format!("{speed}x")).show_ui(ui, |ui| {
                for s in [0.1, 0.25, 0.5, 1.0, 1.5, 2.0] {
                    ui.selectable_value(&mut speed, s, format!("{s}x"));
                }
            });
            if speed != self.speed {
                self.set_speed(speed);
            }
            if ui.button(if zoomed { "Sair da tela cheia" } else { "Tela cheia" }).clicked() {
                action = Action::Fullscreen(!zoomed);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Volume");
            if ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false)).changed() {
                unsafe {
                    let _ = self.media.SetVolume(f64::from(self.volume));
                }
            }
            if ui.button("Marcar início").clicked() {
                self.cut.0 = Some(now);
            }
            if ui.button("Marcar fim").clicked() {
                self.cut.1 = Some(now);
            }
            if let (Some(a), Some(b)) = self.cut {
                let (a, b) = (a.min(b), a.max(b));
                ui.label(format!("Corte {} → {}", clock(a), clock(b)));
                if ui.add_enabled(b - a >= 0.5, egui::Button::new("Salvar corte")).on_hover_text("Cria outro arquivo; o original não muda. O corte começa no quadro-chave anterior ao início (até 2 s antes).").clicked() {
                    action = Action::Trim(a, b);
                }
                if ui.button("Limpar").clicked() {
                    self.cut = (None, None);
                }
            }
            if ui.button("Treinar gatilho").on_hover_text("Marcar o aviso neste quadro para o app reconhecer sozinho").clicked() {
                action = Action::Train;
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
            let (space, left, right, esc) = ui.input(|i| (i.key_pressed(egui::Key::Space), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::Escape)));
            if space {
                self.toggle();
            }
            if left {
                self.seek(now - 5.0);
            }
            if right {
                self.seek(now + 5.0);
            }
            if esc && zoomed {
                action = Action::Fullscreen(false);
            }
        }
        if !paused {
            ui.ctx().request_repaint_after(Duration::from_millis(15));
        }
        action
    }
}

/// O que o usuário pediu no player e que a tela da Biblioteca precisa atender.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    None,
    Fullscreen(bool),
    /// Salvar o corte (início, fim) em segundos.
    Trim(f64, f64),
    /// Treinar um gatilho no quadro atual.
    Train,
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
