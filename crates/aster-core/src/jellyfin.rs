//! Jellyfin API models, session persistence, and HTTP operations.

#[cfg(not(target_arch = "wasm32"))]
use reqwest::blocking::Client;
use reqwest::header::AUTHORIZATION;
#[cfg(target_arch = "wasm32")]
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

macro_rules! io {
    ($operation:expr) => {{
        #[cfg(target_arch = "wasm32")]
        {
            $operation.await
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            $operation
        }
    }};
}
use url::Url;

/// Result type used by the Jellyfin client, with readable API error messages.
pub type Result<T> = std::result::Result<T, String>;

/// Per-user playback and favorite state returned with a media item.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct UserData {
    /// Resume position in Jellyfin's 100 ns ticks.
    pub playback_position_ticks: i64,
    pub played_percentage: Option<f64>,
    pub played: bool,
    pub is_favorite: bool,
}
/// A media item or library container returned by Jellyfin.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Item {
    pub id: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub overview: Option<String>,
    pub production_year: Option<i32>,
    pub official_rating: Option<String>,
    pub run_time_ticks: Option<i64>,
    #[serde(deserialize_with = "null_default")]
    pub genres: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub image_tags: std::collections::HashMap<String, String>,
    #[serde(deserialize_with = "null_default")]
    pub backdrop_image_tags: Vec<String>,
    pub parent_backdrop_item_id: Option<String>,
    #[serde(deserialize_with = "null_default")]
    pub parent_backdrop_image_tags: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub user_data: UserData,
    pub index_number: Option<i32>,
    pub parent_index_number: Option<i32>,
    pub series_name: Option<String>,
    pub series_id: Option<String>,
    pub collection_type: Option<String>,
}

impl Item {
    /// Whether Jellyfin supplied a primary artwork image for this item.
    pub fn has_primary(&self) -> bool {
        self.image_tags.contains_key("Primary")
    }
    /// Whether this item can contain browsable child items.
    pub fn container(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "Series"
                | "Season"
                | "MusicAlbum"
                | "MusicArtist"
                | "Playlist"
                | "CollectionFolder"
                | "BoxSet"
        )
    }
    /// Build the compact year, rating, and runtime string shown in the UI.
    pub fn metadata(&self) -> String {
        [
            self.production_year.map(|x| x.to_string()),
            self.official_rating.clone(),
            self.run_time_ticks
                .map(|t| format!("{}h {}m", t / 36_000_000_000, t / 600_000_000 % 60)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("  ·  ")
    }
}
/// A language and its ISO aliases from the Jellyfin catalog.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Language {
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub display_name: String,
    #[serde(rename = "TwoLetterISOLanguageName", deserialize_with = "null_default")]
    pub two_letter_iso_language_name: String,
    #[serde(
        rename = "ThreeLetterISOLanguageName",
        deserialize_with = "null_default"
    )]
    pub three_letter_iso_language_name: String,
    #[serde(
        rename = "ThreeLetterISOLanguageNames",
        deserialize_with = "null_default"
    )]
    pub three_letter_iso_language_names: Vec<String>,
}
impl Language {
    pub fn matches(&self, code: &str) -> bool {
        self.three_letter_iso_language_name
            .eq_ignore_ascii_case(code)
            || (!self.two_letter_iso_language_name.is_empty()
                && self.two_letter_iso_language_name.eq_ignore_ascii_case(code))
            || self
                .three_letter_iso_language_names
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(code))
    }
}

