use crate::db;
use crate::error::AppResult;
use crate::paths::slugify;
use crate::types::{ChatExport, StoredMessage};
use serde_json::Value;
use std::path::Path;

pub fn chat_markdown(
    conn: &rusqlite::Connection,
    chat_id: &str,
    default_folder: &Path,
) -> AppResult<ChatExport> {
    let detail = db::chat_detail(conn, chat_id, default_folder)?;
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", detail.title.replace('\n', " ")));
    let model = match (&detail.provider, &detail.model) {
        (Some(provider), Some(model)) => format!("{provider}/{model}"),
        _ => "No model yet".into(),
    };
    out.push_str(&format!(
        "_{} · Exported {}_\n\n",
        model,
        chrono::Local::now().format("%Y-%m-%d %H:%M")
    ));
    let folder = detail
        .folder
        .clone()
        .unwrap_or_else(|| default_folder.to_string_lossy().to_string());
    out.push_str(&format!("Working folder: `{folder}`\n\n"));
    if !detail.todos.is_empty() {
        out.push_str("## To-do\n\n");
        for item in &detail.todos {
            let mark = if item.status == "done" { "x" } else { " " };
            out.push_str(&format!("- [{mark}] {}\n", item.content));
        }
        out.push('\n');
    }
    for message in &detail.messages {
        render_message(&mut out, message);
    }
    if let Some(usage) = &detail.last_usage {
        out.push_str(&format!(
            "---\n\n_Last turn: {} input tokens, {} output tokens._\n",
            usage.input_tokens, usage.output_tokens
        ));
    }
    let date = chrono::Local::now().format("%Y-%m-%d");
    let name = slugify(&detail.title, 60);
    Ok(ChatExport {
        markdown: out,
        suggested_name: format!("{name}-{date}.md"),
    })
}

fn render_message(out: &mut String, message: &StoredMessage) {
    let blocks = message.blocks.as_array().cloned().unwrap_or_default();
    if blocks.is_empty() {
        return;
    }
    let heading = if message.role == "user" { "You" } else { "Flux" };
    out.push_str(&format!("## {heading}\n\n"));
    for block in &blocks {
        let kind = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match kind {
            "text" => {
                if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                    if !text.trim().is_empty() {
                        out.push_str(text.trim_end());
                        out.push_str("\n\n");
                    }
                }
            }
            "reasoning" => {
                if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                    if !text.trim().is_empty() {
                        let seconds = block
                            .get("durationMs")
                            .and_then(|v| v.as_u64())
                            .map(|ms| format!("{:.0}s", ms as f64 / 1000.0))
                            .unwrap_or_else(|| "a moment".into());
                        out.push_str(&format!(
                            "<details><summary>Thought for {seconds}</summary>\n\n{}\n\n</details>\n\n",
                            truncate(text, 30_000)
                        ));
                    }
                }
            }
            "plan" => {
                if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                    out.push_str("### Plan\n\n");
                    out.push_str(text.trim_end());
                    out.push_str("\n\n");
                }
            }
            "tool" => {
                let name = block.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                let status = block
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                out.push_str(&format!("### Tool: `{name}`\n\n"));
                if let Some(args) = block.get("args").filter(|value| !value.is_null()) {
                    out.push_str("```json\n");
                    out.push_str(&pretty_json(args));
                    out.push_str("\n```\n\n");
                }
                if let Some(diff) = block
                    .get("diff")
                    .and_then(|v| v.as_str())
                    .filter(|value| !value.is_empty())
                {
                    out.push_str("```diff\n");
                    out.push_str(&truncate(diff, 40_000));
                    out.push_str("\n```\n\n");
                }
                let body = block
                    .get("result")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string)
                    .or_else(|| {
                        block
                            .get("error")
                            .and_then(|v| v.as_str())
                            .map(|error| format!("Error: {error}"))
                    });
                if let Some(body) = body {
                    if status != "ok" || !body.trim().is_empty() {
                        out.push_str(&format!("Status: {status}\n\n"));
                        out.push_str("```text\n");
                        out.push_str(&truncate(&body, 20_000));
                        out.push_str("\n```\n\n");
                    }
                }
            }
            "error" => {
                let text = block
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Something went wrong.");
                out.push_str(&format!("> {text}\n\n"));
            }
            "stopped" => out.push_str("_Stopped._\n\n"),
            "attachment" => {
                let name = block.get("name").and_then(|v| v.as_str()).unwrap_or("file");
                let path = block.get("path").and_then(|v| v.as_str()).unwrap_or("");
                out.push_str(&format!("- Attached `{name}` at `{path}`\n"));
            }
            _ => {}
        }
    }
}

fn pretty_json(value: &Value) -> String {
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
    truncate(&text, 12_000)
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}
