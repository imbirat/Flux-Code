use std::path::PathBuf;
use std::process::Command;

/// The repository that this checkout actually came from. Used only when neither
/// FLUX_SOURCE_URL nor a git remote is available (for example an exported source
/// archive). It is not a placeholder - never ship OWNER/REPO style links.
const FALLBACK_SOURCE: &str = "https://github.com/imbirat/Flux-Code";

fn normalize_remote(raw: &str) -> Option<String> {
    let mut value = raw.trim().trim_end_matches('/').to_string();
    if value.is_empty() {
        return None;
    }
    if let Some(rest) = value.strip_suffix(".git") {
        value = rest.to_string();
    }
    if let Some(rest) = value.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        return Some(format!("https://{host}/{}", path.trim_start_matches('/')));
    }
    if let Some(rest) = value.strip_prefix("ssh://git@") {
        return Some(format!("https://{rest}"));
    }
    if value.starts_with("https://") || value.starts_with("http://") {
        return Some(value);
    }
    None
}

fn git_origin(manifest_dir: &PathBuf) -> Option<String> {
    let repo_root = manifest_dir.parent()?;
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8(output.stdout).ok()?;
    normalize_remote(&raw)
}

fn main() {
    println!("cargo:rerun-if-env-changed=FLUX_SOURCE_URL");
    println!("cargo:rerun-if-env-changed=FLUX_COMMIT");
    println!("cargo:rerun-if-env-changed=FLUX_BUILD_DATE");

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let source = std::env::var("FLUX_SOURCE_URL")
        .ok()
        .and_then(|value| normalize_remote(&value))
        .or_else(|| git_origin(&manifest_dir))
        .unwrap_or_else(|| FALLBACK_SOURCE.to_string());
    println!("cargo:rustc-env=FLUX_SOURCE_URL_RESOLVED={source}");

    tauri_build::build()
}
