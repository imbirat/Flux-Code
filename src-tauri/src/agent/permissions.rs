use crate::agent::tools::ToolContext;
use crate::error::{AppError, AppResult};
use crate::paths::is_inside;
use crate::types::{AgentEvent, PermissionDecision, PermissionRequest};
use std::path::Path;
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
    /// High-risk actions (external network, credentials, installs, destructive
    /// operations) are never auto-reviewed in Approve for me mode.
    pub high_risk: bool,
    pub key: String,
}

/// Approve for me is a review mode inside the same workspace sandbox. Only
/// lower-risk writes, edits, and folder creations inside the working folder
/// (and not touching credential-like files) are eligible for automatic review.
/// Commands, moves, deletes, reads outside the folder, browsers/fetches, and
/// anything touching sensitive paths stay on the manual approval path.
pub fn is_auto_review_eligible(mode: &str, check: &PermissionCheck<'_>, root: &Path) -> bool {
    if mode != "approve" || check.catastrophic || check.high_risk {
        return false;
    }
    if !matches!(check.tool, "write_file" | "edit_file" | "create_dir") {
        return false;
    }
    let Some(path) = check.path.as_deref() else {
        return false;
    };
    let path = Path::new(path);
    is_inside(root, path) && !is_sensitive_path(path)
}

/// True for files that commonly hold credentials or secrets. These always
/// need explicit user approval even in Approve for me mode.
pub fn is_sensitive_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let components: Vec<&str> = lower.split('/').filter(|part| !part.is_empty()).collect();
    let Some(name) = components.last().copied() else {
        return false;
    };
    const SENSITIVE_DIRS: &[&str] = &[".ssh", ".aws", ".gnupg", ".azure", ".kube", ".docker"];
    if components
        .iter()
        .any(|part| SENSITIVE_DIRS.contains(part))
    {
        return true;
    }
    if name == ".env" || name.starts_with(".env.") {
        return true;
    }
    const SENSITIVE_NAMES: &[&str] = &[
        "id_rsa",
        "id_ed25519",
        "id_ecdsa",
        "authorized_keys",
        "credentials",
        "credentials.json",
        "secrets.json",
        "secrets.toml",
        "secrets.yaml",
        "secrets.yml",
        ".npmrc",
        ".netrc",
        ".git-credentials",
        ".pypirc",
        ".htpasswd",
    ];
    if SENSITIVE_NAMES.contains(&name) {
        return true;
    }
    matches!(
        name.rsplit_once('.').map(|(_, ext)| ext),
        Some("pem" | "key" | "pfx" | "p12" | "kdbx" | "keystore" | "jks")
    )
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
    if is_auto_review_eligible(&ctx.permission_mode, &check, &ctx.root) {
        tracing::info!(tool = check.tool, decision = "auto-approved", "permission reviewed");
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
        PermissionDecision::AllowOnce => {
            tracing::info!(tool = check.tool, decision = "allow-once", "permission decided");
            Ok(())
        }
        PermissionDecision::AllowChat => {
            tracing::info!(tool = check.tool, decision = "allow-chat", "permission decided");
            if !check.catastrophic {
                ctx.state.allow(scoped_key);
                if let Ok(db) = ctx.state.db.lock() {
                    let _ = crate::db::add_chat_permission(&db, &ctx.chat_id, &check.key);
                }
            }
            Ok(())
        }
        PermissionDecision::Deny => {
            let reason = reply
                .reason
                .map(|reason| reason.trim().to_string())
                .filter(|reason| !reason.is_empty());
            tracing::info!(
                tool = check.tool,
                decision = "deny",
                has_reason = reason.is_some(),
                "permission decided"
            );
            Err(AppError::denied(reason))
        }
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

/// Conservative classifier for actions that must stay on the manual approval
/// path in Approve for me mode: package installers, credential access, and
/// external network use. It is intentionally narrow and errs toward manual
/// review (commands are never auto-approved).
pub fn is_high_risk_command(command: &str) -> bool {
    static PATTERNS: OnceLock<Vec<regex::Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            r"(?i)\b(npm|pnpm|yarn|bun)\s+(install|add|i)\b",
            r"(?i)\b(pip|pip3|python\s+-m\s+pip)\s+install\b",
            r"(?i)\bcargo\s+install\b",
            r"(?i)\b(winget|choco|scoop|msiexec|install-package|install-module)\b",
            r"(?i)\b(curl|wget|invoke-webrequest|invoke-restmethod|iwr|irm)\b",
            r"(?i)\b(git\s+(clone|push|fetch|pull)|ssh|scp|ftp|sftp)\b",
            r"(?i)\b(npm|pnpm|yarn|cargo|pip)\s+publish\b",
            r"(?i)\b(cmdkey|vaultcmd|setx)\b",
            r"(?i)\b(get-childitem|get-item|ls)\s+env:",
            r"(?i)(\.ssh\b|\.aws\b|credentials|id_rsa|id_ed25519|\.env\b|secret)",
        ]
        .iter()
        .filter_map(|pattern| regex::Regex::new(pattern).ok())
        .collect()
    });
    patterns.iter().any(|regex| regex.is_match(command))
}

