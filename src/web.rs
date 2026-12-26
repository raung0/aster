#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("Build aster-web for wasm32-unknown-unknown");
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use eframe::egui::{self, *};
    use serde_json::{json, Value};
    use std::{cell::RefCell, collections::HashMap, rc::Rc};
    use url::Url;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::spawn_local;
    type Result<T> = std::result::Result<T, String>;
    #[derive(Clone)]
    struct Api {
        base: Url,
        token: String,
        user: String,
    }
    impl Api {
        async fn request(&self, path: &str, body: Option<Value>) -> Result<Value> {
            let url = self.base.join(path).map_err(|e| e.to_string())?;
            let client = reqwest::Client::new();
            let auth = format!("MediaBrowser Client=\"aster\", Device=\"Browser\", DeviceId=\"aster-web\", Version=\"0.1.0\", Token=\"{}\"", self.token);
            let req = match body {
                Some(b) => client.post(url).json(&b),
                None => client.get(url),
            };
            let res = req
                .header("Authorization", auth)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !res.status().is_success() {
                return Err(format!("Server returned {}", res.status()));
            }
            let text = res.text().await.map_err(|e| e.to_string())?;
            if text.is_empty() {
                Ok(Value::Null)
            } else {
                serde_json::from_str(&text).map_err(|e| e.to_string())
            }
        }
        async fn login(mut self, name: String, password: String) -> Result<Self> {
            let v = self
                .request(
                    "Users/AuthenticateByName",
                    Some(json!({"Username":name,"Pw":password})),
                )
                .await?;
            self.token = v["AccessToken"].as_str().ok_or("Missing token")?.into();
            self.user = v["User"]["Id"].as_str().ok_or("Missing user ID")?.into();
            Ok(self)
        }
        fn media(&self, path: &str) -> Result<Url> {
            let mut u = self.base.join(path).map_err(|e| e.to_string())?;
            u.query_pairs_mut().append_pair("api_key", &self.token);
            Ok(u)
        }
    }
    enum Reply {
        Base(Result<Url>),
        Login(Result<Api>),
        Items(Result<Value>),
        Register(Result<()>),
        Cover(String, Option<ColorImage>),
    }
    struct App {
        base: Option<Url>,
        api: Option<Api>,
        name: String,
        password: String,
        error: String,
        busy: bool,
        inbox: Rc<RefCell<Vec<Reply>>>,
        items: Vec<Value>,
        parents: Vec<Option<String>>,
        covers: HashMap<String, Option<TextureHandle>>,
    }
    impl App {
        fn new(ctx: &Context) -> Self {
            let mut app = Self {
                base: None,
                api: None,
                name: String::new(),
                password: String::new(),
                error: String::new(),
                busy: true,
                inbox: Default::default(),
                items: vec![],
                parents: vec![None],
                covers: HashMap::new(),
            };
            app.job(ctx, async {
                Reply::Base(
                    async {
                        let origin = web_sys::window()
                            .ok_or("No browser window")?
                            .location()
                            .origin()
                            .map_err(|_| "No origin")?;
                        let text = reqwest::get(format!("{origin}/url.txt"))
                            .await
                            .map_err(|e| e.to_string())?
                            .error_for_status()
                            .map_err(|e| e.to_string())?
                            .text()
                            .await
                            .map_err(|e| e.to_string())?;
                        let mut url = Url::parse(&origin)
                            .map_err(|e| e.to_string())?
                            .join(text.trim())
                            .map_err(|e| e.to_string())?;
                        if text.trim().is_empty() || !matches!(url.scheme(), "http" | "https") {
                            return Err("Invalid url.txt".into());
                        }
                        if !url.path().ends_with('/') {
                            let path = format!("{}/", url.path());
                            url.set_path(&path);
                        }
                        Ok(url)
                    }
                    .await,
                )
            });
            app
        }
        fn job(&self, ctx: &Context, task: impl std::future::Future<Output = Reply> + 'static) {
            let inbox = self.inbox.clone();
            let ctx = ctx.clone();
            spawn_local(async move {
                inbox.borrow_mut().push(task.await);
                ctx.request_repaint();
            });
        }
        fn load(&mut self, ctx: &Context) {
            let Some(api) = self.api.clone() else { return };
            self.busy = true;
            let path = match self.parents.last().cloned().flatten() {
                Some(id) => format!(
                    "Items?UserId={}&ParentId={id}&SortBy=SortName&Fields=Overview",
                    api.user
                ),
                None => format!("Users/{}/Views", api.user),
            };
            self.job(
                ctx,
                async move { Reply::Items(api.request(&path, None).await) },
            );
        }
        fn cover(&mut self, ctx: &Context, id: &str) {
            if self.covers.contains_key(id) {
                return;
            }
            let Some(api) = self.api.as_ref() else { return };
            let Ok(url) = api.media(&format!("Items/{id}/Images/Primary?maxWidth=240")) else {
                return;
            };
            self.covers.insert(id.into(), None);
            let id = id.to_owned();
            self.job(ctx, async move {
                let img = async {
                    let bytes = reqwest::get(url)
                        .await
                        .ok()?
                        .error_for_status()
                        .ok()?
                        .bytes()
                        .await
                        .ok()?;
                    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
                    Some(ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    ))
                }
                .await;
                Reply::Cover(id, img)
            });
        }
    }
    impl eframe::App for App {
        fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
            let replies = std::mem::take(&mut *self.inbox.borrow_mut());
            for reply in replies {
                match reply {
                    Reply::Cover(id, img) => {
                        self.covers.insert(
                            id.clone(),
                            img.map(|i| ctx.load_texture(id, i, TextureOptions::LINEAR)),
                        );
                    }
                    Reply::Base(r) => {
                        self.busy = false;
                        match r {
                            Ok(v) => self.base = Some(v),
                            Err(e) => self.error = e,
                        }
                    }
                    Reply::Login(r) => {
                        self.busy = false;
                        match r {
                            Ok(v) => {
                                self.api = Some(v);
                                self.password.clear();
                                self.load(ctx)
                            }
                            Err(e) => self.error = e,
                        }
                    }
                    Reply::Items(r) => {
                        self.busy = false;
                        match r {
                            Ok(v) => {
                                self.items = v["Items"].as_array().cloned().unwrap_or_default()
                            }
                            Err(e) => self.error = e,
                        }
                    }
                    Reply::Register(r) => {
                        self.busy = false;
                        self.error = match r {
                            Ok(()) => "Account created. Log in.".into(),
                            Err(e) => e,
                        }
                    }
                }
            }
            CentralPanel::default().show(ctx, |ui| {
                ui.heading("aster");
                if !self.error.is_empty() {
                    ui.label(&self.error);
                }
                if self.busy {
                    ui.spinner();
                }
                if self.api.is_none() {
                    ui.add(TextEdit::singleline(&mut self.name).hint_text("username"));
                    ui.add(
                        TextEdit::singleline(&mut self.password)
                            .password(true)
                            .hint_text("password"),
                    );
                    ui.add_enabled_ui(!self.busy && self.base.is_some(), |ui| {
                        if ui.button("login").clicked() {
                            self.busy = true;
                            self.error.clear();
                            let api = Api {
                                base: self.base.clone().unwrap(),
                                token: String::new(),
                                user: String::new(),
                            };
                            let name = self.name.clone();
                            let pw = self.password.clone();
                            self.job(ctx, async move { Reply::Login(api.login(name, pw).await) });
                        }
                        if ui.button("register").clicked() {
                            self.busy = true;
                            self.error.clear();
                            let name = self.name.clone();
                            let pw = self.password.clone();
                            self.job(ctx, async move {
                                Reply::Register(
                                    async {
                                        let origin = web_sys::window()
                                            .ok_or("No window")?
                                            .location()
                                            .origin()
                                            .map_err(|_| "No origin")?;
                                        reqwest::Client::new()
                                            .post(format!("{origin}/register"))
                                            .json(&json!({"Username":name,"Pw":pw}))
                                            .send()
                                            .await
                                            .map_err(|e| e.to_string())?
                                            .error_for_status()
                                            .map_err(|e| format!("Registration failed: {e}"))?;
                                        Ok(())
                                    }
                                    .await,
                                )
                            });
                        }
                    });
                    return;
                }
                if ui.button("logout").clicked() {
                    self.api = None;
                    self.items.clear();
                    self.covers.clear();
                    self.parents = vec![None];
                    return;
                }
                if self.parents.len() > 1 && ui.button("back").clicked() && !self.busy {
                    self.parents.pop();
                    self.load(ctx);
                }
                ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for item in self.items.clone() {
                            let Some(id) = item["Id"].as_str() else {
                                continue;
                            };
                            let name = item["Name"].as_str().unwrap_or("");
                            ui.vertical(|ui| {
                                self.cover(ctx, id);
                                if let Some(Some(tex)) = self.covers.get(id) {
                                    ui.add(
                                        egui::Image::new(tex).fit_to_exact_size(vec2(120., 180.)),
                                    );
                                }
                                if ui.add_enabled(!self.busy, Button::new(name)).clicked() {
                                    if item["IsFolder"].as_bool().unwrap_or(false)
                                        || self.parents.len() == 1
                                    {
                                        self.parents.push(Some(id.into()));
                                        self.load(ctx);
                                    } else if let Some(api) = &self.api {
                                        if let Ok(url) =
                                            api.media(&format!("Videos/{id}/stream?static=true"))
                                        {
                                            let _ = web_sys::window()
                                                .unwrap()
                                                .open_with_url(url.as_str());
                                        }
                                    }
                                }
                            });
                        }
                    });
                });
            });
        }
    }
    pub fn start() {
        spawn_local(async {
            let canvas = web_sys::window()
                .unwrap()
                .document()
                .unwrap()
                .get_element_by_id("aster")
                .unwrap()
                .dyn_into::<web_sys::HtmlCanvasElement>()
                .unwrap();
            eframe::WebRunner::new()
                .start(
                    canvas,
                    eframe::WebOptions::default(),
                    Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
                )
                .await
                .expect("aster web startup failed");
        });
    }
}
#[cfg(target_arch = "wasm32")]
fn main() {
    browser::start();
}
