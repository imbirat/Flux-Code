use crate::error::{AppError, AppResult};
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub checkpoints_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub prompt_path: PathBuf,
    pub default_folder: PathBuf,
    pub documents_project: PathBuf,
}

impl AppPaths {
    pub fn init(app: &AppHandle) -> AppResult<Self> {
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| AppError::new("paths", format!("Could not resolve the app data folder: {e}")))?;
        std::fs::create_dir_all(&data_dir)?;
        let checkpoints_dir = data_dir.join("checkpoints");
        std::fs::create_dir_all(&checkpoints_dir)?;
        let logs_dir = data_dir.join("logs");
        std::fs::create_dir_all(&logs_dir)?;

        let documents_project = documents_project_path();
        std::fs::create_dir_all(&documents_project)?;

        let prompt_path = data_dir.join("system-prompt.md");
        install_default_prompt(app, &prompt_path)?;

        Ok(Self {
            db_path: data_dir.join("flux.db"),
            data_dir,
            checkpoints_dir,
            logs_dir,
            prompt_path,
            default_folder: documents_project.clone(),
            documents_project,
        })
    }
}

pub fn documents_dir() -> PathBuf {
    dirs::document_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Documents")))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn documents_project_path() -> PathBuf {
    documents_dir().join("Project")
}

fn install_default_prompt(app: &AppHandle, prompt_path: &Path) -> AppResult<()> {
    if prompt_path.exists() {
        return Ok(());
    }
    let candidates = [
        app.path()
            .resource_dir()
            .ok()
            .map(|p| p.join("resources").join("system-prompt.md")),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join("system-prompt.md")),
        Some(PathBuf::from("src-tauri").join("resources").join("system-prompt.md")),
    ];
    for candidate in candidates.into_iter().flatten() {
        if candidate.exists() {
            if let Err(err) = std::fs::copy(&candidate, prompt_path) {
                tracing::warn!("could not install system prompt: {err}");
            } else {
                return Ok(());
            }
        }
    }
    let fallback = "# Flux Code agent\n\nYou are a careful coding agent. Read before you write. Keep diffs small.\n";
    std::fs::write(prompt_path, fallback)?;
    Ok(())
}

/// Lexically normalizes an absolute path, then canonicalizes the longest prefix that exists.
/// This resolves `..` and symlinks without requiring the final path to exist.
pub fn resolve_path(root: &Path, raw: &str) -> AppResult<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(AppError::new("invalid-path", "The path is empty."));
    }
    if raw.contains('\0') {
        return Err(AppError::new("invalid-path", "The path is invalid."));
    }
    let candidate = Path::new(raw);
    let absolute = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    };

    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::Normal(part) => normalized.push(part),
        }
    }

    let mut existing = normalized.as_path();
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        suffix.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }

    let mut resolved = if existing.exists() {
        dunce::canonicalize(existing).unwrap_or_else(|_| existing.to_path_buf())
    } else {
        normalized.clone()
    };
    for part in suffix.iter().rev() {
        if part == ".." {
            return Err(AppError::new("invalid-path", "The path leaves the working folder."));
        }
        resolved.push(part);
    }
    Ok(resolved)
}

pub fn canonical_root(root: &Path) -> AppResult<PathBuf> {
    if !root.exists() {
        std::fs::create_dir_all(root)?;
    }
    Ok(dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()))
}

pub fn is_inside(root: &Path, path: &Path) -> bool {
    let root = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    path.starts_with(&root)
}

pub fn relative_display(root: &Path, path: &Path) -> String {
    let root = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let relative = path.strip_prefix(&root).unwrap_or(path);
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn is_text_file(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let sample = &bytes[..bytes.len().min(8_000)];
    !sample.contains(&0)
}

pub fn file_snapshot_name(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    hex::encode(&digest[..10])
}

pub fn slugify(input: &str, max: usize) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for ch in input.chars() {
        if out.len() >= max {
            break;
        }
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "new-project".into()
    } else {
        out
    }
}

pub fn looks_like_build_request(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let verbs = [
        "build", "create", "make", "design", "develop", "implement", "scaffold", "code",
        "generate", "clone", "add", "fix",
    ];
    let nouns = [
        "app", "site", "website", "page", "landing", "game", "dashboard", "tool", "clone",
        "component", "project", "api", "script", "portfolio", "blog", "store", "menu", "form",
        "todo", "calculator", "extension", "bot",
    ];
    let first = lower.trim_start();
    verbs.iter().any(|v| first.starts_with(v))
        || verbs.iter().any(|v| lower.contains(&format!("{v} a ")))
        || (verbs.iter().any(|v| lower.contains(v)) && nouns.iter().any(|n| lower.contains(n)))
}

pub fn looks_like_question(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.ends_with('?')
        || ["what", "why", "how", "who", "when", "where", "which", "can you explain", "explain"]
            .iter()
            .any(|w| trimmed.to_ascii_lowercase().starts_with(w))
}

pub fn ensure_folder(path: &Path) -> AppResult<()> {
    if !path.exists() {
        return Err(AppError::new("missing-folder", "That folder does not exist."));
    }
    if !path.is_dir() {
        return Err(AppError::new("not-a-folder", "That path is not a folder."));
    }
    Ok(())
}

pub fn temp_write_atomic(path: &Path, contents: &[u8]) -> AppResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("invalid-path", "The file has no parent folder."))?;
    std::fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".flux-tmp-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    std::fs::write(&tmp, contents)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            Err(AppError::io(err))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_inside, resolve_path};
    use std::path::PathBuf;

    fn test_root() -> PathBuf {
        std::env::temp_dir().join(format!("flux-path-test-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn resolves_dot_segments_inside_the_workspace() {
        let base = test_root();
        let root = base.join("project");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("README.md"), "ok").unwrap();

        let resolved = resolve_path(&root, "src/../README.md").unwrap();
        assert_eq!(resolved, dunce::canonicalize(root.join("README.md")).unwrap());
        assert!(is_inside(&root, &resolved));

        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn parent_traversal_resolves_outside_for_the_permission_guard_to_reject_or_prompt() {
        let base = test_root();
        let root = base.join("project");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(base.join("outside.txt"), "outside").unwrap();

        let resolved = resolve_path(&root, "../outside.txt").unwrap();
        assert_eq!(resolved, dunce::canonicalize(base.join("outside.txt")).unwrap());
        assert!(!is_inside(&root, &resolved));

        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn resolves_symlink_targets_before_the_permission_guard_checks_them() {
        let base = test_root();
        let root = base.join("project");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), "outside").unwrap();

        #[cfg(windows)]
        let link_result = std::os::windows::fs::symlink_dir(&outside, root.join("linked"));
        #[cfg(unix)]
        let link_result = std::os::unix::fs::symlink(&outside, root.join("linked"));

        // Windows can disable symlink creation unless Developer Mode or the
        // required privilege is enabled. Traversal coverage still runs there.
        if link_result.is_ok() {
            let resolved = resolve_path(&root, "linked/secret.txt").unwrap();
            assert_eq!(resolved, dunce::canonicalize(outside.join("secret.txt")).unwrap());
            assert!(!is_inside(&root, &resolved));
        }

        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn rejects_empty_and_nul_paths() {
        let root = test_root();
        std::fs::create_dir_all(&root).unwrap();

        assert!(resolve_path(&root, "").is_err());
        assert!(resolve_path(&root, "bad\0path").is_err());

        let _ = std::fs::remove_dir_all(root);
    }
}
