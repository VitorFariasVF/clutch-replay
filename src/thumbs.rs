//! Miniaturas dos vídeos, pedidas ao próprio Windows (as mesmas do Explorador).
use eframe::egui;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    thread,
};

type Done = Arc<Mutex<Vec<(PathBuf, Option<egui::ColorImage>)>>>;

pub struct Thumbs {
    ask: mpsc::Sender<PathBuf>,
    done: Done,
    /// `None` = pedida e ainda não chegou (ou o Windows não tem miniatura).
    ready: HashMap<PathBuf, Option<egui::TextureHandle>>,
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Self {
        let (ask, requests) = mpsc::channel::<PathBuf>();
        let done = Done::default();
        let (out, ctx) = (done.clone(), ctx.clone());
        // Uma thread só: gerar miniatura lê o vídeo e não pode travar a janela.
        thread::spawn(move || {
            for path in requests {
                let image = windows_thumbnail(&path);
                out.lock().unwrap().push((path, image));
                ctx.request_repaint();
            }
        });
        Self { ask, done, ready: HashMap::new() }
    }

    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<&egui::TextureHandle> {
        for (path, image) in self.done.lock().unwrap().drain(..) {
            let texture = image.map(|i| ctx.load_texture(path.display().to_string(), i, egui::TextureOptions::LINEAR));
            self.ready.insert(path, texture);
        }
        if !self.ready.contains_key(path) {
            self.ready.insert(path.to_path_buf(), None);
            let _ = self.ask.send(path.to_path_buf());
        }
        self.ready.get(path).and_then(Option::as_ref)
    }
}

#[cfg(windows)]
fn windows_thumbnail(path: &Path) -> Option<egui::ColorImage> {
    use windows::{
        core::HSTRING,
        Win32::{
            Foundation::SIZE,
            Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS},
            System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
            UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK},
        },
    };
    unsafe {
        // Repetir a inicialização na mesma thread não tem problema.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let bitmap = item.GetImage(SIZE { cx: 320, cy: 180 }, SIIGBF_BIGGERSIZEOK).ok()?;
        let mut info = BITMAP::default();
        GetObjectW(bitmap.into(), std::mem::size_of::<BITMAP>() as i32, Some((&mut info as *mut BITMAP).cast()));
        let (w, h) = (info.bmWidth, info.bmHeight);
        let mut pixels = vec![0u8; (w.max(0) * h.max(0) * 4) as usize];
        let mut header = BITMAPINFO::default();
        // Altura negativa: de cima para baixo.
        header.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let dc = GetDC(None);
        let lines = if pixels.is_empty() { 0 } else { GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS) };
        ReleaseDC(None, dc);
        let _ = DeleteObject(bitmap.into());
        if lines == 0 {
            return None;
        }
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels))
    }
}

#[cfg(not(windows))]
fn windows_thumbnail(_: &Path) -> Option<egui::ColorImage> {
    None
}