pub fn is_catastrophic_delete(path: &Path) -> bool {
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
    use super::{
        is_auto_review_eligible, is_catastrophic_command, is_catastrophic_delete,
        is_high_risk_command, is_sensitive_path, PermissionCheck,
    };
    use crate::error::AppError;
    use std::path::Path;

    fn check<'a>(tool: &'a str, path: &str) -> PermissionCheck<'a> {
        PermissionCheck {
            tool,
            summary: path.into(),
            detail: None,
            command: None,
            path: Some(path.into()),
            diff: None,
            catastrophic: false,
            high_risk: false,
            key: format!("{tool}:{path}"),
        }
    }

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

    #[test]
    fn approve_mode_only_auto_reviews_lower_risk_project_writes() {
        let root = std::env::temp_dir().join(format!("flux-perm-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        let inside = dunce::canonicalize(root.join("src"))
            .unwrap()
            .join("main.ts");
        let inside_text = inside.to_string_lossy().to_string();
        let outside_text = root
            .parent()
            .unwrap()
            .join("elsewhere.txt")
            .to_string_lossy()
            .to_string();

        assert!(is_auto_review_eligible(
            "approve",
            &check("write_file", &inside_text),
            &root
        ));
        assert!(is_auto_review_eligible(
            "approve",
            &check("edit_file", &inside_text),
            &root
        ));
        assert!(is_auto_review_eligible(
            "approve",
            &check("create_dir", &inside_text),
            &root
        ));
        // Ask never auto-reviews writes.
        assert!(!is_auto_review_eligible(
            "ask",
            &check("write_file", &inside_text),
            &root
        ));
        // Commands, moves, deletes, reads and out-of-project paths stay manual.
        for tool in ["run_command", "move_path", "delete_path", "read_file", "web_fetch"] {
            assert!(!is_auto_review_eligible(
                "approve",
                &check(tool, &inside_text),
                &root
            ));
        }
        assert!(!is_auto_review_eligible(
            "approve",
            &check("write_file", &outside_text),
            &root
        ));
        // Credential-like files stay manual.
        assert!(is_sensitive_path(Path::new(".env")));
        assert!(is_sensitive_path(Path::new("C:/work/app/.env.local")));
        assert!(is_sensitive_path(Path::new("secrets.json")));
        assert!(is_sensitive_path(Path::new("certs/private.pem")));
        assert!(!is_sensitive_path(Path::new("src/environment.ts")));
        let env_path = root.join(".env");
        assert!(!is_auto_review_eligible(
            "approve",
            &check("write_file", &env_path.to_string_lossy()),
            &root
        ));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn classifies_install_network_and_credential_commands_as_high_risk() {
        for command in [
            "npm install",
            "pip install requests",
            "winget install Git.Git",
            "curl https://example.com",
            "git clone https://example.com/repo.git",
            "cmdkey /list",
            "Get-ChildItem Env:",
            "type .env",
        ] {
            assert!(is_high_risk_command(command), "should be high risk: {command}");
        }
        for command in ["dir", "npm run dev", "cargo test"] {
            assert!(!is_high_risk_command(command), "should not be high risk: {command}");
        }
    }

    #[test]
    fn deny_without_reason_does_not_invent_a_reason() {
        let without = AppError::denied(None);
        assert!(without.detail.is_none());
        let with_reason = AppError::denied(Some("Use the staging folder".into()));
        assert_eq!(with_reason.detail.as_deref(), Some("Use the staging folder"));
    }
}
