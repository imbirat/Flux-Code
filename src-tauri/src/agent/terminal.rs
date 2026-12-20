use crate::error::{AppError, AppResult};
use crate::state::{AppState, TerminalRuntime};
use crate::types::{BrowserAutoOpen, CommandExitEvent, CommandOutputEvent, TerminalSessionInfo};
use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tauri::{AppHandle, Emitter};

pub struct RunResult {
    pub session_id: String,
    pub status: String,
    pub exit_code: Option<i32>,
    pub output: String,
    pub background: bool,
}

pub struct ProcessRequest {
    pub chat_id: String,
    pub title: Option<String>,
    pub command: String,
    pub cwd: String,
    pub timeout_ms: u64,
    pub background: bool,
    pub cancel: Option<CancellationToken>,
}

pub async fn start_process(
    app: AppHandle,
    state: Arc<AppState>,
    request: ProcessRequest,
) -> AppResult<RunResult> {
    let cwd = std::path::PathBuf::from(&request.cwd);
    if !cwd.is_dir() {
        return Err(AppError::new(
            "invalid-cwd",
            "The command's working folder does not exist.",
        ));
    }
    let session_id = uuid::Uuid::new_v4().to_string();
    let title = request
        .title
        .clone()
        .unwrap_or_else(|| first_line(&request.command, 64));
    let created_at = crate::db::now();

    {
        let db = state.lock_db();
        crate::db::add_terminal_session(
            &db,
            &session_id,
            &request.chat_id,
            &title,
            &request.command,
            &request.cwd,
            "running",
            None,
        )?;
    }
    if let Ok(mut map) = state.terminal.lock() {
        map.insert(
            session_id.clone(),
            TerminalRuntime {
                id: session_id.clone(),
                chat_id: request.chat_id.clone(),
                title: title.clone(),
                command: request.command.clone(),
                cwd: request.cwd.clone(),
                status: "running".into(),
                pid: None,
                output: String::new(),
                created_at,
            },
        );
    }

    let mut command = build_shell(&request.command);
    command
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_window(&mut command);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            if let Ok(mut map) = state.terminal.lock() {
                if let Some(runtime) = map.get_mut(&session_id) {
                    runtime.status = "failed".into();
                }
            }
            if let Ok(db) = state.db.lock() {
                let _ = crate::db::update_terminal_session(&db, &session_id, "failed");
            }
            return Err(AppError::new(
                "command-start",
                "Flux could not start the command.",
            )
            .with_detail(err.to_string()));
        }
    };
    let pid = child.id();
    if let Ok(mut map) = state.terminal.lock() {
        if let Some(runtime) = map.get_mut(&session_id) {
            runtime.pid = pid;
        }
    }
    if let Some(pid) = pid {
        if let Ok(db) = state.db.lock() {
            let _ = db.execute(
                "UPDATE terminal_sessions SET pid = ?1 WHERE id = ?2",
                rusqlite::params![pid as i64, session_id],
            );
        }
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let seen_urls: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let (done_tx, mut done_rx) = oneshot::channel::<(String, Option<i32>)>();
    let supervisor_state = state.clone();
    let supervisor_app = app.clone();
    let supervisor_session = session_id.clone();
    let supervisor_chat = request.chat_id.clone();

    let supervisor = tokio::spawn(async move {
        let state = supervisor_state;
        let app = supervisor_app;
        let session_id = supervisor_session;
        let chat_id = supervisor_chat;
        let mut readers = Vec::new();
        if let Some(stdout) = stdout {
            readers.push(tokio::spawn(pump(
                stdout,
                "stdout",
                session_id.clone(),
                chat_id.clone(),
                app.clone(),
                state.clone(),
                seen_urls.clone(),
            )));
        }
        if let Some(stderr) = stderr {
            readers.push(tokio::spawn(pump(
                stderr,
                "stderr",
                session_id.clone(),
                chat_id.clone(),
                app.clone(),
                state.clone(),
                seen_urls.clone(),
            )));
        }

        let exit = child.wait().await;
        // Give the pipes a moment to flush, but never hang on a grandchild holding them open.
        let grace = tokio::time::sleep(std::time::Duration::from_millis(900));
        tokio::pin!(grace);
        tokio::select! {
            _ = grace => {}
            _ = async {
                for reader in readers.iter_mut() {
                    let _ = reader.await;
                }
            } => {}
        }
        for reader in readers {
            reader.abort();
        }

        let (status, code) = match exit {
            Ok(status) => {
                let code = status.code();
                let status_text = if status.success() { "exited" } else { "failed" };
                (status_text.to_string(), code)
            }
            Err(_) => ("failed".to_string(), None),
        };
        if let Ok(db) = state.db.lock() {
            let _ = crate::db::update_terminal_session(&db, &session_id, &status);
        }
        state.terminal_status(&session_id, &status);
        let _ = app.emit(
            "command-exit",
            CommandExitEvent {
                session_id: session_id.clone(),
                chat_id: chat_id.clone(),
                code,
                status: status.clone(),
            },
        );
        let _ = done_tx.send((status, code));
    });

    if request.background {
        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        let (status, _) = match done_rx.try_recv() {
            Ok(value) => value,
            Err(_) => ("running".to_string(), None),
        };
        let output = session_output(&state, &session_id);
        return Ok(RunResult {
            session_id,
            status,
            exit_code: None,
            output,
            background: true,
        });
    }

    let timeout = tokio::time::sleep(std::time::Duration::from_millis(request.timeout_ms.max(1000)));
    tokio::pin!(timeout);
    let cancelled = request.cancel.clone();
    let completion = match cancelled {
        Some(cancel) => {
            tokio::select! {
                result = &mut done_rx => Some(result.ok()),
                _ = cancel.cancelled() => {
                    if let Some(pid) = pid { kill_tree(pid).await; }
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(4), &mut done_rx).await;
                    supervisor.abort();
                    let _ = state.terminal_status(&session_id, "stopped");
                    return Err(AppError::cancelled());
                }
                _ = &mut timeout => {
                    if let Some(pid) = pid { kill_tree(pid).await; }
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(4), &mut done_rx).await;
                    supervisor.abort();
                    if let Ok(db) = state.db.lock() {
                        let _ = crate::db::update_terminal_session(&db, &session_id, "timeout");
                    }
                    state.terminal_status(&session_id, "timeout");
                    let output = session_output(&state, &session_id);
                    return Ok(RunResult {
                        session_id,
                        status: "timeout".into(),
                        exit_code: None,
                        output,
                        background: false,
                    });
                }
            }
        }
        None => Some(done_rx.await.ok()),
    };

    let (status, exit_code) = completion
        .flatten()
        .unwrap_or_else(|| ("failed".to_string(), None));
    let output = session_output(&state, &session_id);
    Ok(RunResult {
        session_id,
        status,
        exit_code,
        output,
        background: false,
    })
}

