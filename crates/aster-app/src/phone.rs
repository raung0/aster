//! Native phone touchpad server and its input event bridge.

use std::{
    collections::VecDeque,
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket},
    sync::mpsc::{self, Receiver, SyncSender, TrySendError},
};

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use eframe::egui::{self, Event, Key, Modifiers, MouseWheelUnit, RawInput, Vec2};
use serde::Deserialize;

const PAGE: &str = include_str!("../../../assets/phone.html");

#[derive(Clone, Copy, Deserialize)]
struct Velocity {
    x: f32,
    y: f32,
}

impl Velocity {
    fn points_per_second(self) -> Vec2 {
        Vec2::new(self.x.clamp(-6000., 6000.), self.y.clamp(-6000., 6000.))
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Input {
    Pan {
        x: f32,
        y: f32,
    },
    Scroll {
        x: f32,
        y: f32,
        velocity: Option<Velocity>,
    },
    Zoom {
        factor: f32,
        velocity: Option<Velocity>,
    },
    ScrollEnd {
        cancelled: bool,
        velocity: Option<Velocity>,
    },
    ZoomEnd {
        cancelled: bool,
        velocity: Option<Velocity>,
    },
    Release {
        velocity: Option<Velocity>,
    },
    Select,
    TwoFingerTap,
    Back,
    Menu,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Packet {
    Batch(Vec<Input>),
    Single(Input),
}

struct ServerState {
    token: String,
    tx: SyncSender<Packet>,
    ctx: egui::Context,
}

pub(crate) struct Controller {
    /// First local address discovered for the touchpad server.
    pub url: String,
    port: u16,
    token: String,
    rx: Receiver<Packet>,
    pending: VecDeque<Input>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Controller {
    /// Start the authenticated local HTTP server and its input worker.
    pub fn start(ctx: &egui::Context) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let host = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .and_then(|socket| {
                // A UDP connect selects the default interface without sending a packet.
                socket.connect(SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 9))?;
                socket.local_addr()
            })
            .map(|addr| addr.ip().to_string())
            .unwrap_or_else(|_| Ipv4Addr::LOCALHOST.to_string());
        let mut secret = [0; 12];
        getrandom::fill(&mut secret).map_err(|err| io::Error::other(err.to_string()))?;
        let token = secret
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let url = format!("http://{host}:{port}/{token}");
        let (tx, rx) = mpsc::sync_channel(64);
        let (stop, shutdown) = tokio::sync::oneshot::channel();
        let state = std::sync::Arc::new(ServerState {
            token: token.clone(),
            tx,
            ctx: ctx.clone(),
        });
        let router = Router::new()
            .route("/{token}", get(page).post(input))
            .layer(DefaultBodyLimit::max(4096))
            .with_state(state);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        let listener = {
            let _guard = runtime.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        std::thread::Builder::new()
            .name("phone-controller".into())
            .spawn(move || {
                runtime.block_on(async move {
                    tokio::select! {
                        result = axum::serve(listener, router) => {
                            if let Err(err) = result {
                                eprintln!("Phone controller stopped: {err}");
                            }
                        }
                        _ = shutdown => {}
                    }
                });
            })?;
        Ok(Self {
            url,
            port,
            token,
            rx,
            pending: VecDeque::new(),
            stop: Some(stop),
        })
    }

    /// Return reachable IPv4 URLs for the phone touchpad.
    pub fn urls(&self) -> io::Result<Vec<String>> {
        let mut addresses = if_addrs::get_if_addrs()?
            .into_iter()
            .filter_map(|interface| match interface.ip() {
                std::net::IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
                _ => None,
            })
            .collect::<Vec<_>>();
        addresses.push(Ipv4Addr::LOCALHOST);
        addresses.sort_unstable_by_key(|ip| (ip.is_loopback(), *ip));
        addresses.dedup();
        Ok(addresses
            .into_iter()
            .map(|host| format!("http://{host}:{}/{}", self.port, self.token))
            .collect())
    }

    /// Translate queued phone packets into egui events for the next app frame.
    pub fn read(
        &mut self,
        ctx: &egui::Context,
        raw: &mut RawInput,
        gesture: &mut crate::input::Adapter,
    ) {
        while let Some(mut input) = self.next_input() {
            // Combine motion already waiting for this frame, stopping before
            // a different gesture or its release so those retain their order.
            if matches!(input, Input::Scroll { .. } | Input::Zoom { .. }) {
                for _ in 0..24 {
                    let Some(next) = self.next_input() else { break };
                    match (&mut input, next) {
                        (
                            Input::Scroll { x, y, velocity },
                            Input::Scroll {
                                x: dx,
                                y: dy,
                                velocity: next_velocity,
                            },
                        ) => {
                            *x += dx;
                            *y += dy;
                            *velocity = next_velocity.or(*velocity);
                        }
                        (
                            Input::Zoom { factor, velocity },
                            Input::Zoom {
                                factor: next_factor,
                                velocity: next_velocity,
                            },
                        ) => {
                            *factor *= next_factor.clamp(0.5, 2.);
                            *velocity = next_velocity.or(*velocity);
                        }
                        _ => {
                            self.pending.push_front(next);
                            break;
                        }
                    }
                }
            }
            match input {
                Input::Pan { x, y } => {
                    gesture.phone_pan();
                    raw.events.push(Event::MouseMoved(delta(x, y)));
                }
                Input::Scroll { x, y, velocity } => {
                    gesture.phone_motion(false, velocity.map(Velocity::points_per_second));
                    raw.events.push(Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: delta(x, y),
                        modifiers: Modifiers::NONE,
                    });
                }
                Input::Zoom { factor, velocity } => {
                    gesture.phone_motion(true, velocity.map(Velocity::points_per_second));
                    raw.events.push(Event::Zoom(factor.clamp(0.3, 3.)));
                }
                Input::ScrollEnd {
                    cancelled,
                    velocity,
                } => {
                    gesture.phone_finish(
                        false,
                        cancelled,
                        velocity.map(Velocity::points_per_second),
                    );
                }
                Input::ZoomEnd {
                    cancelled,
                    velocity,
                } => {
                    gesture.phone_finish(
                        true,
                        cancelled,
                        velocity.map(Velocity::points_per_second),
                    );
                }
                Input::Release { velocity } => {
                    gesture.phone_release(velocity.map_or(Vec2::ZERO, Velocity::points_per_second));
                }
                Input::Select | Input::TwoFingerTap | Input::Back | Input::Menu => {
                    let key = match input {
                        Input::Select => Key::Enter,
                        Input::TwoFingerTap => crate::input::TWO_FINGER_TAP_KEY,
                        Input::Back => Key::Escape,
                        _ => Key::Tab,
                    };
                    for pressed in [true, false] {
                        raw.events.push(Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        });
                    }
                }
            }
            if !matches!(input, Input::Pan { .. }) {
                // Keep discrete actions in separate frames.
                ctx.request_repaint();
                return;
            }
        }
    }

    fn next_input(&mut self) -> Option<Input> {
        if self.pending.is_empty() {
            match self.rx.try_recv().ok()? {
                Packet::Batch(inputs) => self.pending.extend(inputs),
                Packet::Single(input) => self.pending.push_back(input),
            }
        }
        self.pending.pop_front()
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

fn delta(x: f32, y: f32) -> Vec2 {
    Vec2::new(x.clamp(-512., 512.), y.clamp(-512., 512.))
}

// Serve the page only through its unguessable path token.
async fn page(
    Path(token): Path<String>,
    State(state): State<std::sync::Arc<ServerState>>,
) -> Response {
    if token != state.token {
        return StatusCode::NOT_FOUND.into_response();
    }
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_FRAME_OPTIONS, "DENY"),
        ],
        Html(PAGE),
    )
        .into_response()
}

