use std::{collections::BTreeMap, sync};

/// Abstraction over browser window, history, storage, and clipboard APIs so `WebApp` can be tested
/// natively without a DOM.
pub trait BrowserEnv {
    fn origin_url(&self) -> String;
    fn pathname(&self) -> String;
    fn search(&self) -> String;
    fn replace_url(&self, new_url: &str);
    fn load_storage(&self, key: &str) -> Option<String>;
    fn save_storage(&self, key: &str, value: &str);
    fn is_secure_context(&self) -> bool;

    /// Best-effort synchronous clipboard copy for plain HTTP origins where `navigator.clipboard`
    /// is unavailable.
    fn copy_text_fallback(&self, text: &str) -> bool;
}

#[derive(Debug)]
struct MemoryBrowserState {
    origin: String,
    pathname: String,
    search: String,
    secure_context: bool,
    copy_fallback_succeeds: bool,
    storage: BTreeMap<String, String>,
    copied_texts: Vec<String>,
}

/// In-memory browser environment for native unit and integration tests.
#[derive(Clone, Debug)]
pub struct MemoryBrowserEnv {
    state: sync::Arc<sync::Mutex<MemoryBrowserState>>,
}

impl Default for MemoryBrowserEnv {
    fn default() -> Self {
        Self::new("http://127.0.0.1:3000", "/", "")
    }
}

impl MemoryBrowserEnv {
    pub fn new(
        origin: impl Into<String>,
        pathname: impl Into<String>,
        search: impl Into<String>,
    ) -> Self {
        let origin = origin.into();
        let secure_context = origin.starts_with("https://")
            || origin.starts_with("http://localhost")
            || origin.starts_with("http://127.0.0.1");
        Self {
            state: sync::Arc::new(sync::Mutex::new(MemoryBrowserState {
                origin,
                pathname: pathname.into(),
                search: search.into(),
                secure_context,
                copy_fallback_succeeds: false,
                storage: BTreeMap::new(),
                copied_texts: Vec::new(),
            })),
        }
    }

    pub fn set_secure_context(&self, secure: bool) {
        if let Ok(mut guard) = self.state.lock() {
            guard.secure_context = secure;
        }
    }

    pub fn set_copy_fallback_succeeds(&self, succeeds: bool) {
        if let Ok(mut guard) = self.state.lock() {
            guard.copy_fallback_succeeds = succeeds;
        }
    }

    pub fn copied_texts(&self) -> Vec<String> {
        self.state
            .lock()
            .map(|guard| guard.copied_texts.clone())
            .unwrap_or_default()
    }
}

impl BrowserEnv for MemoryBrowserEnv {
    fn origin_url(&self) -> String {
        self.state
            .lock()
            .map(|guard| guard.origin.clone())
            .unwrap_or_default()
    }

    fn pathname(&self) -> String {
        self.state
            .lock()
            .map(|guard| guard.pathname.clone())
            .unwrap_or_else(|_| "/".to_owned())
    }

    fn search(&self) -> String {
        self.state
            .lock()
            .map(|guard| guard.search.clone())
            .unwrap_or_default()
    }

    fn replace_url(&self, new_url: &str) {
        if let Ok(mut guard) = self.state.lock() {
            match new_url.split_once('?') {
                Some((path, query)) => {
                    guard.pathname = path.to_owned();
                    guard.search = format!("?{query}");
                }
                None => {
                    guard.pathname = new_url.to_owned();
                    guard.search.clear();
                }
            }
        }
    }

    fn load_storage(&self, key: &str) -> Option<String> {
        self.state
            .lock()
            .ok()
            .and_then(|guard| guard.storage.get(key).cloned())
    }

    fn save_storage(&self, key: &str, value: &str) {
        if let Ok(mut guard) = self.state.lock() {
            guard.storage.insert(key.to_owned(), value.to_owned());
        }
    }

    fn is_secure_context(&self) -> bool {
        self.state
            .lock()
            .map(|guard| guard.secure_context)
            .unwrap_or(false)
    }

    fn copy_text_fallback(&self, text: &str) -> bool {
        if let Ok(mut guard) = self.state.lock() {
            guard.copied_texts.push(text.to_owned());
            return guard.copy_fallback_succeeds;
        }
        false
    }
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy, Debug, Default)]
pub struct WasmBrowserEnv;

#[cfg(target_arch = "wasm32")]
impl BrowserEnv for WasmBrowserEnv {
    fn origin_url(&self) -> String {
        web_sys::window()
            .and_then(|window| window.location().origin().ok())
            .unwrap_or_default()
    }

    fn pathname(&self) -> String {
        web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .unwrap_or_else(|| "/".to_owned())
    }

    fn search(&self) -> String {
        web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default()
    }

    fn replace_url(&self, new_url: &str) {
        if let Some(window) = web_sys::window()
            && let Ok(history) = window.history()
        {
            let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(new_url));
        }
    }

    fn load_storage(&self, key: &str) -> Option<String> {
        web_sys::window()?
            .local_storage()
            .ok()??
            .get_item(key)
            .ok()?
    }

    fn save_storage(&self, key: &str, value: &str) {
        if let Some(window) = web_sys::window()
            && let Ok(Some(storage)) = window.local_storage()
        {
            let _ = storage.set_item(key, value);
        }
    }

    fn is_secure_context(&self) -> bool {
        web_sys::window().is_some_and(|window| window.is_secure_context())
    }

    fn copy_text_fallback(&self, text: &str) -> bool {
        use wasm_bindgen::JsCast as _;

        let Some(window) = web_sys::window() else {
            return false;
        };
        let Some(document) = window.document() else {
            return false;
        };
        let Ok(html_doc) = document.clone().dyn_into::<web_sys::HtmlDocument>() else {
            return false;
        };
        let Some(body) = document.body() else {
            return false;
        };
        let Ok(elem) = document.create_element("textarea") else {
            return false;
        };
        let Ok(textarea) = elem.dyn_into::<web_sys::HtmlTextAreaElement>() else {
            return false;
        };

        textarea.set_value(text);
        textarea.set_read_only(true);
        let style = textarea.style();
        let _ = style.set_property("position", "fixed");
        let _ = style.set_property("top", "-9999px");
        let _ = style.set_property("left", "-9999px");
        let _ = style.set_property("opacity", "0");

        if body.append_child(&textarea).is_err() {
            return false;
        }
        let _ = textarea.focus();
        textarea.select();
        let copied = html_doc.exec_command("copy").unwrap_or(false);
        let _ = body.remove_child(&textarea);
        copied
    }
}
