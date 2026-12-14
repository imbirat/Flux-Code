use crate::error::{AppError, AppResult};
use crate::state::AppState;
use serde::Deserialize;
use serde_json::json;
use tauri::webview::{Color, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl};

pub const BROWSER_LABEL: &str = "flux-browser";

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl BrowserBounds {
    fn sanitized(self) -> Self {
        Self {
            x: self.x.max(0.0),
            y: self.y.max(0.0),
            width: self.width.max(0.0),
            height: self.height.max(0.0),
        }
    }

    fn visible(self) -> bool {
        self.width >= 24.0 && self.height >= 24.0
    }
}

const NEW_WINDOW_SCRIPT: &str = r#"
(function () {
  if (window.__fluxBrowserScript) return;
  window.__fluxBrowserScript = true;
  try {
    window.open = function (url) {
      if (url) { window.location.href = url; }
      return null;
    };
  } catch (error) {}
  document.addEventListener('click', function (event) {
    var anchor = event.target && event.target.closest ? event.target.closest('a[target="_blank"]') : null;
    if (anchor && anchor.href) {
      event.preventDefault();
      window.location.href = anchor.href;
    }
  }, true);
})();
"#;

pub fn normalize_url(input: &str) -> AppResult<String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err(AppError::new("invalid-url", "Enter a web address."));
    }
    if raw.starts_with("localhost:") || raw.starts_with("127.0.0.1:") {
        return Ok(format!("http://{raw}"));
    }
    if raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with("file://") {
        let parsed =
            url::Url::parse(raw).map_err(|_| AppError::new("invalid-url", "That address is not valid."))?;
        if !matches!(parsed.scheme(), "http" | "https" | "file") {
            return Err(AppError::new(
                "invalid-url",
                "Flux can open web pages and local files only.",
            ));
        }
        return Ok(parsed.to_string());
    }
    if raw.contains(' ') {
        return Err(AppError::new("invalid-url", "That address is not valid."));
    }
    let local = std::path::Path::new(raw);
    if local.is_absolute() && local.is_file() {
        return url::Url::from_file_path(local)
            .map(|url| url.to_string())
            .map_err(|_| AppError::new("invalid-url", "That file could not be opened."));
    }
    let candidate = format!("https://{raw}");
    url::Url::parse(&candidate)
        .map_err(|_| AppError::new("invalid-url", "That address is not valid."))?;
    Ok(candidate)
}

pub async fn show(
    app: &AppHandle,
    state: &AppState,
    url: Option<String>,
    bounds: BrowserBounds,
) -> AppResult<()> {
    let bounds = bounds.sanitized();
    let target = match url {
        Some(value) if !value.trim().is_empty() => Some(normalize_url(&value)?),
        _ => None,
    };
    if let Some(webview) = app.get_webview(BROWSER_LABEL) {
        apply_bounds(&webview, bounds)?;
        if let Some(target) = target {
            webview
                .navigate(parse(&target)?)
                .map_err(|err| AppError::new("browser", "Flux could not open that page.").with_detail(err.to_string()))?;
            persist_url(state, Some(target));
        }
        if bounds.visible() {
            webview
                .show()
                .map_err(|err| AppError::new("browser", "Flux could not show the browser.").with_detail(err.to_string()))?;
        } else {
            let _ = webview.hide();
        }
        return Ok(());
    }

    let remembered = {
        let db = state.lock_db();
        crate::db::load_settings(&db).last_browser_url
    };
    let (webview_url, initial_url) = match target {
        Some(value) => (WebviewUrl::External(parse(&value)?), Some(value)),
        None => match remembered {
            Some(value) if !value.trim().is_empty() => {
                (WebviewUrl::External(parse(&value)?), Some(value))
            }
            _ => (
                WebviewUrl::App("browser-empty.html".into()),
                None,
            ),
        },
    };
    if let Some(initial) = initial_url {
        persist_url(state, Some(initial));
    }

    let window = app
        .get_window("main")
        .ok_or_else(|| AppError::new("browser", "The main window is not available."))?;
    let builder = WebviewBuilder::new(BROWSER_LABEL, webview_url)
        .background_color(Color(5, 5, 5, 255))
        .initialization_script(NEW_WINDOW_SCRIPT)
        .on_navigation(|url| matches!(url.scheme(), "http" | "https" | "file" | "about"))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_page_load(|webview, payload| {
            let event = match payload.event() {
                PageLoadEvent::Started => "started",
                PageLoadEvent::Finished => "finished",
            };
            let _ = webview.app_handle().emit(
                "browser-page-load",
                json!({
                    "url": payload.url().to_string(),
                    "event": event,
                }),
            );
        });
    let webview = window
        .add_child(
            builder,
            LogicalPosition::new(bounds.x, bounds.y),
            LogicalSize::new(bounds.width.max(24.0), bounds.height.max(24.0)),
        )
        .map_err(|err| {
            AppError::new("browser", "Flux could not create its browser view.")
                .with_detail(err.to_string())
        })?;
    if !bounds.visible() {
        let _ = webview.hide();
    }
    Ok(())
}