async fn pump<R: tokio::io::AsyncRead + Unpin>(
    reader: R,
    stream: &'static str,
    session_id: String,
    chat_id: String,
    app: AppHandle,
    state: Arc<AppState>,
    seen_urls: Arc<Mutex<HashSet<String>>>,
) {
    let mut lines = BufReader::new(reader).lines();
    loop {
        match lines.next_line().await {
            Ok(Some(line)) => {
                let line = if line.chars().count() > 8000 {
                    format!(
                        "{}…\n",
                        line.chars().take(8000).collect::<String>()
                    )
                } else {
                    format!("{line}\n")
                };
                state.terminal_append(&session_id, &line);
                let _ = app.emit(
                    "command-output",
                    CommandOutputEvent {
                        session_id: session_id.clone(),
                        chat_id: chat_id.clone(),
                        stream: stream.to_string(),
                        text: line.clone(),
                    },
                );
                for url in extract_local_urls(&line) {
                    let fresh = seen_urls
                        .lock()
                        .map(|mut set| set.insert(url.clone()))
                        .unwrap_or(false);
                    if fresh {
                        let _ = app.emit("browser-auto-open", BrowserAutoOpen { url });
                    }
                }
            }
            Ok(None) => break,
            Err(_) => break,
        }
    }
}

fn session_output(state: &AppState, session_id: &str) -> String {
    state
        .terminal
        .lock()
        .ok()
        .and_then(|map| map.get(session_id).map(|runtime| runtime.output.clone()))
        .unwrap_or_default()
}

