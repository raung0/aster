//! Small platform-specific services shared by the application targets.

/// Poll a native I/O future once; native requests must complete without yielding.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_io<F: std::future::Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, Waker};
    // Native Jellyfin I/O is blocking and runs on a worker thread.
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("blocking Jellyfin I/O yielded"),
    }
}

/// Schedule work on a background thread or the browser's local task queue.
pub fn background(task: impl FnOnce() + Send + 'static) {
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(task);

    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move { task() });
}

/// Return the browser's local storage handle.
#[cfg(target_arch = "wasm32")]
pub fn storage() -> Result<web_sys::Storage, String> {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .ok_or_else(|| "Browser storage is unavailable".into())
}

/// Load a named JSON value from application storage, returning `None` if absent or invalid.
pub fn load<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Keep native settings beside the persisted session, under a separate name.
        let path = crate::jellyfin::SavedSession::path()
            .ok()?
            .with_file_name(name);
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let value = storage().ok()?.get_item(&format!("aster:{name}")).ok()??;
        serde_json::from_str(&value).ok()
    }
}

/// Serialize and save a value under a name in platform-specific application storage.
pub fn save<T: serde::Serialize>(name: &str, value: &T) -> Result<(), String> {
    let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Create the shared config directory on first write.
        let path = crate::jellyfin::SavedSession::path()?.with_file_name(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, json).map_err(|e| e.to_string())
    }
    #[cfg(target_arch = "wasm32")]
    storage()?
        .set_item(&format!("aster:{name}"), &json)
        .map_err(|_| format!("Could not save {name}"))
}

/// Resolve the configured Jellyfin server from the web app's `url.txt` file.
#[cfg(target_arch = "wasm32")]
pub async fn configured_server() -> Option<String> {
    let location = web_sys::window()?.location().href().ok()?;
    let base = url::Url::parse(&location).ok()?;
    let config = base.join("url.txt").ok()?;
    let text = reqwest::get(config)
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    let value = text.trim();
    // A missing static asset may return the app HTML with a successful status.
    if value.is_empty() || value.starts_with('<') {
        return None;
    }
    let mut url = base.join(value).ok()?;
    // Configuration may be relative, but never accept credentials or non-web schemes.
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }

    // Normalize the server base path so later API paths join beneath it.
    url.set_query(None);
    url.set_fragment(None);
    if !url.path().ends_with('/') {
        url.set_path(&format!("{}/", url.path()));
    }
    Some(url.to_string())
}

/// Toggle fullscreen mode for the app canvas.
#[cfg(target_arch = "wasm32")]
pub fn toggle_fullscreen() -> Result<(), String> {
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or("Browser document is unavailable")?;
    if document.fullscreen_element().is_some() {
        document.exit_fullscreen();
    } else {
        document
            .get_element_by_id("aster")
            .ok_or("Missing app canvas")?
            .request_fullscreen()
            .map_err(|_| "Could not enter fullscreen")?;
    }
    Ok(())
}