fn parse(url: &str) -> AppResult<url::Url> {
    url::Url::parse(url)
        .map_err(|_| AppError::new("invalid-url", "That address is not valid."))
}

fn apply_bounds(webview: &tauri::Webview, bounds: BrowserBounds) -> AppResult<()> {
    webview
        .set_position(LogicalPosition::new(bounds.x, bounds.y))
        .and_then(|_| {
            webview.set_size(LogicalSize::new(
                bounds.width.max(24.0),
                bounds.height.max(24.0),
            ))
        })
        .map_err(|err| {
            AppError::new("browser", "Flux could not resize the browser view.")
                .with_detail(err.to_string())
        })?;
    Ok(())
}

pub fn set_bounds(app: &AppHandle, bounds: BrowserBounds) -> AppResult<()> {
    let Some(webview) = app.get_webview(BROWSER_LABEL) else {
        return Ok(());
    };
    let bounds = bounds.sanitized();
    apply_bounds(&webview, bounds)?;
    if bounds.visible() {
        let _ = webview.show();
    } else {
        let _ = webview.hide();
    }
    Ok(())
}

pub fn hide(app: &AppHandle) -> AppResult<()> {
    if let Some(webview) = app.get_webview(BROWSER_LABEL) {
        let _ = webview.hide();
    }
    Ok(())
}

pub fn navigate(app: &AppHandle, state: &AppState, url: &str) -> AppResult<String> {
    let normalized = normalize_url(url)?;
    let webview = app
        .get_webview(BROWSER_LABEL)
        .ok_or_else(|| AppError::new("browser", "Open the Browser tab first."))?;
    webview
        .navigate(parse(&normalized)?)
        .map_err(|err| AppError::new("browser", "Flux could not open that page.").with_detail(err.to_string()))?;
    persist_url(state, Some(normalized.clone()));
    Ok(normalized)
}

pub fn reload(app: &AppHandle) -> AppResult<()> {
    let webview = app
        .get_webview(BROWSER_LABEL)
        .ok_or_else(|| AppError::new("browser", "Open the Browser tab first."))?;
    webview
        .reload()
        .map_err(|err| AppError::new("browser", "Flux could not reload the page.").with_detail(err.to_string()))
}

pub fn history(app: &AppHandle, direction: &str) -> AppResult<()> {
    let webview = app
        .get_webview(BROWSER_LABEL)
        .ok_or_else(|| AppError::new("browser", "Open the Browser tab first."))?;
    let script = if direction == "back" {
        "history.back()"
    } else {
        "history.forward()"
    };
    webview
        .eval(script)
        .map_err(|err| AppError::new("browser", "The page does not allow that.").with_detail(err.to_string()))
}

pub fn current_url(app: &AppHandle) -> Option<String> {
    app.get_webview(BROWSER_LABEL)
        .and_then(|webview| webview.url().ok())
        .map(|url| url.to_string())
}

pub fn persist_url(state: &AppState, url: Option<String>) {
    if let Ok(db) = state.db.lock() {
        let mut settings = crate::db::load_settings(&db);
        settings.last_browser_url = url.filter(|value| value != "about:blank");
        let _ = crate::db::save_settings(&db, &settings);
    }
}
