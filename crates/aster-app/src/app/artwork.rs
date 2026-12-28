//! Artwork request tracking, background decoding, and texture caching.

use super::*;

pub(super) struct Artwork {
    #[cfg(not(target_arch = "wasm32"))]
    image_tx: crossbeam_channel::Sender<ImageJob>,
    textures: HashMap<String, (TextureHandle, f32)>,
    pending: HashSet<String>,
    failed: HashMap<String, f32>,
}

impl Artwork {
    pub(super) fn new(_context: &Context, _tx: &mpsc::Sender<Reply>) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let image_tx = {
            let (send, receive) = crossbeam_channel::unbounded::<ImageJob>();
            // Decode artwork off the UI thread, with a small fixed worker pool.
            for _ in 0..4 {
                let tx = _tx.clone();
                let rx = receive.clone();
                let ctx = _context.clone();
                std::thread::spawn(move || {
                    while let Ok(job) = rx.recv() {
                        let _ = tx.send(platform::run_io(job.run()));
                        ctx.request_repaint();
                    }
                });
            }
            send
        };
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            image_tx,
            textures: HashMap::new(),
            pending: HashSet::new(),
            failed: HashMap::new(),
        }
    }

    pub(super) fn clear(&mut self) {
        self.textures.clear();
        self.pending.clear();
        self.failed.clear();
    }

    pub(super) fn can_prefetch(&self) -> bool {
        self.pending.len() < 12
    }

    /// Keep cached textures alive while a transition scene still references them.
    pub(super) fn textures_used_at(&self, clock: f32) -> impl Iterator<Item = TextureHandle> + '_ {
        self.textures
            .values()
            .filter(move |(_, last_used)| *last_used == clock)
            .map(|(texture, _)| texture.clone())
    }

    pub(super) fn receive(
        &mut self,
        ctx: &Context,
        key: String,
        result: JResult<ColorImage>,
        clock: f32,
    ) -> bool {
        if !self.pending.remove(&key) {
            return false;
        }
        let Ok(image) = result else {
            self.failed.insert(key, clock + 15.);
            ctx.request_repaint_after(std::time::Duration::from_secs(15));
            return false;
        };
        // Evict the least recently requested texture before growing past the cap.
        if self.textures.len() >= 640 {
            if let Some(oldest) = self
                .textures
                .iter()
                .min_by(|(_, (_, a)), (_, (_, b))| a.total_cmp(b))
                .map(|(key, _)| key.clone())
            {
                self.textures.remove(&oldest);
            }
        }
        let texture = ctx.load_texture(&key, image, TextureOptions::LINEAR);
        self.textures.insert(key, (texture, clock));
        true
    }
}

struct ImageJob {
    api: Jellyfin,
    key: String,
    id: String,
    kind: String,
    width: u32,
    tag: String,
    soften_background: bool,
}
impl ImageJob {
    async fn run(self) -> Reply {
        let Self {
            api,
            key,
            id,
            kind,
            width,
            tag,
            soften_background,
        } = self;
        Reply::Image(
            key,
            api.image(&id, &kind, width, &tag).await.map(|img| {
                // Soften the fallback when the source has too few pixels for a landscape crop.
                let effective_width = (img.width() as f32).min(img.height() as f32 * 16. / 9.);
                let img = if soften_background && effective_width < 1600. {
                    image::imageops::fast_blur(&img, (effective_width * 0.003).max(1.))
                } else {
                    img
                };
                ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                )
            }),
        )
    }
}

impl App {
    pub(super) fn image(&mut self, item: &Item, kind: &str) -> Option<TextureHandle> {
        self.image_with_loading(item, kind).0
    }

    pub(super) fn image_with_loading(
        &mut self,
        item: &Item,
        kind: &str,
    ) -> (Option<TextureHandle>, bool) {
        if kind == "Primary"
            && !item.has_primary()
            && item.kind != "Episode"
            && item.kind != "Audio"
        {
            return (None, false);
        }
        let inherited = kind == "ResumeParentBackdrop";
        let (kind, width, soften_background) = match kind {
            "Preview" => ("Primary", 1920, false),
            "Backdrop" => ("Backdrop", 1920, false),
            "Logo" => ("Logo", 640, false),
            "ResumeBackdrop" | "ResumeParentBackdrop" => ("Backdrop", 2560, true),
            "ResumePrimary" => ("Primary", 2560, true),
            _ => (kind, 320, false),
        };
        let (id, tag) = if inherited {
            let Some(id) = item
                .parent_backdrop_item_id
                .as_deref()
                .or(item.series_id.as_deref())
            else {
                return (None, false);
            };
            (id, item.parent_backdrop_image_tags.first())
        } else if kind == "Backdrop" {
            (item.id.as_str(), item.backdrop_image_tags.first())
        } else {
            (item.id.as_str(), item.image_tags.get(kind))
        };
        let tag = tag.cloned().unwrap_or_default();
        let key = format!("{}:{id}:{kind}:{width}:{tag}", self.image_generation);
        if let Some((texture, last_used)) = self.artwork.textures.get_mut(&key) {
            *last_used = self.clock;
            return (Some(texture.clone()), false);
        }
        if let Some(&retry_at) = self.artwork.failed.get(&key) {
            if self.clock < retry_at {
                return (None, false);
            }
            self.artwork.failed.remove(&key);
        }
        if self.artwork.pending.contains(&key) || self.artwork.pending.len() >= 48 {
            return (None, self.session.is_some());
        }
        if let Some(api) = self.session.clone() {
            self.artwork.pending.insert(key.clone());
            let job = ImageJob {
                api,
                key,
                id: id.into(),
                kind: kind.into(),
                width,
                tag,
                soften_background,
            };
            #[cfg(not(target_arch = "wasm32"))]
            let _ = self.artwork.image_tx.send(job);
            #[cfg(target_arch = "wasm32")]
            self.job(&self.context, job.run());
            return (None, true);
        }
        (None, false)
    }
}
