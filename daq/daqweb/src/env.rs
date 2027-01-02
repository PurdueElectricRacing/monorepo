#[cfg(target_arch = "wasm32")]
pub fn origin_url() -> String {
    web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn origin_url() -> String {
    String::new()
}

#[cfg(target_arch = "wasm32")]
pub fn pathname() -> String {
    web_sys::window()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_else(|| "/".to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn pathname() -> String {
    "/".to_owned()
}

#[cfg(target_arch = "wasm32")]
pub fn search() -> String {
    web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn search() -> String {
    String::new()
}

#[cfg(target_arch = "wasm32")]
pub fn replace_url(new_url: &str) {
    if let Some(window) = web_sys::window()
        && let Ok(history) = window.history()
    {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(new_url));
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn replace_url(_new_url: &str) {}

#[cfg(target_arch = "wasm32")]
pub fn load_storage(key: &str) -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(key)
        .ok()?
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_storage(_key: &str) -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
pub fn save_storage(key: &str, value: &str) {
    if let Some(window) = web_sys::window()
        && let Ok(Some(storage)) = window.local_storage()
    {
        let _ = storage.set_item(key, value);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_storage(_key: &str, _value: &str) {}

#[cfg(target_arch = "wasm32")]
pub fn is_secure_context() -> bool {
    web_sys::window().is_some_and(|window| window.is_secure_context())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn is_secure_context() -> bool {
    false
}