/// Authenticated Jellyfin client configured for a server and user.
#[derive(Clone)]
pub struct Jellyfin {
    base: Url,
    http: Client,
    pub user: String,
    pub user_name: String,
    token: String,
    device: String,
}
/// Persisted account credentials and server information.
#[derive(Serialize, Deserialize)]
pub struct SavedSession {
    pub server: String,
    pub username: String,
    user: String,
    token: String,
    device: String,
}
#[cfg(not(target_arch = "wasm32"))]
impl SavedSession {
    pub(crate) fn path() -> Result<std::path::PathBuf> {
        let root = if cfg!(target_os = "windows") {
            std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
        } else if cfg!(target_os = "macos") {
            std::env::var_os("HOME")
                .map(|p| std::path::PathBuf::from(p).join("Library/Application Support"))
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join(".config"))
                })
        }
        .ok_or("No user configuration directory")?;
        Ok(root.join("aster-jellyfin").join("session.json"))
    }
    pub fn load() -> Option<Self> {
        serde_json::from_slice(&std::fs::read(Self::path().ok()?).ok()?).ok()
    }
    pub fn save(&self) -> Result<()> {
        use std::io::Write;
        let path = Self::path()?;
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // Keep the access token readable only by the current user.
            options.mode(0o600);
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = options.open(&temp).map_err(|e| e.to_string())?;
        let result = (|| -> Result<()> {
            serde_json::to_writer(&mut file, self).map_err(|e| e.to_string())?;
            file.flush().map_err(|e| e.to_string())?;
            drop(file);
            std::fs::rename(&temp, &path).map_err(|e| e.to_string())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }
    pub fn forget() -> Result<()> {
        match std::fs::remove_file(Self::path()?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}
#[cfg(target_arch = "wasm32")]
impl SavedSession {
    pub fn load() -> Option<Self> {
        crate::platform::load("session.json")
    }

    pub fn save(&self) -> Result<()> {
        crate::platform::save("session.json", self)
    }

    pub fn forget() -> Result<()> {
        crate::platform::storage()?
            .remove_item("aster:session.json")
            .map_err(|_| "Could not remove browser session".into())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Auth {
    access_token: String,
    user: AuthUser,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthUser {
    id: String,
    name: Option<String>,
}
/// A pending quick connect login request from the server.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct QuickConnect {
    pub secret: String,
    pub code: String,
    #[serde(default)]
    pub authenticated: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Items {
    items: Vec<Item>,
    #[serde(default)]
    total_record_count: usize,
}

fn null_default<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    // Jellyfin sometimes sends null for collections; normalize those to empty defaults.
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

const FIELDS: &str = "Overview,Genres";
impl Jellyfin {
    /// Create an unauthenticated client for a server, used for quick connect login.
    pub fn client(server: &str) -> Result<Self> {
        let mut base = Url::parse(server.trim()).map_err(|e| e.to_string())?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
        {
            return Err(
                "Use an http:// or https:// Jellyfin server address without credentials.".into(),
            );
        }
        base.set_query(None);
        base.set_fragment(None);
        if !base.path().ends_with('/') {
            let p = format!("{}/", base.path());
            base.set_path(&p);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let http = Client::builder()
            .user_agent(concat!("aster/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(22))
            .connect_timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        #[cfg(target_arch = "wasm32")]
        let http = Client::new();
        #[cfg(target_arch = "wasm32")]
        let device = format!(
            "aster-web-{}-{}",
            js_sys::Date::now(),
            js_sys::Math::random()
        );
        #[cfg(not(target_arch = "wasm32"))]
        let device = format!(
            "aster-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        Ok(Self {
            base,
            http,
            user: String::new(),
            user_name: String::new(),
            token: String::new(),
            device,
        })
    }

    /// Rebuild a client from a previously saved session.
    pub fn restore(saved: SavedSession) -> Result<Self> {
        let mut s = Self::client(&saved.server)?;
        s.user = saved.user;
        s.user_name = saved.username;
        s.token = saved.token;
        s.device = saved.device;
        Ok(s)
    }
    /// Return the current server and credentials in persistable form.
    pub fn saved(&self, username: &str) -> SavedSession {
        SavedSession {
            server: self.base.to_string(),
            username: username.into(),
            user: self.user.clone(),
            token: self.token.clone(),
            device: self.device.clone(),
        }
    }
    /// Authenticate with a server and create a client for the returned user.
    pub async fn connect(server: &str, username: &str, password: &str) -> Result<Self> {
        let mut s = Self::client(server)?;
        let response = io!(s
            .http
            .post(s.url("Users/AuthenticateByName")?)
            .header(AUTHORIZATION, s.authorization())
            .json(&json!({"Username":username,"Pw":password}))
            .send())
        .map_err(|e| format!("Connection failed: {}", e.without_url()))?;
        let status = response.status();
        if !status.is_success() {
            let hint = match status.as_u16() {
                400 => " Check the Jellyfin base URL and reverse proxy authentication headers.",
                401 | 403 => " Check credentials and server access policy.",
                301 | 302 | 303 | 307 | 308 => {
                    " Use the final Jellyfin server URL (login redirects are disabled)."
                }
                _ => "",
            };
            return Err(format!("Login refused: {status}.{hint}"));
        }
        let auth: Auth = io!(response.json())
            .map_err(|e| format!("Invalid Jellyfin login response: {}", e.without_url()))?;
        s.user = auth.user.id;
        s.user_name = auth.user.name.unwrap_or_default();
        s.token = auth.access_token;
        Ok(s)
    }
    /// Start a quick connect login; returns the secret and user-facing code.
    pub async fn quick_connect_initiate(&self) -> Result<QuickConnect> {
        let response = io!(self
            .http
            .post(self.url("QuickConnect/Initiate")?)
            .header(AUTHORIZATION, self.authorization())
            .send())
        .map_err(|e| format!("Connection failed: {}", e.without_url()))?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err("Quick connect is disabled on this server".into());
        }
        let response = response
            .error_for_status()
            .map_err(|e| e.without_url().to_string())?;
        io!(response.json())
            .map_err(|e| format!("Invalid quick connect response: {}", e.without_url()))
    }
    /// Poll a quick connect request until the user authorizes its code.
    pub async fn quick_connect_state(&self, secret: &str) -> Result<QuickConnect> {
        self.get("QuickConnect/Connect", &[("secret", secret)]).await
    }
    /// Finish a quick connect login and create a client for the authorized user.
    pub async fn quick_connect_authenticate(&self, secret: &str) -> Result<Self> {
        let mut s = Self::client(self.base.as_str())?;
        let response = io!(s
            .http
            .post(s.url("Users/AuthenticateWithQuickConnect")?)
            .header(AUTHORIZATION, s.authorization())
            .json(&json!({ "Secret": secret }))
            .send())
        .map_err(|e| format!("Connection failed: {}", e.without_url()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!(
                "Login refused: {status}. The quick connect request may have expired."
            ));
        }
        let auth: Auth = io!(response.json())
            .map_err(|e| format!("Invalid Jellyfin login response: {}", e.without_url()))?;
        s.user = auth.user.id;
        s.user_name = auth.user.name.unwrap_or_default();
        s.token = auth.access_token;
        Ok(s)
    }
    fn authorization(&self) -> String {
        #[cfg(not(target_arch = "wasm32"))]
        let device_name = gethostname::gethostname().to_string_lossy().into_owned();
        #[cfg(target_arch = "wasm32")]
        let device_name = String::from("Desktop");
        let device_name: String = device_name
            .chars()
            .filter(|c| c.is_ascii_graphic() && *c != '"' && *c != '\\')
            .collect();
        let device_name = if device_name.is_empty() {
            "Desktop"
        } else {
            &device_name
        };
        let base = format!(
            "MediaBrowser Client=\"aster\", Device=\"{}\", DeviceId=\"{}\", Version=\"0.1.0\"",
            device_name, self.device
        );
        if self.token.is_empty() {
            base
        } else {
            format!("{base}, Token=\"{}\"", self.token)
        }
    }
    fn url(&self, path: &str) -> Result<Url> {
        self.base.join(path).map_err(|e| e.to_string())
    }
    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
    ) -> Result<T> {
        let response = io!(self
            .http
            .get(self.url(path)?)
            .header(AUTHORIZATION, self.authorization())
            .query(params)
            .send())
        .map_err(|e| e.without_url().to_string())?
        .error_for_status()
        .map_err(|e| e.without_url().to_string())?;
        io!(response.json()).map_err(|e| e.to_string())
    }
    async fn post(&self, path: &str, body: serde_json::Value) -> Result<()> {
        io!(self
            .http
            .post(self.url(path)?)
            .header(AUTHORIZATION, self.authorization())
            .json(&body)
            .send())
        .map_err(|e| e.without_url().to_string())?
        .error_for_status()
        .map_err(|e| e.without_url().to_string())?;
        Ok(())
    }
    /// Invalidate this client's server session.
    pub async fn logout(&self) -> Result<()> {
        self.post("Sessions/Logout", json!({})).await
    }
    /// Fetch the server's language catalog.
    pub async fn languages(&self) -> Result<Vec<Language>> {
        self.get("Localization/Cultures", &[]).await
    }
    /// Fetch the libraries visible to the authenticated user.
    pub async fn libraries(&self) -> Result<Vec<Item>> {
        Ok(self
            .get::<Items>(&format!("Users/{}/Views", self.user), &[])
            .await?
            .items)
    }
    /// Fetch all video items in the user's continue-watching list.
    pub async fn resume_items(&self) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        loop {
            let start = items.len().to_string();
            let page: Items = self
                .get(
                    &format!("Users/{}/Items/Resume", self.user),
                    &[
                        ("MediaTypes", "Video"),
                        ("Fields", FIELDS),
                        ("EnableUserData", "true"),
                        ("StartIndex", &start),
                        ("Limit", "200"),
                    ],
                )
                .await?;
            let count = page.items.len();
            items.extend(page.items);
            // Stop on either the reported total or a short page when no total is provided.
            if count == 0
                || (page.total_record_count > 0 && items.len() >= page.total_record_count)
                || (page.total_record_count == 0 && count < 200)
            {
                return Ok(items);
            }
        }
    }
    /// Fetch a paginated collection, optionally scoped to a parent and item types.
    pub async fn collection(&self, parent: Option<&str>, types: &str) -> Result<Vec<Item>> {
        let mut result = Vec::new();
        let mut offset = 0;
        loop {
            let start = offset.to_string();
            let mut query = vec![
                ("UserId", self.user.as_str()),
                (
                    "Recursive",
                    if parent.is_some() && types.is_empty() {
                        "false"
                    } else {
                        "true"
                    },
                ),
                ("Fields", FIELDS),
                ("EnableUserData", "true"),
                ("SortBy", "SortName"),
                ("StartIndex", start.as_str()),
                ("Limit", "200"),
            ];
            if let Some(p) = parent {
                query.push(("ParentId", p));
            }
            if !types.is_empty() {
                query.push(("IncludeItemTypes", types));
            }
            let page: Items = self.get("Items", &query).await?;
            let len = page.items.len();
            result.extend(page.items);
            offset += len;
            if len < 200 || (page.total_record_count > 0 && offset >= page.total_record_count) {
                break;
            }
        }
        Ok(result)
    }
    /// Fetch the seasons belonging to a series.
    pub async fn seasons(&self, series: &str) -> Result<Vec<Item>> {
        self.show_items(&format!("Shows/{series}/Seasons")).await
    }
    /// Fetch the episodes belonging to a series.
    pub async fn episodes(&self, series: &str) -> Result<Vec<Item>> {
        self.show_items(&format!("Shows/{series}/Episodes")).await
    }
    async fn show_items(&self, path: &str) -> Result<Vec<Item>> {
        let mut result = Vec::new();
        loop {
            let start = result.len().to_string();
            let page = self
                .get::<Items>(
                    path,
                    &[
                        ("UserId", &self.user),
                        ("Fields", FIELDS),
                        ("EnableUserData", "true"),
                        ("StartIndex", &start),
                        ("Limit", "200"),
                    ],
                )
                .await?;
            let len = page.items.len();
            result.extend(page.items);
            if len < 200 || (page.total_record_count > 0 && result.len() >= page.total_record_count)
            {
                break;
            }
        }
        Ok(result)
    }
    /// Fetch trailers associated with an item.
    pub async fn trailers(&self, id: &str) -> Result<Vec<Item>> {
        self.get(
            &format!("Items/{id}/LocalTrailers"),
            &[("UserId", &self.user)],
        )
        .await
    }
    /// Fetch and decode the trickplay preview frame nearest a playback time.
    pub async fn trickplay_preview(&self, id: &str, second: i64) -> Result<image::RgbaImage> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Tile {
            width: u32,
            height: u32,
            tile_width: u32,
            tile_height: u32,
            interval: u64,
            thumbnail_count: u64,
        }
        let metadata: serde_json::Value = self
            .get(
                &format!("Items/{id}"),
                &[("userId", &self.user), ("fields", "Trickplay")],
            )
            .await?;
        let sources = metadata
            .get("Trickplay")
            .and_then(|v| v.as_object())
            .ok_or("No trickplay")?;
        let widths = sources
            .get(id)
            .or_else(|| sources.values().next())
            .and_then(|v| v.as_object())
            .ok_or("No trickplay source")?;
        let (width, tile) = widths
            .iter()
            .filter_map(|(w, v)| {
                Some((
                    w.parse::<u32>().ok()?,
                    serde_json::from_value::<Tile>(v.clone()).ok()?,
                ))
            })
            .min_by_key(|(w, _)| w.abs_diff(320))
            .ok_or("No trickplay tiles")?;
        if tile.interval == 0
            || tile.thumbnail_count == 0
            || tile.tile_width == 0
            || tile.tile_height == 0
            || tile.width == 0
            || tile.height == 0
        {
            return Err("Invalid trickplay metadata".into());
        }
        let frame = ((second.max(0) as u64).saturating_mul(1000) / tile.interval)
            .min(tile.thumbnail_count - 1);
        let per_sheet = u64::from(tile.tile_width) * u64::from(tile.tile_height);
        let sheet = frame / per_sheet;
        let offset = frame % per_sheet;
        let response = io!(self
            .http
            .get(self.url(&format!("Videos/{id}/Trickplay/{width}/{sheet}.jpg"))?)
            .header(AUTHORIZATION, self.authorization())
            .send())
        .map_err(|e| e.without_url().to_string())?
        .error_for_status()
        .map_err(|e| e.without_url().to_string())?;
        let bytes = io!(response.bytes()).map_err(|e| e.to_string())?;
        let image = image::load_from_memory(&bytes)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        let x = (offset % u64::from(tile.tile_width)) * u64::from(tile.width);
        let y = (offset / u64::from(tile.tile_width)) * u64::from(tile.height);
        if x + u64::from(tile.width) > u64::from(image.width())
            || y + u64::from(tile.height) > u64::from(image.height())
        {
            return Err("Invalid trickplay sheet".into());
        }
        Ok(
            image::imageops::crop_imm(&image, x as u32, y as u32, tile.width, tile.height)
                .to_image(),
        )
    }
    /// Fetch an item's artwork, optionally selecting a backdrop or parent image.
    pub async fn image(
        &self,
        id: &str,
        kind: &str,
        width: u32,
        tag: &str,
    ) -> Result<image::RgbaImage> {
        #[cfg(not(target_arch = "wasm32"))]
        let path = {
            use std::hash::{Hash, Hasher};
            let root = if cfg!(target_os = "macos") {
                std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join("Library/Caches"))
            } else if cfg!(target_os = "windows") {
                std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
            } else {
                std::env::var_os("XDG_CACHE_HOME")
                    .map(std::path::PathBuf::from)
                    .or_else(|| {
                        std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join(".cache"))
                    })
            };
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            (self.base.as_str(), &self.user, id, kind, width, tag).hash(&mut hash);
            let path = root.map(|root| {
                root.join("aster-jellyfin")
                    .join("artwork")
                    .join(format!("{:016x}.img", hash.finish()))
            });
            if let Some(path) = &path {
                let fresh = !tag.is_empty()
                    || std::fs::metadata(path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|time| time.elapsed().ok())
                        .is_some_and(|age| age < Duration::from_secs(86400));
                // Tagged artwork is immutable by tag; untagged URLs expire daily.
                if fresh {
                    if let Ok(bytes) = std::fs::read(path) {
                        if let Ok(img) = image::load_from_memory(&bytes) {
                            return Ok(img.to_rgba8());
                        }
                    }
                }
            }
            path
        };
        #[cfg(target_arch = "wasm32")]
        let _ = tag;
        let url = self.url(&format!("Items/{id}/Images/{kind}"))?;
        let response = io!(self
            .http
            .get(url)
            .header(AUTHORIZATION, self.authorization())
            .query(&[("maxWidth", width.to_string()), ("quality", "90".into())])
            .send())
        .map_err(|e| e.without_url().to_string())?
        .error_for_status()
        .map_err(|e| e.without_url().to_string())?;
        let bytes = io!(response.bytes()).map_err(|e| e.to_string())?;
        let decoded = image::load_from_memory(&bytes)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = path {
            if let Some(parent) = path.parent() {
                if std::fs::create_dir_all(parent).is_ok() {
                    // Cache compressed original bytes, not large RGBA buffers.
                    let _ = std::fs::write(path, &bytes);
                }
            }
        }
        Ok(decoded)
    }
    /// Build a direct-play URL for an item using this client's access token.
    pub fn stream(&self, item: &Item) -> Result<String> {
        let media = if item.kind == "Audio" {
            "Audio"
        } else {
            "Videos"
        };
        let mut url = self.url(&format!("{media}/{}/stream", item.id))?;
        url.query_pairs_mut()
            .append_pair("static", "true")
            .append_pair("api_key", &self.token);
        Ok(url.to_string())
    }
    /// Report playback position and state to Jellyfin.
    pub async fn report(&self, event: &str, item: &Item, seconds: f64, paused: bool) -> Result<()> {
        let path = match event {
            "start" => "Sessions/Playing",
            "stop" => "Sessions/Playing/Stopped",
            _ => "Sessions/Playing/Progress",
        };
        self.post(
            path,
            json!({
                "ItemId": item.id,
                "PositionTicks": (seconds.max(0.) * 10_000_000.) as i64,
                "IsPaused": paused,
                "CanSeek": true,
                "PlayMethod": "DirectPlay",
            }),
        )
        .await
    }
    /// Toggle an item's favorite state on the server.
    pub async fn favorite(&self, item: &Item) -> Result<()> {
        self.toggle_item_flag(item, "FavoriteItems", item.user_data.is_favorite)
            .await
    }

    /// Toggle an item's played state on the server.
    pub async fn watched(&self, item: &Item) -> Result<()> {
        self.toggle_item_flag(item, "PlayedItems", item.user_data.played)
            .await
    }

    async fn toggle_item_flag(&self, item: &Item, collection: &str, enabled: bool) -> Result<()> {
        let url = self.url(&format!("Users/{}/{collection}/{}", self.user, item.id))?;
        let req = if enabled {
            self.http.delete(url)
        } else {
            self.http.post(url)
        };
        io!(req.header(AUTHORIZATION, self.authorization()).send())
            .map_err(|e| e.without_url().to_string())?
            .error_for_status()
            .map_err(|e| e.without_url().to_string())?;
        Ok(())
    }
}
