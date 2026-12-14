use crate::types::AppInfo;
use std::path::Path;

const SOURCE_FALLBACK: &str = "https://github.com/OWNER/REPO";

pub fn source_url() -> String {
    option_env!("FLUX_SOURCE_URL")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(SOURCE_FALLBACK)
        .to_string()
}

pub fn updates_url() -> Option<String> {
    let source = source_url();
    if source.contains("OWNER") || source.contains("REPO") {
        return None;
    }
    Some(format!("{}/releases", source.trim_end_matches('/')))
}

pub fn app_info() -> AppInfo {
    let webview = tauri::webview_version().unwrap_or_else(|_| "Unknown".into());
    let os = format!(
        "{} {}",
        os_name(),
        std::env::consts::ARCH
    );
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        commit: option_env!("FLUX_COMMIT")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("dev")
            .chars()
            .take(12)
            .collect(),
        build_date: option_env!("FLUX_BUILD_DATE")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("Development build")
            .to_string(),
        os,
        webview,
        source_url: source_url(),
        updates_url: updates_url(),
    }
}

fn os_name() -> &'static str {
    #[cfg(windows)]
    {
        "Windows"
    }
    #[cfg(target_os = "macos")]
    {
        "macOS"
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        "Linux"
    }
}

pub fn prompt_path_exists(path: &Path) -> bool {
    path.exists()
}