// Bound packet batches before enqueueing them so one request cannot monopolize a frame.
async fn input(
    Path(token): Path<String>,
    State(state): State<std::sync::Arc<ServerState>>,
    Json(input): Json<Packet>,
) -> StatusCode {
    if token != state.token {
        return StatusCode::NOT_FOUND;
    }
    if matches!(&input, Packet::Batch(inputs) if inputs.is_empty() || inputs.len() > 24) {
        return StatusCode::BAD_REQUEST;
    }
    match state.tx.try_send(input) {
        Ok(()) => {
            state.ctx.request_repaint();
            StatusCode::NO_CONTENT
        }
        Err(TrySendError::Full(_)) => StatusCode::TOO_MANY_REQUESTS,
        Err(TrySendError::Disconnected(_)) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn phone_http_requests_drive_desktop_input() {
        let ctx = egui::Context::default();
        let mut controller = Controller::start(&ctx).unwrap();
        let port_and_path = controller.url.rsplit_once(':').unwrap().1;
        let url = format!("http://127.0.0.1:{port_and_path}");
        let urls = controller.urls().unwrap();
        assert!(urls.contains(&url));
        assert!(urls.iter().all(|url| url.ends_with(port_and_path)));
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap();

        let page = client.get(&url).send().unwrap().error_for_status().unwrap();
        assert!(page.text().unwrap().contains("Aster Touchpad"));
        let wrong_url = format!("{}/wrong-token", url.rsplit_once('/').unwrap().0);
        let rejected = client
            .post(wrong_url)
            .json(&json!({ "type": "back" }))
            .send()
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::NOT_FOUND);

        for input in [
            json!({ "type": "pan", "x": 20., "y": -10. }),
            json!({ "type": "select" }),
            json!({ "type": "release", "velocity": { "x": 820., "y": -140. } }),
            json!([
                { "type": "scroll", "x": 0., "y": 20. },
                { "type": "scroll", "x": 0., "y": 25. }
            ]),
        ] {
            let response = client.post(&url).json(&input).send().unwrap();
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
        }

        let mut adapter = crate::input::Adapter::default();
        for index in 0..3 {
            let mut raw = RawInput::default();
            controller.read(&ctx, &mut raw, &mut adapter);
            let _ = ctx.run(raw, |ctx| {
                let gesture = adapter.read(ctx, 1. / 60.);
                assert!(!gesture.back);
                match index {
                    0 => {
                        assert_eq!(gesture.pan, Vec2::new(20., -10.));
                        assert!(ctx.input(|input| input.key_pressed(Key::Enter)));
                    }
                    1 => {
                        assert!(gesture.finger_released);
                        assert_eq!(gesture.pan_release_velocity, Vec2::new(820., -140.));
                    }
                    2 => assert_eq!(gesture.sheet_delta, 45.),
                    _ => unreachable!(),
                }
            });
        }
        for _ in 0..20 {
            let _ = ctx.run(RawInput::default(), |ctx| {
                let gesture = adapter.read(ctx, 1. / 60.);
                assert!(gesture.sheet_active && !gesture.sheet_released);
            });
        }
        let response = client
            .post(&url)
            .json(&json!([
                { "type": "scroll_end", "cancelled": false, "velocity": { "x": 0., "y": 560. } },
                { "type": "zoom", "factor": 1.2 },
                { "type": "zoom_end", "cancelled": true, "velocity": { "x": 2., "y": 0. } },
                { "type": "scroll", "x": -38., "y": 0., "velocity": { "x": -540., "y": 0. } },
                { "type": "scroll_end", "cancelled": false, "velocity": { "x": -720., "y": 0. } }
            ]))
            .send()
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        for index in 0..5 {
            let mut raw = RawInput::default();
            controller.read(&ctx, &mut raw, &mut adapter);
            let _ = ctx.run(raw, |ctx| {
                let gesture = adapter.read(ctx, 1. / 60.);
                match index {
                    0 => {
                        assert!(gesture.sheet_released && !gesture.swipe_cancelled);
                        assert_eq!(gesture.sheet_velocity, Some(560.));
                    }
                    1 => assert!((gesture.zoom - 1.2).abs() < 0.001 && gesture.active),
                    2 => {
                        assert!(gesture.released && gesture.pinch_cancelled);
                        assert_eq!(gesture.pinch_velocity, Some(0.));
                    }
                    3 => {
                        assert!(gesture.swipe_active);
                        assert_eq!(gesture.swipe_velocity, -3.);
                    }
                    4 => {
                        assert!(gesture.swipe_released);
                        assert_eq!(gesture.swipe_velocity, -4.);
                    }
                    _ => unreachable!(),
                }
            });
        }
    }
}
