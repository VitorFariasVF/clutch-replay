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

/// Pasta onde as miniaturas prontas ficam guardadas, para não decodificar o vídeo de novo.
fn cache_file(path: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (path, meta.len(), meta.modified().ok()).hash(&mut hasher);
    let dir = clutch_core::base::config::config_path().parent()?.join("miniaturas");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(format!("{:016x}.png", hasher.finish())))
}

/// Um quadro do meio do clip (ou dos primeiros segundos, nos longos), em 320 px de largura.
fn windows_thumbnail(path: &Path) -> Option<egui::ColorImage> {
    let cached = cache_file(path);
    if let Some(Ok(image)) = cached.as_ref().filter(|c| c.is_file()).map(image::open) {
        let image = image.to_rgba8();
        return Some(egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw()));
    }
    let mut frames = crate::frames::Frames::open(path).ok()?;
    let frame = frames.frame_at((frames.duration / 2.0).min(10.0))?.scaled(320);
    if let (Some(file), Some(image)) = (&cached, image::RgbaImage::from_raw(frame.w as u32, frame.h as u32, frame.px.clone())) {
        let _ = image.save(file);
    }
    Some(egui::ColorImage::from_rgba_unmultiplied([frame.w, frame.h], &frame.px))
}
