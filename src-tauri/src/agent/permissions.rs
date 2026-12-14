use crate::agent::tools::ToolContext;
use crate::error::{AppError, AppResult};
use crate::types::{AgentEvent, PermissionDecision, PermissionRequest};
use std::sync::OnceLock;
use tokio::sync::oneshot;

pub struct PermissionCheck<'a> {
    pub tool: &'a str,
    pub summary: String,
    pub detail: Option<String>,
    pub command: Option<String>,
    pub path: Option<String>,
    pub diff: Option<String>,
    pub catastrophic: bool,
    pub key: String,
}

pub async fn ensure_permission(
    ctx: &ToolContext,
    check: PermissionCheck<'_>,
) -> AppResult<()> {
    let full_access = ctx.permission_mode == "full";
    if full_access && !check.catastrophic {
        return Ok(());
    }
    let scoped_key = format!("{}:{}", ctx.chat_id, check.key);
    if !check.catastrophic && ctx.state.is_allowed(&scoped_key) {
        return Ok(());
    }
    if ctx.cancel.is_cancelled() {
        return Err(AppError::cancelled());
    }

    let request_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = oneshot::channel();
    {
        let mut pending = ctx
            .state
            .permissions
            .lock()
            .map_err(|_| AppError::message("Permission state is unavailable."))?;
        pending.insert(request_id.clone(), tx);
    }

    let _ = ctx.channel.send(AgentEvent::Permission {
        request: PermissionRequest {
            request_id: request_id.clone(),
            tool: check.tool.to_string(),
            summary: check.summary,
            detail: check.detail,
            command: check.command,
            path: check.path,
            diff: check.diff,
            catastrophic: check.catastrophic,
        },
    });

    let reply = tokio::select! {
        _ = ctx.cancel.cancelled() => {
            if let Ok(mut pending) = ctx.state.permissions.lock() {
                pending.remove(&request_id);
            }
            return Err(AppError::cancelled());
        }
        reply = rx => reply.map_err(|_| AppError::message("The permission request was closed."))?,
    };

    match reply.decision {
        PermissionDecision::AllowOnce => Ok(()),
        PermissionDecision::AllowChat => {
            ctx.state.allow(scoped_key);
            if let Ok(db) = ctx.state.db.lock() {
                let _ = crate::db::add_chat_permission(&db, &ctx.chat_id, &check.key);
            }
            Ok(())
        }
        PermissionDecision::Deny => Err(AppError::denied(
            reply
                .reason
                .filter(|reason| !reason.trim().is_empty())
                .unwrap_or_else(|| "The user denied this action.".into()),
        )),
    }
}

pub fn is_catastrophic_command(command: &str) -> bool {
    static PATTERNS: OnceLock<Vec<regex::Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            r"(?i)\bformat-volume\b",
            r"(?i)\bformat\s+[a-z]:",
            r"(?i)\bclear-disk\b",
            r"(?i)\binitialize-disk\b",
            r"(?i)\bdiskpart\b",
            r"(?i)\bbcdedit\b",
            r"(?i)\bcipher\s+/w\b",
            r"(?i)\bremove-item\b[^\r\n]*-recurse\b[^\r\n]*(?:\$env:(?:systemdrive|userprofile)|\$home)\b",
            r"(?i)\bremove-item\b[^\r\n]*(?:\$env:(?:systemdrive|userprofile)|\$home)\b[^\r\n]*-recurse\b",
            r"(?i)remove-item\b[^\r\n]*\b(c:\\|c:/|\$env:systemdrive|\$env:userprofile)\s*(\\|/)?\s*(\*|$)",
            r"(?i)\b(rd|rmdir)\s+/s\s+/q\s+[a-z]:\\?\s*(\*|$)",
            r"(?i)\bdel\s+/[fsq]\b[^\r\n]*[a-z]:\\\s*(\*|$)",
            r"(?i)\brm\s+-rf\s+/(\s|$)",
            r"(?i)\brm\s+-rf\s+~(\s|/|$)",
            r"(?i)\bRemove-Item\b[^\r\n]*-Recurse[^\r\n]*\bC:\\Users\\[^\\\s]+\\?\s*$",
            r"(?i)\b(Stop-Computer|Restart-Computer)\b",
        ]
        .iter()
        .filter_map(|pattern| regex::Regex::new(pattern).ok())
        .collect()
    });
    patterns.iter().any(|regex| regex.is_match(command))
}

pub fn is_catastrophic_delete(path: &std::path::Path) -> bool {
    let text = path.to_string_lossy().to_lowercase();
    let trimmed = text.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return true;
    }
    // Drive roots.
    if trimmed.len() <= 2 && trimmed.ends_with(':') {
        return true;
    }
    if let Some(home) = dirs::home_dir() {
        let home = home.to_string_lossy().to_lowercase();
        let home = home.trim_end_matches(['\\', '/']);
        if trimmed == home {
            return true;
        }
    }
    for root in [dirs::document_dir(), dirs::desktop_dir(), dirs::download_dir()] {
        if let Some(root) = root {
            let root = root.to_string_lossy().to_lowercase();
            let root = root.trim_end_matches(['\\', '/']);
            if trimmed == root {
                return true;
            }
        }
    }
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let windows = windows.to_lowercase();
    if trimmed == windows.trim_end_matches(['\\', '/']) {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{is_catastrophic_command, is_catastrophic_delete};
    use std::path::Path;

    #[test]
    fn blocks_recursive_disk_and_profile_deletion_commands() {
        for command in [
            "Format-Volume -DriveLetter C",
            "Clear-Disk -Number 0",
            "Remove-Item -Recurse C:\\Users\\Birat",
            "Remove-Item -Recurse $env:USERPROFILE",
            "Remove-Item \"$env:USERPROFILE\\*\" -Recurse",
            "Remove-Item $HOME -Recurse",
            "rm -rf /",
        ] {
            assert!(is_catastrophic_command(command), "should block: {command}");
        }
    }

    #[test]
    fn allows_ordinary_project_commands() {
        for command in [
            "npm run dev",
            "Remove-Item .\\target -Recurse",
            "cargo test",
        ] {
            assert!(!is_catastrophic_command(command), "should allow: {command}");
        }
    }

    #[test]
    fn identifies_drive_and_user_roots_as_catastrophic_deletes() {
        #[cfg(windows)]
        assert!(is_catastrophic_delete(Path::new("C:\\")));

        if let Some(home) = dirs::home_dir() {
            assert!(is_catastrophic_delete(&home));
            assert!(!is_catastrophic_delete(&home.join("project")));
        }
    }
}