pub fn extract_local_urls(text: &str) -> Vec<String> {
    static URL_REGEX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let regex = URL_REGEX.get_or_init(|| {
        regex::Regex::new(
            r#"https?://(?:localhost|127\.0\.0\.1|0\.0\.0\.0)(?::\d+)?[^\s'"<>)]*"#,
        )
            .expect("valid URL regex")
    });
    let mut urls = Vec::new();
    for capture in regex.find_iter(text) {
        let url = capture
            .as_str()
            .trim_end_matches(['.', ',', ';', ')', ']'])
            .to_string();
        if !urls.contains(&url) {
            urls.push(url);
        }
    }
    urls
}

pub fn tail(output: &str, max_chars: usize) -> String {
    if output.chars().count() <= max_chars {
        return output.to_string();
    }
    let take_from = output.chars().count() - max_chars;
    let tail: String = output.chars().skip(take_from).collect();
    format!("…\n{tail}")
}

pub async fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        let mut command = tokio::process::Command::new("taskkill");
        command.args(["/PID", &pid.to_string(), "/T", "/F"]);
        hide_window(&mut command);
        let _ = command.status().await;
    }
    #[cfg(not(windows))]
    {
        let _ = tokio::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status()
            .await;
    }
}

/// Kills every process tree that Flux started and still considers running.
/// Called when the app exits so background dev servers do not become orphans.
pub fn kill_all_running(state: &AppState) {
    let pids: Vec<u32> = state
        .terminal
        .lock()
        .map(|map| {
            map.values()
                .filter(|runtime| runtime.status == "running")
                .filter_map(|runtime| runtime.pid)
                .collect()
        })
        .unwrap_or_default();
    for pid in pids {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(0x08000000)
                .status();
        }
        #[cfg(not(windows))]
        {
            let _ = std::process::Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status();
        }
    }
}

pub fn stop_session(app: &AppHandle, state: &AppState, session_id: &str) -> AppResult<()> {
    let pid = {
        let map = state
            .terminal
            .lock()
            .map_err(|_| AppError::message("Terminal state is unavailable."))?;
        map.get(session_id).and_then(|runtime| runtime.pid)
    };
    if let Some(pid) = pid {
        std::thread::spawn({
            let app = app.clone();
            let session_id = session_id.to_string();
            move || {
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new("taskkill")
                        .args(["/PID", &pid.to_string(), "/T", "/F"])
                        .creation_flags(0x08000000)
                        .status();
                }
                #[cfg(not(windows))]
                {
                    let _ = std::process::Command::new("kill")
                        .args(["-TERM", &pid.to_string()])
                        .status();
                }
                let _ = app.emit("command-stopped", session_id);
            }
        });
    }
    if let Ok(db) = state.db.lock() {
        let _ = crate::db::update_terminal_session(&db, session_id, "stopped");
    }
    state.terminal_status(session_id, "stopped");
    Ok(())
}

pub fn session_infos(state: &AppState, chat_id: &str) -> Vec<TerminalSessionInfo> {
    let db = state.lock_db();
    crate::db::list_terminal_sessions(&db, chat_id).unwrap_or_default()
}

pub fn session_output_for(state: &AppState, session_id: &str) -> Option<String> {
    state
        .terminal
        .lock()
        .ok()
        .and_then(|map| map.get(session_id).map(|runtime| runtime.output.clone()))
}

pub fn first_line(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or(text).trim();
    if line.chars().count() > max {
        format!("{}…", line.chars().take(max).collect::<String>())
    } else {
        line.to_string()
    }
}

fn build_shell(script: &str) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let mut command = tokio::process::Command::new("powershell.exe");
        command.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ]);
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = tokio::process::Command::new("sh");
        command.args(["-lc", script]);
        command
    }
}

fn hide_window(command: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        command.creation_flags(0x08000000);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

pub async fn run_user_command(
    app: AppHandle,
    state: Arc<AppState>,
    chat_id: String,
    cwd: String,
    command: String,
) -> AppResult<RunResult> {
    start_process(
        app,
        state,
        ProcessRequest {
            chat_id,
            title: Some(first_line(&command, 64)),
            command,
            cwd,
            timeout_ms: 30 * 60 * 1000,
            background: false,
            cancel: None,
        },
    )
    .await
}

pub fn cwd_for_chat(state: &AppState, chat_id: &str) -> AppResult<String> {
    let db = state.lock_db();
    let chat = crate::db::get_chat(&db, chat_id)?;
    Ok(chat
        .folder
        .unwrap_or_else(|| state.paths.default_folder.to_string_lossy().to_string()))
}

pub fn path_is_dir(path: &str) -> bool {
    Path::new(path).is_dir()
}
