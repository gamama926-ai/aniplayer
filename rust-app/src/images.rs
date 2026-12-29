use crate::api::http_client;
use crate::cache;
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use std::collections::{HashMap, HashSet};
use tokio::sync::mpsc;

pub struct ImageCache {
    textures: HashMap<String, TextureHandle>,
    in_flight: HashSet<String>,
    failed: HashSet<String>,
    tx: mpsc::UnboundedSender<(String, Option<ColorImage>)>,
    rx: mpsc::UnboundedReceiver<(String, Option<ColorImage>)>,
    rt: tokio::runtime::Handle,
    ctx: Context,
}

impl ImageCache {
    pub fn new(rt: tokio::runtime::Handle, ctx: Context) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            textures: HashMap::new(),
            in_flight: HashSet::new(),
            failed: HashSet::new(),
            tx,
            rx,
            rt,
            ctx,
        }
    }

    pub fn poll(&mut self) {
        let mut uploaded = 0;
        while uploaded < 8 {
            match self.rx.try_recv() {
                Ok((url, Some(img))) => {
                    self.in_flight.remove(&url);
                    let tex = self.ctx.load_texture(url.clone(), img, TextureOptions::LINEAR);
                    self.textures.insert(url, tex);
                    uploaded += 1;
                }
                Ok((url, None)) => {
                    self.in_flight.remove(&url);
                    self.failed.insert(url);
                }
                Err(_) => break,
            }
        }
    }

    pub fn get(&mut self, url: &str) -> Option<&TextureHandle> {
        if url.is_empty() {
            return None;
        }
        if self.textures.contains_key(url) {
            return self.textures.get(url);
        }
        if !self.in_flight.contains(url) && !self.failed.contains(url) {
            self.in_flight.insert(url.to_string());
            let u = url.to_string();
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            self.rt.spawn(async move {
                let res = fetch_and_decode(&u).await;
                let _ = tx.send((u, res));
                ctx.request_repaint();
            });
        }
        None
    }

    pub fn clear_memory(&mut self) {
        self.textures.clear();
        self.failed.clear();
    }
}

async fn fetch_and_decode(url: &str) -> Option<ColorImage> {
    let url_for_disk = url.to_string();
    let cached = tokio::task::spawn_blocking(move || cache::load_poster_bytes(&url_for_disk))
        .await
        .ok()
        .flatten();

    let bytes = if let Some(b) = cached {
        b
    } else {
        let fetched = http_client().get(url).send().await.ok()?.bytes().await.ok()?.to_vec();
        let url_save = url.to_string();
        let bytes_save = fetched.clone();
        tokio::task::spawn_blocking(move || cache::save_poster_bytes(&url_save, &bytes_save));
        fetched
    };

    tokio::task::spawn_blocking(move || {
        let img = image::load_from_memory(&bytes).ok()?;
        let resized = if img.height() > 360 || img.width() > 360 {
            img.resize(320, 360, FilterType::Triangle)
        } else {
            img
        };
        let rgba = resized.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
    })
    .await
    .ok()
    .flatten()
}
