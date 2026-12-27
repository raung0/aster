//! Browser video playback and frame upload into egui textures.

use eframe::egui;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlVideoElement};

/// Browser-backed video player that uploads frames into an egui texture.
pub struct Player {
    context: egui::Context,
    video: HtmlVideoElement,
    canvas: HtmlCanvasElement,
    painter: CanvasRenderingContext2d,
    start: Option<f64>,
    last_frame_count: Option<u32>,
    last_frame_position: Option<f64>,
    play_error: std::rc::Rc<std::cell::RefCell<Option<String>>>,
    pub texture: Option<egui::TextureHandle>,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub volume: f64,
    pub loaded: bool,
    pub ended: bool,
    pub error: Option<String>,
}

impl Player {
    pub fn new(ctx: &egui::Context, volume: f64) -> Result<Self, String> {
        let document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or("Browser document is unavailable")?;
        let video = document
            .create_element("video")
            .ok()
            .and_then(|element| element.dyn_into::<HtmlVideoElement>().ok())
            .ok_or("Could not create browser video player")?;
        video.set_volume(volume / 100.);
        video.set_cross_origin(Some("anonymous"));
        let _ = video.set_attribute("playsinline", "");
        let canvas = document
            .create_element("canvas")
            .ok()
            .and_then(|element| element.dyn_into::<HtmlCanvasElement>().ok())
            .ok_or("Could not create video frame canvas")?;
        let painter = canvas
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|context| context.dyn_into::<CanvasRenderingContext2d>().ok())
            .ok_or("Could not create video frame renderer")?;
        Ok(Self {
            context: ctx.clone(),
            video,
            canvas,
            painter,
            start: None,
            last_frame_count: None,
            last_frame_position: None,
            play_error: Default::default(),
            texture: None,
            position: 0.,
            duration: 0.,
            paused: true,
            volume,
            loaded: false,
            ended: false,
            error: None,
        })
    }

    fn play(&self) -> Result<(), String> {
        let promise = self.video.play().map_err(|_| "Could not start playback")?;
        let error = self.play_error.clone();
        let context = self.context.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(reason) = wasm_bindgen_futures::JsFuture::from(promise).await {
                let name = property(&reason, "name").as_string();
                if name.as_deref() != Some("AbortError") {
                    let message = if name.as_deref() == Some("NotAllowedError") {
                        "Press play to start playback".into()
                    } else {
                        property(&reason, "message")
                            .as_string()
                            .unwrap_or_else(|| "Could not start playback".into())
                    };
                    *error.borrow_mut() = Some(message);
                    context.request_repaint();
                }
            }
        });
        Ok(())
    }

    /// Replace the current source and begin playback, optionally seeking on load.
    pub fn load(&mut self, url: &str, start: f64, trailer: bool) -> Result<(), String> {
        self.stop();
        self.play_error = Default::default();
        self.start = (start > 0.).then_some(start);
        self.position = start;
        self.video.set_muted(trailer);
        self.video.set_src(url);
        self.play()
    }

    pub fn stop(&mut self) {
        let _ = self.video.pause();
        let _ = self.video.remove_attribute("src");
        self.video.load();
        self.texture = None;
        self.last_frame_count = None;
        self.last_frame_position = None;
        self.start = None;
        self.position = 0.;
        self.duration = 0.;
        self.loaded = false;
        self.paused = true;
        self.ended = false;
        self.error = None;
    }

    pub fn tick(&mut self, width: usize, height: usize) {
        if self.video.get_attribute("src").is_none() {
            return;
        }
        if let Some(error) = self.video.error() {
            self.error = Some(format!("Browser playback failed: {}", error.message()));
            self.ended = true;
            return;
        }
        if let Some(error) = self.play_error.borrow_mut().take() {
            self.error = Some(error);
        }
        self.loaded = self.video.ready_state() >= 1;
        self.paused = self.video.paused();
        self.ended = self.video.ended();
        if self.loaded {
            self.duration = self.video.duration();
            if !self.duration.is_finite() {
                self.duration = 0.;
            }
            if let Some(start) = self.start.take() {
                self.seek(start);
            }
            self.position = self.video.current_time();
            if !self.paused {
                self.error = None;
            }
        }
        if !self.ended && (self.video.ready_state() < 2 || !self.paused || self.video.seeking()) {
            self.context
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        if self.video.ready_state() < 2 || self.video.seeking() {
            return;
        }
        let source_w = self.video.video_width();
        let source_h = self.video.video_height();
        if source_w == 0 || source_h == 0 || width == 0 || height == 0 {
            return;
        }
        // Bound canvas uploads to 1280×720 while preserving the requested aspect.
        let scale = (1280. / width as f64).min(720. / height as f64).min(1.);
        let w = (width as f64 * scale).round().max(1.) as u32;
        let h = (height as f64 * scale).round().max(1.) as u32;
        let quality = self.video.get_video_playback_quality();
        let presented = quality
            .total_video_frames()
            .saturating_sub(quality.dropped_video_frames());
        // Prefer the browser's presented-frame counter, falling back to time for
        // engines that do not expose a useful count.
        let unchanged = if presented > 0 {
            self.last_frame_count == Some(presented)
        } else {
            self.last_frame_position == Some(self.position)
        };
        if self.canvas.width() != w || self.canvas.height() != h {
            self.canvas.set_width(w);
            self.canvas.set_height(h);
        } else if unchanged {
            return;
        }
        self.last_frame_count = Some(presented);
        self.last_frame_position = Some(self.position);
        let fit = (f64::from(w) / f64::from(source_w)).min(f64::from(h) / f64::from(source_h));
        let video_w = f64::from(source_w) * fit;
        let video_h = f64::from(source_h) * fit;
        self.painter.clear_rect(0., 0., w.into(), h.into());
        let frame = self
            .painter
            .draw_image_with_html_video_element_and_dw_and_dh(
                &self.video,
                (f64::from(w) - video_w) / 2.,
                (f64::from(h) - video_h) / 2.,
                video_w,
                video_h,
            )
            .and_then(|_| self.painter.get_image_data(0., 0., w.into(), h.into()));
        if let Ok(frame) = frame {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &frame.data().0);
            if let Some(texture) = &mut self.texture {
                texture.set(image, egui::TextureOptions::LINEAR);
            } else {
                self.texture = Some(self.context.load_texture(
                    "video",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
        } else {
            self.error = Some("Could not read the browser video frame".into());
            self.ended = true;
        }
    }

    pub fn seek(&mut self, seconds: f64) {
        if seconds.is_finite() {
            self.last_frame_count = None;
            self.last_frame_position = None;
            self.video
                .set_current_time(seconds.clamp(0., self.duration));
            self.context.request_repaint();
        }
    }

    /// Seek relative to the most recently sampled playback position.
    pub fn relative(&mut self, seconds: f64) {
        self.seek(self.position + seconds);
    }

    pub fn toggle(&mut self) {
        let _ = self.cmd(&[
            "set",
            "pause",
            if self.video.paused() { "no" } else { "yes" },
        ]);
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.volume = volume.clamp(0., 100.);
        self.video.set_volume(self.volume / 100.);
    }

    pub fn cmd(&self, arguments: &[&str]) -> Result<(), String> {
        match arguments {
            ["set", "pause", "yes"] => self
                .video
                .pause()
                .map_err(|_| "Could not pause playback".into()),
            ["set", "pause", "no"] => self.play(),
            ["set", kind @ ("sid" | "aid"), id] => {
                let subtitles = *kind == "sid";
                let tracks = self.track_objects(subtitles);
                let selected = id.parse::<usize>().ok();
                if *id != "no" && !selected.is_some_and(|index| index < tracks.len()) {
                    return Err("Browser track is unavailable".into());
                }
                for (index, track) in tracks.iter().enumerate() {
                    let active = Some(index) == selected;
                    let result = if subtitles {
                        // Hidden tracks load cues without drawing over the shared player UI.
                        set_property(
                            track,
                            "mode",
                            if active { "hidden" } else { "disabled" }.into(),
                        )
                    } else {
                        set_property(track, "enabled", active.into())
                    };
                    result?;
                }
                Ok(())
            }
            _ => Err("Unsupported browser player command".into()),
        }
    }

    fn track_objects(&self, subtitles: bool) -> Vec<JsValue> {
        let list = property(
            self.video.as_ref(),
            if subtitles {
                "textTracks"
            } else {
                "audioTracks"
            },
        );
        let length = property(&list, "length").as_f64().unwrap_or(0.) as u32;
        (0..length)
            .filter_map(|index| js_sys::Reflect::get(&list, &index.into()).ok())
            .collect()
    }

    /// Return browser track IDs, labels, and selection state for the UI menu.
    pub fn tracks(&self, subtitles: bool) -> Vec<(String, String, bool)> {
        let mut rows: Vec<_> = self
            .track_objects(subtitles)
            .iter()
            .enumerate()
            .map(|(index, track)| {
                let label = property(track, "label")
                    .as_string()
                    .filter(|label| !label.is_empty())
                    .or_else(|| track_language(track))
                    .unwrap_or_else(|| format!("track {}", index + 1));
                let selected = if subtitles {
                    property(track, "mode")
                        .as_string()
                        .is_some_and(|mode| mode != "disabled")
                } else {
                    property(track, "enabled").as_bool().unwrap_or(false)
                };
                (index.to_string(), label, selected)
            })
            .collect();
        if !rows.is_empty() {
            let off = !rows.iter().any(|row| row.2);
            rows.insert(0, ("no".into(), "off".into(), off));
        }
        rows
    }

    pub fn track_language(&self, subtitles: bool, id: &str) -> Option<String> {
        if id == "no" {
            return Some("no".into());
        }
        let index = id.parse::<usize>().ok()?;
        self.track_objects(subtitles)
            .get(index)
            .and_then(track_language)
    }

    pub fn restore_language(&self, subtitles: bool, language: &str) -> bool {
        let kind = if subtitles { "sid" } else { "aid" };
        if language == "no" {
            return self.cmd(&["set", kind, language]).is_ok();
        }
        self.track_objects(subtitles)
            .iter()
            .position(|track| {
                track_language(track).is_some_and(|value| value.eq_ignore_ascii_case(language))
            })
            .is_some_and(|index| self.cmd(&["set", kind, &index.to_string()]).is_ok())
    }

    /// Collect visible text from active browser subtitle cues.
    pub fn subtitles(&self) -> String {
        self.track_objects(true)
            .iter()
            .flat_map(|track| {
                let cues = property(track, "activeCues");
                let length = property(&cues, "length").as_f64().unwrap_or(0.) as u32;
                (0..length).filter_map(move |index| {
                    let cue = js_sys::Reflect::get(&cues, &index.into()).ok()?;
                    property(&cue, "text").as_string()
                })
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

// HTMLMediaElement exposes different track objects by browser, so access the
// optional properties through Reflect instead of requiring a fixed JS type.
fn property(value: &JsValue, key: &str) -> JsValue {
    if !value.is_object() {
        return JsValue::UNDEFINED;
    }
    js_sys::Reflect::get(value, &key.into()).unwrap_or(JsValue::UNDEFINED)
}

fn set_property(value: &JsValue, key: &str, property: JsValue) -> Result<(), String> {
    if js_sys::Reflect::set(value, &key.into(), &property).unwrap_or(false) {
        Ok(())
    } else {
        Err("Could not select browser media track".into())
    }
}

fn track_language(track: &JsValue) -> Option<String> {
    property(track, "language")
        .as_string()
        .filter(|language| !language.is_empty())
}
