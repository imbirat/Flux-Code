use crate::types::AppInfo;
use std::path::Path;

/// Resolved at build time from FLUX_SOURCE_URL or the checkout's actual git
/// remote (see build.rs). This is the configured repository, never a guessed
/// or placeholder URL.
pub fn source_url() -> String {
    option_env!("FLUX_SOURCE_URL_RESOLVED")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("https://github.com/imbirat/Flux-Code")
        .trim_end_matches('/')
        .to_string()
}

pub fn updates_url() -> Option<String> {
    let source = source_url();
    if source.is_empty() || source.contains("OWNER") || source.contains("REPO") {
        return None;
    }
    Some(format!(
        "{}/releases/latest/download/latest.json",
        source.trim_end_matches('/')
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_and_updater_point_at_configured_repository() {
        let source = source_url();
        assert!(source.starts_with("https://"), "{source}");
        assert!(!source.contains("OWNER") && !source.contains("REPO"));
        assert_eq!(
            updates_url().as_deref(),
            Some(format!("{source}/releases/latest/download/latest.json").as_str())
        );
    }
}
