<p align="center">
  <img src="src-tauri/icons/128x128.png" width="96" height="96" alt="Flux Code logo" />
</p>

<h1 align="center">Flux Code</h1>

<p align="center"><strong>A local-first AI coding agent for Windows.</strong></p>

> [!WARNING]
> **Project discontinued:** Flux Code is no longer actively maintained. No further updates, new features, bug fixes, or official support are planned. The repository remains available as-is for anyone who wants to explore, use, or fork the project. Use it at your own discretion.


Flux Code is a native Windows desktop application that pairs a React and TypeScript interface with a Rust backend built on Tauri 2. It lets you work with an AI coding agent that can inspect a project, plan work, edit files, run PowerShell commands, manage long-running processes such as development servers, browse local previews, review diffs, restore files, and ask questions when it needs input.

Flux Code is **local-first, not offline-only**: project files, chats, settings, checkpoints and credentials are handled on your computer, while prompts, conversation context and any project content needed by the model are sent to the AI provider you configure.

<p>
  <a href="https://github.com/imbirat/Flux-Code">Repository</a> ·
  <a href="https://github.com/imbirat/Flux-Code/releases">Releases</a> ·
  <a href="DECISIONS.md">Implementation decisions</a>
</p>

| | |
| --- | --- |
| **Platform** | Windows 10 and Windows 11 (x64) |
| **Current prebuilt version** | `0.1.8` (unsigned binaries in [`release/`](release/)) |
| **Framework** | Tauri 2 (Rust backend, React 19 + Vite 6 + TypeScript frontend) |
| **Local storage** | SQLite via bundled `rusqlite`, on-disk checkpoints and logs |
| **Credentials** | Windows Credential Manager via `keyring` |
| **Installer** | NSIS per-user installer (`currentUser`), no admin prompt |
| **License** | [MIT](LICENSE) |

---

## Contents

- [Highlights](#highlights)
- [Features](#features)
  - [Coding agent and tools](#coding-agent-and-tools)
  - [Chat, composer and commands](#chat-composer-and-commands)
  - [Conversation feed and rendering](#conversation-feed-and-rendering)
  - [Checkpoints, plan mode and changes](#checkpoints-plan-mode-and-changes)
  - [Right panel: Todo, Browser, Changes, Terminal](#right-panel-todo-browser-changes-terminal)
  - [Settings](#settings)
  - [Personalization, accessibility and languages](#personalization-accessibility-and-languages)
- [Supported AI providers](#supported-ai-providers)
- [Permissions and safety](#permissions-and-safety)
- [How Flux Code works](#how-flux-code-works)
- [Getting started](#getting-started)
- [Workspaces, folders and FLUX.md](#workspaces-folders-and-fluxmd)
- [Keyboard shortcuts and slash commands](#keyboard-shortcuts-and-slash-commands)
- [Data storage and privacy](#data-storage-and-privacy)
- [Updates and release process](#updates-and-release-process)
- [Installer and uninstallation](#installer-and-uninstallation)
- [Build from source](#build-from-source)
- [Development commands and tests](#development-commands-and-tests)
- [Project structure](#project-structure)
- [Technology stack](#technology-stack)
- [Known limitations and verification status](#known-limitations-and-verification-status)
- [Troubleshooting](#troubleshooting)
- [Contributing](#contributing)
- [Security](#security)
- [License](#license)

---

## Highlights

- **Bring your own provider.** Built-in support for OpenAI, Anthropic, Google Gemini, Groq, OpenRouter and NVIDIA, plus custom OpenAI-compatible endpoints. API keys are validated against the provider before being saved and live in Windows Credential Manager, never in SQLite or the frontend.
- **A real coding agent.** Read, list, search, write, edit, create folders, move, delete, run PowerShell commands, stream output, manage background processes, maintain a to-do list, ask structured questions and open a browser preview.
- **Permission controls that match risk.** Three modes — **Ask for permissions** (default), **Approve for me** and **Full access** — with inline approval cards, chat-scoped approvals and an extra confirmation for catastrophic system operations.
- **Composer built for coding.** A single rounded composer box over the feed with `+` attachments, permission and Plan controls, a model/effort trigger whose model name opens the searchable provider-grouped model picker and whose effort label opens the effort slider (with an inline `Ctrl+Shift+M` hint), context usage meter and automatic compaction. The working folder lives in the chat title menu.
- **Review before you keep it.** Per-turn file checkpoints let you restore a turn; the Changes tab shows per-file diffs with Accept and Reject; the Terminal tab has live sessions and Stop; the Browser tab is a real Tauri child webview.
- **Rich, readable conversation feed.** Right-aligned blue user bubbles with attachment pills, streaming Markdown with CommonMark + GFM, KaTeX, Mermaid and sanitized HTML, compact transparent tool rows, and expanded file-change cards for created/edited files with line numbers, syntax highlighting and Copy. Provider reasoning traces are never shown or stored.
- **Codex-style sidebar.** A collapsible sidebar that derives **Projects** from chats with non-default working folders (chats nested under each folder) and lists remaining chats under **Recents**, with local search, hover rename/export/delete, Settings and an update dot.
- **Native Windows experience.** Per-user NSIS installer, Start menu entry, optional desktop shortcut, WebView2 bootstrapper, uninstaller registered in Apps & features, and a default `Documents\fluxprojects` folder created only when missing.
- **Localized interface.** English (US), Português (Brasil) and Español (España), with instant switching and English fallback.
- **No accounts, billing, cloud sync, analytics or telemetry.** Flux Code talks only to the providers and update endpoint you configure.

---

## Features

### Coding agent and tools

The agent works inside the chat's selected project folder. Tools are defined and executed in Rust; the model only sees tool definitions and results.

| Tool | What it does |
| --- | --- |
| `read_file` | Read a text file with numbered lines, optionally a line range. Files larger than 2,000,000 bytes are rejected. |
| `list_dir` | List the immediate contents of a folder. |
| `search` | Search file contents respecting `.gitignore`, as literal text (case-insensitive) or a Rust regular expression, with an optional glob and subfolder. |
| `write_file` | Create or replace a file, creating parent folders. |
| `edit_file` | Replace an exact block of text; requires a unique match unless `replace_all` is set. |
| `create_dir` | Create a folder, including missing parents. |
| `move_path` | Move or rename a file or folder; the destination must not exist. |
| `delete_path` | Delete a file or folder and its contents; always requires approval outside Full access and still asks for confirmation when catastrophic. |
| `run_command` | Run PowerShell in the working folder, streaming stdout/stderr to the feed and Terminal tab. Foreground timeout defaults to 120 s (max 600 s); background mode starts long-running processes such as dev servers. Cancels the whole process tree on Windows. |
| `todo_write` | Replace the chat's to-do list (3–7 concrete items, one `in_progress` at a time). |
| `ask_user` | Ask one or more clarifying questions with 2–4 options each, plus a free-text Other field. |
| `browser_open` | Open an `http(s)` URL or local HTML file in the Browser tab. |
| `web_fetch` | Fetch a public `http(s)` page and return its text. Requires approval in Ask mode. |
| `web_search` | Optional; only exposed to the model when a Brave Search or Tavily key is configured. Requires approval in Ask mode. |

Additional agent behavior:

- Paths are canonicalized and confined to the working folder. `..` traversal and symlink/junction escapes are rejected as `invalid-path`; explicit outside paths go through permission gating.
- Command output is redacted for credentials and truncated/tail-trimmed for storage and display.
- `FLUX.md` in the project folder is loaded into the system prompt and indicated in the chat header.
- A customizable system prompt lives at `%APPDATA%\com.flux.code\system-prompt.md` (installed from `src-tauri/resources/system-prompt.md` on first run).

### Chat, composer and commands

The chat header is a seamless part of the feed (no divider): the chat title with a chevron opens the folder menu, and subtle actions on the right open `FLUX.md`, export the chat and toggle the right panel. Loaded `FLUX.md` and Full access appear as compact badges.

The composer is a single rounded box anchored at the bottom of the conversation feed:

- **Working folder menu** — click the chat title in the header to open a popover with **Open folder…**, **Default project** (`Documents\fluxprojects`) and recent folders. The selected folder is checked. Each chat remembers its folder; chats in the default folder appear under Recents in the sidebar, chats in other folders are grouped under Projects.
- **Input box** — placeholder "Work with Flux", plain `+` attach button, permission and Plan controls, combined model/effort pill, context meter and a 28 px circular send button (white with a dark arrow in dark theme, dark with a white arrow in light theme, muted while disabled, square Stop while generating). Enter sends; Shift+Enter inserts a newline.
- **Model picker** — clicking the model name (or pressing `Ctrl+Shift+M` when the model has no effort levels) opens a 254 px popover with a "Select model" header, search field, provider-grouped rows, a check on the active model, and "Connect a provider" when no models are configured. "Connect a provider" opens Settings on Providers.
- **Effort control** — sits beside the model. Clicking the effort label (or pressing `Ctrl+Shift+M`, or clicking the model row in the effort popover to switch back) opens the effort popover. Only levels supported by the selected model are offered (for example Low, Medium, High, Extra High, Max, and Minimal/None where the provider exposes them). Models without effort support show a fixed Low label and send no effort parameter, and `Ctrl+Shift+M` falls back to the model picker. Supported models default to Medium and remember their choice per model. The 254 px effort popover has a blue current-level title, a muted model row and a slider with stop dots and drag/keyboard control (arrow keys, Home/End). Hovering the effort label shows a "Select effort · Ctrl+Shift+M" hint.
- **Attachments** — file and image attachments are offered only when the selected model supports them. Images can be attached or dropped only for vision-capable models; unsupported drops show a notice. Pending attachments appear as rounded pill chips above the textarea.
- **Context meter and compaction** — shows used/available tokens with a ring; older messages are automatically summarized around 80% of the model's context window, and `/compact` summarizes on demand. Full chat history remains visible locally.
- **`@file` mentions** — type `@` followed by a fuzzy query to attach project files; indexing is `.gitignore`-aware and skips common build/dependency folders.
- **Slash commands** — typing `/` opens the command list with keyboard navigation. Commands: `/new`, `/model`, `/clear`, `/compact`, `/plan`, `/init`, `/settings`, `/attach`, `/export`.
- **Command palette** — `Ctrl+K` searches actions, chats and models. Actions include new chat, toggle sidebar/right panel, focus composer, open settings, switch model, export chat, toggle plan mode, switch permission mode (Ask ↔ Approve for me only), compact conversation, edit `FLUX.md`, open Browser/Terminal tabs and toggle theme.
- **Export** — export the current chat as a Markdown file, including to-dos, messages, tool summaries and last-turn token usage.
- **Drag and drop** — dropping image files works when the selected model can read images.

### Conversation feed and rendering

- Streaming assistant responses update in place without reloading the chat.
- User messages are right-aligned blue bubbles (pale blue in light theme) with attachment pills above them.
- Assistant text streams in a single readable column. Message metadata (time, Copy, Restore files) stays hidden until the message is hovered.
- Tool activity uses compact, transparent single-line rows with an outline icon, label, detail, +/- counts when relevant and a subtle chevron. Running, error and cancelled states stay visible; successful rows avoid extra "Done" chrome. Clicking a row expands its arguments, output and duration inside a bordered card.
- **File-change cards** — `write_file` and `edit_file` results render as **Created file** / **Edited file** rows. When a diff or change counts are available the row opens a bordered card with the file basename, green `+N` and red `-M` counts, a Copy button and a unified diff view. The diff view parses hunks, shows line numbers, highlights syntax with highlight.js for common languages (capped for very large diffs), uses a green-tinted creation surface with a green left bar, and switches to a mixed add/delete/context palette for edits. Create/edit cards auto-open when their diff arrives unless you toggled them yourself; non-file tools keep their arguments/output inside the expanded card.
- **No hidden chain-of-thought.** Provider reasoning content is never shown, forwarded to other providers or persisted as a trace. Providers emit timing only, which the UI uses for a restrained shimmer/status; this is disabled under reduced motion.
- Markdown supports CommonMark + GFM, tables, KaTeX math, Mermaid diagrams and sanitized HTML (raw HTML is passed through `rehype-sanitize`; scripts and objects are blocked). Code blocks show a language label and Copy. Inline code uses a soft dark chip.
- A **Jump to latest** control appears when the feed is scrolled away from the newest message.
- Chat header shows the loaded `FLUX.md` indicator and a compact Full access badge; the title chevron opens the folder menu.

### Checkpoints, plan mode and changes

- **Checkpoints** — before a turn mutates files, their prior contents are snapshotted under the app data folder, keyed by chat and turn. **Restore files** on a turn puts files back and deletes files created by that turn, without needing git.
- **Plan mode** — toggle with the composer Plan chip, `Shift+Tab`, `/plan`, or the command palette. In Plan mode the tool set is read-only: only reading/listing/searching, `ask_user`, `todo_write` and plan output are allowed; writes, commands, browser and web tools are blocked. A plan card offers **Approve and build** (turns Plan mode off and queues one build turn) or **Revise**.
- **Changes tab** — lists files changed by the chat with per-file diffs and **Accept** / **Reject** actions. Reject restores that file from its turn checkpoint.
- Permission requests appear inline with **Allow once**, **Allow for this chat** and **Deny** (plus optional reason). Denying sends the model a reason only when you supply one.

### Right panel: Todo, Browser, Changes, Terminal

The right panel is collapsible and remembers its active tab. It opens automatically the first time the agent creates a to-do list.

- **Todo** — shows the agent's task list as pending, in progress and done.
- **Browser** — a real Tauri child webview (not an iframe) with address bar, back, forward, reload, open-external and loading indicator. It accepts HTTPS, localhost and local HTML files. Agent `browser_open` can navigate it; a localhost URL discovered in command output opens the Browser tab automatically, and confirmed project changes reload it. The child webview (`flux-browser`) has no Tauri capability access and is hidden whenever another tab, Settings, the palette or a modal covers it.
- **Changes** — per-file diffs with Accept/Reject and jump to the turn checkpoint.
- **Terminal** — live output for command and background sessions, one session per command/process, **Stop** to cancel the process tree, and a prompt to run your own PowerShell commands through the same Rust terminal service. Running processes are terminated on app exit.

### Settings

Settings opens as a full-screen view with a persistent 260 px left rail (Back to app, search, grouped sections) and a centered content column. Search filters visible setting names and descriptions locally and shows a no-results state. Sections:

- **General** — default working folder, Plan mode default, sidebar collapsed default.
- **Appearance** — theme (System, Dark, Light) and accent (Default, Blue, Purple, Red, White) with the helper text "Set the color for highlights and selected controls". Changes apply instantly and persist.
- **Language** — Default, English (US), Português (Brasil), Español (España); instant switch, English fallback, all labels in flat locale JSON files.
- **Chats** — delete all chats with confirmation and a warning that project files are not deleted; asks again if a chat is active/running; provider credentials are kept.
- **Providers** — connect built-in or custom model providers, validate keys, manage enabled models and per-model effort overrides, and configure optional web-search keys (Brave Search, Tavily).
- **Privacy & data** — shows the SQLite/storage location, explains Credential Manager key storage and `Documents\fluxprojects`, and offers delete-all chats.
- **About** — **Updates** block first (current version/commit, status, Check for updates, Update now, auto-update switch on by default), then logo, name, version, commit, build date, repository link, release notes and Copy diagnostics (version, commit, OS and WebView2 only).

The Sidebar Settings icon shows a dot while an update is available, downloading, ready or installing. There are no account, billing or cloud-sync menus.

### Personalization, accessibility and languages

- System, Dark and Light themes with light equivalents for every dark token.
- Five accent choices; **Blue** (`#0285ff`) drives primary buttons, focus rings, links, selection and shimmer.
- `prefers-reduced-motion` disables animations, transitions and shimmer.
- Keyboard-accessible menus, popovers, tabs, plan cards and permission dialogs with ARIA labels, focus rings and Escape-to-close.
- Three locales with full key parity; the UI never requires a restart to switch language.
- Native Windows title bar/decorations are kept; Flux Code does not inject custom titlebar or account chrome.

---

## Supported AI providers

Flux Code has three provider adapter families. Built-in providers and their formats:

| Provider | API format | Key page |
| --- | --- | --- |
| OpenAI | OpenAI-compatible; Chat Completions by default, Responses API for models that require it | <https://platform.openai.com/api-keys> |
| Anthropic | Native Messages API | <https://console.anthropic.com/settings/keys> |
| Google Gemini | Native Gemini API | <https://aistudio.google.com/apikey> |
| Groq | OpenAI-compatible | <https://console.groq.com/keys> |
| OpenRouter | OpenAI-compatible; sends `X-Title: Flux Code` and the configured repository URL as `HTTP-Referer` | <https://openrouter.ai/keys> |
| NVIDIA | OpenAI-compatible | <https://build.nvidia.com/> |
| Custom | OpenAI-compatible endpoint with a name and base URL (optional key) | — |

Provider details:

- Connecting a provider validates the API key with a real model-list request before accepting it. Connected providers show **Connected** and **Select models**.
- The Select models modal supports search, live fetch, cached fallback with refresh, manual model IDs, enabling/disabling models and a per-model reasoning-effort toggle (off by default for unknown and custom models).
- Model metadata comes from live/cached provider lists, `model_capabilities.json` and name patterns. Effort levels map to native parameters: OpenAI `reasoning_effort`, Anthropic thinking budgets and Gemini `thinkingConfig`.
- Adapter parsers are independently testable with recorded non-secret fixtures in `src-tauri/src/providers/fixtures/`, covering streamed text, tool calls, finish events, usage/no usage, errors, partial JSON tool arguments, unexpected model-list fields and UTF-8 chunk boundaries.
- **Vision**: image attachments are sent only when the selected model is recognized as supporting images. Other models receive no image content.
- **Web search** (optional): in **Settings → Providers → Web search**, add a key for **Brave Search** or **Tavily**. The key is validated with a one-result lookup and stored in Windows Credential Manager under `search:brave` or `search:tavily`. When configured, the agent receives the `web_search` tool. Environment variables `FLUX_BRAVE_SEARCH_KEY`, `BRAVE_API_KEY` or `TAVILY_API_KEY` act only as a development fallback when no vault key is saved.
- Provider billing, quotas, rate limits, model availability and terms are controlled by the provider. You supply your own API keys.

---

## Permissions and safety

Flux Code executes tools in Rust and checks permission rules before side effects. The active mode is shown as a chip in the composer.

### Ask for permissions (default)

- Reading, listing and searching inside the working folder are automatic.
- Commands, writes, edits, creates, moves, deletes, access outside the working folder, browser/web tools and other side effects show an inline **Permission needed** card with **Allow once**, **Allow for this chat**, **Deny** and optional reason.
- **Allow for this chat** is persisted per chat and scoped to matching operations; it is not a blanket approval for every action.
- A denial returns your reason to the model only if you typed one.

### Approve for me

- Keeps the same sandbox and manual approval for high-risk work.
- Auto-approves only lower-risk `write_file`, `edit_file` and `create_dir` calls inside the canonical project root that are not catastrophic and do not touch sensitive paths (such as credential/key files, `.env*` and `.ssh`).
- Commands, moves, deletes, outside reads, browser/web tools, installs, credential access and destructive operations still require manual approval.

### Full access

- No routine prompts for workspace tools and commands.
- Catastrophic operations (for example disk format/partition commands, system-wide recursive deletes, drive-root or user-profile deletes and shutdown/restart) still emit a separate confirmation Permission event. Chat-scoped "allow for chat" never applies to catastrophic actions.
- Switching to Full access requires a one-time confirmation dialog and keeps a persistent visible badge. The command palette's permissions action only cycles Ask ↔ Approve for me; Full access must be enabled through the composer confirmation.

### Practical safety guidance

- Review commands before approving them, especially anything that installs software, deletes data, changes system settings or accesses files outside the project.
- Use a dedicated project folder and keep important work backed up or under version control.
- Prefer **Ask for permissions** when working in an unfamiliar repository or with an unfamiliar model.
- Permission prompts are **not an operating-system sandbox**. An approved command runs with the privileges of your Windows account and can affect files beyond the project folder.

---

## How Flux Code works

1. You choose a working folder (default `Documents\fluxprojects`) and select a configured provider and model.
2. You send a message in the composer.
3. Flux Code streams the model response. When the model requests tools, Rust checks permission rules before executing them.
4. Tool results are streamed back to the feed and Terminal/Browser/Changes/Todo panels as appropriate, then returned to the model.
5. The agent continues working, asks a clarifying question, requests approval or reports the outcome.

For example, you can ask the agent to inspect a project, find a bug, edit the relevant files, run the project's tests and summarize what changed. Actual results depend on the selected model, provider limits, permissions and the project itself.

---

## Getting started

### Run the prebuilt binaries

The repository's [`release/`](release/) folder contains Windows x64 binaries for version `0.1.8`:

| File | Purpose |
| --- | --- |
| `release/fluxcode.exe` | Standalone application executable (portable, no installer required). |
| `release/fluxinstaller.exe` | Per-user NSIS installer. |
| `release/SHA256SUMS.txt` | SHA-256 checksums and byte sizes for the release files. |

These binaries are unsigned and were built locally with `build.ps1 -SkipInstall -Unsigned`. They do not include `latest.json` or an updater signature; signed updater artifacts are produced only by the release workflow when signing secrets are configured. GitHub Releases may be empty until a signed release is published with those secrets.

To install, run `release/fluxinstaller.exe`. It installs for the current user without an admin prompt.

### 1. Configure an AI provider

1. Launch Flux Code.
2. Open **Settings → Providers**.
3. Choose a built-in provider, or add a Custom OpenAI-compatible provider with a name and base URL.
4. Paste the API key. Flux Code validates it with a model-list request before saving.
5. In **Select models**, enable the models you want to use.
6. Optionally scroll to **Web search** and connect a Brave Search or Tavily key for `web_search`.

API keys are stored in Windows Credential Manager, never in the local database or frontend.

### 2. Choose a working folder and model

Pick the model from the composer's model picker. The current folder is shown in the chat title menu; use **Open folder…** to pick another folder, or choose **Default project** (`Documents\fluxprojects`) or a recent folder.

### 3. Describe the task and review actions

Type in **Work with Flux** and press Enter. While generating, the send button becomes Stop. Keep the permission mode appropriate to the task and review approval cards before allowing changes or commands.

### Optional settings

- Create a `FLUX.md` in your project (or run `/init`) to give Flux persistent project instructions.
- Try Plan mode (`Shift+Tab`) for research and a proposed plan before edits.
- Use `Ctrl+K` for the command palette, `@file` for fuzzy file references and `/` for slash commands.

---

## Workspaces, folders and FLUX.md

- The default project root is the real Windows Documents known folder plus `fluxprojects` (`Documents\fluxprojects`, resolved through the Windows Known Folder API so OneDrive-redirected Documents works).
- The installer and the app create `Documents\fluxprojects` only when it is missing; existing folders and contents are never emptied or rewritten. The app shows a dismissible one-time notice when it creates the folder.
- A chat remembers its working folder. Chats without an explicit folder use `Documents\fluxprojects`. Pick another folder per chat from the chat title menu in the header. The sidebar groups chats in other folders under **Projects** (with chats nested under each folder) and lists default-folder chats under **Recents**.
- File tools resolve paths relative to the chat's working folder. The `@file` index respects `.gitignore` rules and skips common generated/dependency directories (`node_modules`, `.git`, `target`, `dist`, `build`, `.next`, `.venv`, etc.).
- **`FLUX.md`** in the working folder is read at the start of every turn and included in the system prompt. The chat header shows a `FLUX.md` indicator when it is loaded, and **Edit FLUX.md** (or `/init`) opens the editor modal. `FLUX.md` is never sent as a user message.

---

## Keyboard shortcuts and slash commands

### Shortcuts

`Ctrl` is the primary modifier; `Ctrl+,` etc. are handled at the app level.

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` | Open/close the command palette |
| `Ctrl+,` | Open Settings |
| `Ctrl+N` | New chat |
| `Ctrl+Shift+M` | Select effort (falls back to the model picker when the model has no effort levels) |
| `Ctrl+B` | Toggle sidebar |
| `Ctrl+Shift+B` | Toggle right panel |
| `Ctrl+J` | Focus the composer |
| `Shift+Tab` (in composer) | Toggle Plan mode |
| `Enter` | Send message / run selected slash command / attach selected mention |
| `Shift+Enter` | New line in the composer |
| `Arrow Up` / `Arrow Down` | Navigate slash commands, file mentions and the model picker |
| `Esc` | Close Settings, palette, menus and modals; stop editing |
| `Home` / `End` / arrow keys | Adjust the effort slider when focused |

### Slash commands

| Command | Action |
| --- | --- |
| `/new` | Start a new chat in the default folder context |
| `/model` | Open the model picker |
| `/clear` | Start a new chat with the same folder |
| `/compact` | Summarize older messages to free context |
| `/plan` | Toggle Plan mode |
| `/init` | Create or edit `FLUX.md` in the working folder |
| `/settings` | Open Settings |
| `/attach` | Attach files |
| `/export` | Export the current chat as Markdown |

---

## Data storage and privacy

Flux Code keeps application data on the local Windows machine.

| Data | Location |
| --- | --- |
| SQLite database (chats, messages, to-dos, changes, checkpoints metadata, provider metadata, console/terminal metadata, settings) | `%APPDATA%\com.flux.code\flux.db` |
| Database migration backups | `%APPDATA%\com.flux.code\backups\` |
| Turn checkpoints | `%APPDATA%\com.flux.code\checkpoints\` |
| Logs | `%APPDATA%\com.flux.code\logs\` |
| System prompt (installed on first run, editable) | `%APPDATA%\com.flux.code\system-prompt.md` |
| WebView/app caches | `%LOCALAPPDATA%\com.flux.code\` |
| Provider and web-search API keys | Windows Credential Manager (`flux-code` service; targets like `openai.flux-code`, `search:brave`) |
| Default project folder | `%USERPROFILE%\Documents\fluxprojects` (real Documents known folder) |

Schema and migration:

- SQLite `PRAGMA user_version` tracks schema version (currently `SCHEMA_VERSION = 2`). Legacy unversioned databases with existing tables are treated as v1.
- Before migrating, Flux Code writes a `VACUUM INTO` backup under `backups/`, runs migrations transactionally and never erases the database on failure.
- A newer database than the app supports is rejected with `db-newer`. A failed migration keeps the database file and returns an actionable `db-migration` error; startup opens an error screen with Retry instead of panicking.

What local-first means:

- Chat history, settings, checkpoints and logs are stored locally.
- API keys are stored through Windows Credential Manager rather than plaintext in SQLite.
- Project files are read and modified locally on your computer.
- **Network requests are required for hosted AI providers.** Your prompts, conversation context and relevant project content are sent to the provider you choose. Review that provider's privacy policy, retention and terms before using Flux Code with private or sensitive code.
- When web search is configured, queries are sent to Brave Search or Tavily. `web_fetch` fetches the URL the model requests.
- Update checks contact the configured GitHub release endpoint (`https://github.com/imbirat/Flux-Code/releases/latest/download/latest.json`) unless the updater isn't configured.
- There are no analytics, telemetry, cloud sync, account or billing services.

Deleting chats in **Settings → Chats** (or Privacy & data) removes chats from the local database after confirmation and does not delete project files or provider keys. It asks again if a chat is active or a command is running.

---

## Updates and release process

### Versioning

- `VERSION` stores `MAJOR.MINOR` (currently `0.1`).
- `BUILD` is the git commit count: `git rev-list --count HEAD`.
- The resolved version is `MAJOR.MINOR.BUILD` (the committed prebuilt binaries report `0.1.8`, build 8).
- `build.ps1` stamps the version into `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and the Rust build, plus `FLUX_COMMIT` and `FLUX_BUILD_DATE`.

### Source and updater endpoints

- The source repository is resolved from `FLUX_SOURCE_URL` or the checkout's `origin` remote (`https://github.com/imbirat/Flux-Code`). `build.ps1` refuses placeholder `OWNER/REPO` URLs.
- `src-tauri/build.rs` resolves the same at compile time (environment → git origin → configured fallback) so About, OpenRouter headers and updater metadata use the real repository.
- The updater endpoint is `${release base}/latest.json`, defaulting to `https://github.com/imbirat/Flux-Code/releases/latest/download/latest.json`.

### Local release build

The supported release pipeline is `build.ps1` (run from PowerShell):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\build.ps1 -SkipInstall -Unsigned
```

Flags:

- `-SkipInstall` — fail instead of running `npm install` when `node_modules` is missing (useful when dependencies are already installed).
- `-Unsigned` — force an unsigned build with updater artifacts disabled even if a signing key is present in the environment.

The script checks the toolchain, resolves version/source/release URLs, syncs versions, builds the frontend and NSIS installer through Tauri, then collects and verifies the fixed lowercase release contract:

| File | When | Notes |
| --- | --- | --- |
| `release/fluxcode.exe` | Always | Verified MZ header, ProductName `Flux Code`, expected FileVersion |
| `release/fluxinstaller.exe` | Always | Verified MZ header, ProductName `Flux Code`, expected FileVersion |
| `release/fluxinstaller.exe.sig` | Signed builds only | Updater signature |
| `release/latest.json` | Signed builds only | Version, notes, pub date, Windows signature and URL ending in `/fluxinstaller.exe` |
| `release/SHA256SUMS.txt` | Always | SHA-256 and byte size for each release file |

`dist/` remains frontend build output only (`index.html`, `browser-empty.html`, `assets/`); old `dist/Flux.exe`, `dist/Installer.exe`, `dist/Installer.exe.sig`, `dist/latest.json` and `dist/SHA256SUMS.txt` outputs are retired. Unsigned builds remove any stale signature/manifest from `release/`.

### Signing and CI

- Signed builds require `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Private signing material is never stored in the repository; the public key is embedded in `src-tauri/tauri.conf.json`.
- `.github/workflows/release.yml` runs on pushes to `main` and manual dispatch. It verifies that `FLUX_SOURCE_URL` matches the checkout's origin and that both signing secrets are present; if either is missing it refuses to publish rather than shipping an unsigned release.
- With secrets configured, the workflow computes `vMAJOR.MINOR.BUILD`, builds signed artifacts with `build.ps1 -SkipInstall`, verifies all assets and `latest.json`, creates the tag if needed, and publishes a GitHub Release with only the new assets (`fluxcode.exe`, `fluxinstaller.exe`, `fluxinstaller.exe.sig`, `latest.json`, `SHA256SUMS.txt`).
- A push whose head commit message contains `[skip release]` skips automatic publication.
- This repository currently has no signing secrets configured, so the release workflow intentionally fails at the secrets check on normal pushes. Use `[skip release]` for commits that should not trigger a release attempt.

### In-app updates

- Update checks run at launch, every 6 hours, and from **Check for updates** in Settings → About. Versions compare numerically.
- With **auto-update** on (default), an available update is downloaded and signature-verified in the background and remembered in `localStorage` (`flux.pendingUpdate`, `flux.lastReleaseNotes`). On the next launch, if auto-update is on and no agent turn or command is active, Flux Code installs the pending update (Windows launches the signed installer and exits).
- Otherwise the app notifies you and offers **Update now**, which downloads if needed and installs only when no turn or command is active. Active work is never interrupted.
- **Signature failures** are classified and shown as errors with pending state cleared. Offline/network check failures stay quiet (muted status, no toast).
- The Tauri updater plugin verifies the minisign signature against the embedded public key before installing.

---

## Installer and uninstallation

The NSIS installer is built from a pinned Tauri template (`src-tauri/installer/installer.nsi`) with hooks in `src-tauri/installer/hooks.nsh`.

- **Per-user install** under `%LOCALAPPDATA%\Programs\Flux Code`; no administrator prompt. Legacy `Programs\Flux` install paths are not reused on upgrade; the new default path is used without running an old uninstaller.
- **Start menu** folder and shortcut are named **Flux Code**; the finish page offers **Launch Flux Code** and an optional desktop shortcut.
- **Uninstaller** is registered under Windows Apps & features.
- **WebView2**: Tauri's silent bootstrapper runs only when WebView2 is missing (minimum version `110.0.1531.0`).
- **Projects folder**: the post-install hook resolves the real Documents known folder (`GetKnownFolderPath` for `FOLDERID_Documents`, `$DOCUMENTS` fallback) and creates `fluxprojects` only if missing. It never deletes contents.
- **Default uninstall** removes the app, shortcuts and registry entry. It keeps `%APPDATA%\com.flux.code` (chats, settings, checkpoints, logs, system prompt), `%LOCALAPPDATA%\com.flux.code` caches, Windows Credential Manager keys and `Documents\fluxprojects`.
- **Also remove my data** (opt-in checkbox or `/DELETEAPPDATA`, never during `/UPDATE`) removes `%APPDATA%\com.flux.code` and `%LOCALAPPDATA%\com.flux.code`. Provider/search credentials in Windows Credential Manager and files in `Documents\fluxprojects` are still kept. The confirmation page explains this scope.

---

## Build from source

Flux Code targets Windows only. The instructions below build the Windows desktop app; they are not Linux or macOS instructions.

### Prerequisites

| Requirement | Details |
| --- | --- |
| Operating system | Windows 10 or Windows 11 (x64). |
| Git | Required to clone the repository; `build.ps1` reads `origin` and commit metadata. |
| Node.js | 22 or newer recommended (this tree was verified with Node.js 26.15.0). Use a version supported by Vite 6. |
| npm | Installed with Node.js. `package-lock.json` is committed; use `npm ci`. |
| Rust | Stable Rust toolchain with the MSVC Windows target (Cargo `rust-version = "1.77.2"`). |
| Microsoft C++ Build Tools | **Desktop development with C++** workload and a Windows SDK. Required by Tauri. |
| WebView2 Runtime | Required to render the window; normally present on current Windows 10/11. The installer bootstraps it when missing. |

Useful setup links:

- [Node.js downloads](https://nodejs.org/en/download)
- [Rust installation](https://www.rust-lang.org/tools/install)
- [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
- [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/)
- [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/)

### 1. Clone the repository

```powershell
git clone https://github.com/imbirat/Flux-Code.git
cd Flux-Code
```

### 2. Install JavaScript dependencies

```powershell
npm ci
```

### 3. Run in development mode

```powershell
npm run tauri dev
```

This starts the Vite dev server on port `1420` (strict port; HMR port `1421` when `TAURI_DEV_HOST` is set) and launches the Tauri desktop window. The frontend watches `src/`; Rust changes rebuild the Tauri app.

### 4. Build the release

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\build.ps1
```

Use `-Unsigned` to build without updater signing artifacts, or `-SkipInstall` if `node_modules` already exists. See [Updates and release process](#updates-and-release-process) for outputs.

### Build-time environment variables

| Variable | Purpose |
| --- | --- |
| `FLUX_SOURCE_URL` | Overrides the resolved source repository URL (must be https and not a placeholder). |
| `FLUX_RELEASE_BASE_URL` | Overrides the release asset base URL; defaults to `<source>/releases/latest/download`. |
| `FLUX_VERSION` | Explicit `MAJOR.MINOR.BUILD` version; otherwise computed from `VERSION` and commit count. |
| `FLUX_BUILD_NUMBER` | Overrides the computed build number. |
| `FLUX_COMMIT` | Commit recorded in app info (defaults to `git rev-parse HEAD`). |
| `FLUX_BUILD_DATE` | Build date shown in About. |
| `FLUX_RELEASE_NOTES` / `FLUX_RELEASE_NOTES_FILE` | Notes embedded in `latest.json` for signed builds. |
| `TAURI_SIGNING_PRIVATE_KEY` | Tauri updater signing private key (CI secret only). |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Signing key password (CI secret only). |
| `FLUX_BRAVE_SEARCH_KEY`, `BRAVE_API_KEY`, `TAVILY_API_KEY` | Development fallback search keys when no Credential Manager key is saved. |
| `TAURI_DEV_HOST` | Dev-server host override for remote device testing. |

---

## Development commands and tests

Run these from the repository root in PowerShell.

| Command | Purpose |
| --- | --- |
| `npm run tauri dev` | Run the desktop app in development mode. |
| `npm run dev` | Run the Vite frontend dev server only on port 1420. |
| `npm run build` | Type-check with `tsc --noEmit` and build the production frontend into `dist/`. |
| `npm run tauri build` | Run Tauri's build directly (for the Flux release contract and version stamping, prefer `build.ps1`). |
| `npm test` | Run Vitest once (`vitest run`). Current automated coverage lives in Rust tests. |
| `.\node_modules\.bin\tsc.cmd --noEmit` | TypeScript check without emitting files. |
| `cargo test --manifest-path src-tauri/Cargo.toml` | Run the Rust test suite (42 tests currently). |
| `powershell -NoProfile -ExecutionPolicy Bypass -File .\build.ps1 -SkipInstall -Unsigned` | Build and verify unsigned `release/` artifacts. |

### What the Rust tests cover

Current tests (42 passing locally) cover:

- Provider fixture parsers for OpenAI-compatible SSE (streamed text, tool calls, finish events, usage, errors, partial JSON arguments, disconnect, no usage, unexpected model-list fields, UTF-8 boundaries) and independent Anthropic/Gemini fixtures.
- Effort level mapping/detection and per-model overrides.
- Permission rules (Ask / Approve for me / Full access, catastrophic handling, chat-scoped approvals).
- Path traversal, symlink and junction safety.
- Documents `fluxprojects` folder creation and preservation.
- Database migration, pre-migration backup and failure behavior.
- Source/updater URL resolution metadata.
- Optional web-search provider registry and Credential Manager namespacing.

The restyled composer, sidebar, chat feed, file-change cards, model picker, effort popover, folder menu and settings views were rendered in headless Edge against a temporary mock of the Tauri IPC bridge (not committed to the repository) in dark/light themes and en-US/pt-BR and compared with the reference screenshots. Real Tauri IPC/event behavior and native WebView2 font rendering still deserve a desktop smoke test on a machine with a display.

---

## Project structure

```text
Flux Code/
├─ .github/workflows/release.yml    # Signed GitHub release workflow
├─ build.ps1                        # Version stamping, release build and verification
├─ VERSION                          # MAJOR.MINOR (0.1)
├─ DECISIONS.md                     # Implementation choices, research and verification notes
├─ README.md
├─ LICENSE
├─ index.html
├─ package.json / package-lock.json
├─ vite.config.ts / tsconfig*.json
├─ model_capabilities.json          # Model capability/effort hints
├─ public/
├─ release/                         # Prebuilt release contract (fluxcode.exe, fluxinstaller.exe, SHA256SUMS.txt)
├─ src/                             # React + TypeScript frontend
│  ├─ App.tsx                       # App shell, chat sessions, shortcuts, events, updater wiring
│  ├─ components/
│  │  ├─ Composer.tsx               # Composer, model/effort pickers, mentions, slash commands
│  │  ├─ ChatView.tsx / Blocks.tsx  # Feed, tool rows, file-change cards, approvers, plan cards, FLUX.md modal
│  │  ├─ DiffView.tsx               # Unified-diff parser, line numbers and syntax highlighting for diffs
│  │  ├─ Settings.tsx               # Full-screen settings, providers, web search, updates
│  │  ├─ RightPanel.tsx             # Todo, Browser, Changes, Terminal tabs
│  │  ├─ Sidebar.tsx                # Collapsible Projects/Recents sidebar
│  │  ├─ BrowserPanel.tsx           # Child webview controls
│  │  ├─ Markdown.tsx               # Markdown, KaTeX, Mermaid, sanitized HTML
│  │  ├─ CommandPalette.tsx         # Ctrl+K palette
│  │  ├─ Brand.tsx / ui.tsx         # Logo and shared controls
│  │  └─ ...
│  ├─ lib/                          # API bridge, types, locales/i18n, updater, utils
│  ├─ locales/                      # en-US.json, pt-BR.json, es-ES.json
│  └─ styles.css                    # Design tokens and component styles
├─ src-tauri/                       # Rust backend and Tauri config
│  ├─ Cargo.toml / Cargo.lock
│  ├─ build.rs                      # Compile-time source URL resolution
│  ├─ tauri.conf.json               # Window, CSP, NSIS bundle, updater pubkey/endpoint
│  ├─ capabilities/default.json     # Minimal capability allowlist (main window only)
│  ├─ resources/system-prompt.md    # Default system prompt
│  ├─ installer/                    # NSIS template, hooks, generated artwork
│  ├─ icons/                        # Approved brand icons for Windows and other targets
│  └─ src/
│     ├─ main.rs / lib.rs           # Entry points and Tauri command registration
│     ├─ commands.rs                # Tauri commands (chats, settings, providers, tools, panels)
│     ├─ state.rs                   # App state, event emission, services
│     ├─ db.rs                      # SQLite schema, queries, migrations and backups
│     ├─ paths.rs                   # App data, Documents folder, safe path resolution
│     ├─ types.rs / error.rs        # Shared types and typed errors
│     ├─ appinfo.rs                 # Version, commit, source and updater metadata
│     ├─ browser.rs                 # Child webview browser
│     ├─ export.rs                  # Chat Markdown export
│     ├─ agent/
│     │  ├─ mod.rs                  # Agent turn loop, streaming, compaction, checkpoints
│     │  ├─ tools.rs                # Tool definitions and execution
│     │  ├─ permissions.rs          # Path safety and permission decisions
│     │  └─ terminal.rs             # Command/background process sessions
│     └─ providers/
│        ├─ mod.rs                  # Provider registry, retries, errors, effort helpers
│        ├─ openai.rs               # OpenAI-compatible + Responses adapters
│        ├─ anthropic.rs            # Anthropic Messages adapter
│        ├─ gemini.rs               # Gemini adapter
│        ├─ models.rs               # Model metadata/capabilities/effort detection
│        ├─ search.rs               # Brave/Tavily search provider key storage
│        ├─ keys.rs                 # Credential Manager wrapper
│        ├─ sse.rs                  # SSE parser
│        └─ fixtures/               # Recorded non-secret SSE fixtures for tests
```

---

## Technology stack

| Layer | Technology |
| --- | --- |
| Desktop shell | Tauri 2 (Rust 2021 edition, Cargo MSRV 1.77.2) |
| Frontend | React 19, TypeScript 5.8, Vite 6, Tailwind CSS 4 |
| Markdown / diagrams | `react-markdown`, `remark-gfm`, `remark-math`, `rehype-katex`, `rehype-highlight`, `rehype-raw`, `rehype-sanitize`, KaTeX, Mermaid |
| Diff highlighting | `highlight.js` (`lib/common`) for syntax-highlighted unified diffs |
| Icons / fonts | `lucide-react`, Inter Variable, JetBrains Mono Variable |
| HTTP client | `reqwest` with `rustls-tls`; SSE parsing in Rust |
| Local persistence | SQLite via bundled `rusqlite`; on-disk turn checkpoints and logs |
| Credential storage | Windows Credential Manager via `keyring` 3 (`windows-native`) |
| Search index/walk | `ignore`, `globset`, `regex` |
| Diffing | `similar` |
| Packaging | Tauri NSIS bundler with pinned template and hooks |
| Updater | `tauri-plugin-updater` with minisign verification |
| Release automation | PowerShell (`build.ps1`), GitHub Actions |
| Tests | Rust `cargo test`; `tsc --noEmit` for frontend types; Vitest wired via `npm test` |

There is no Electron or Node runtime embedded; Tauri commands and events are the only bridge between React and Rust.

---

## Known limitations and verification status

### Verified locally

- Rust test suite: 42 passed, 0 failed (`cargo test --manifest-path src-tauri/Cargo.toml`).
- Frontend: `tsc --noEmit` and `npm run build` pass; production assets are emitted to `dist/`.
- UI preview: the restyled composer, sidebar, chat feed, file-change diff cards, model picker, effort popover/tooltip, folder menu and settings screens were rendered against a mock Tauri bridge in dark/light themes and en-US/pt-BR and checked for the intended geometry, colors and interactions (`Ctrl+Shift+M`, model-name click and folder menu).
- Release build: `build.ps1 -SkipInstall -Unsigned` produced `release/fluxcode.exe` (11,788,288 bytes) and `release/fluxinstaller.exe` (5,917,545 bytes) for `0.1.8` (both verified MZ / ProductName `Flux Code` / FileVersion `0.1.8`) plus `release/SHA256SUMS.txt`, with no `.sig`/`latest.json` in unsigned mode.
- Installer scenarios were tested in isolated temporary directories without touching real user data: fresh silent install, shortcuts, registry uninstaller metadata, Documents `fluxprojects` creation when missing, reinstall preserving existing files, default uninstall preserving `%APPDATA%\com.flux.code`, legacy 0.1.0 upgrade to the new install path, and cleanup.

### Not verified end-to-end in this environment

- Live provider key validation and chat streaming (no real API keys were available); adapter parsing is covered by recorded fixtures.
- Live Brave/Tavily search-key validation and `web_search` HTTP calls (unit tests cover provider lookup and vault namespace).
- Real Tauri child webview behavior for the Browser tab, localhost auto-open and reload.
- Signed updater download/install against a real release feed, tampered-signature rejection, and GitHub Actions release publishing (requires the real signing secrets).
- The opt-in **Also remove my data** uninstall branch was checked statically (condition `$DeleteAppDataCheckboxState = 1` and `$UpdateMode <> 1` deleting `%APPDATA%\com.flux.code` and `%LOCALAPPDATA%\com.flux.code`) but not executed against the real profile, because that would delete existing user data.
- Native WebView2 font rasterization and full desktop IPC smoke test on a machine with a display.

### Known product limitations

- **Provider differences:** available models, tool-calling support, reasoning controls, image support, rate limits and response formats vary by provider and model.
- **Image input:** only models recognized as vision-capable accept image attachments; other models don't receive image content.
- **Browser embedding:** the Browser child webview accepts HTTPS, localhost and local HTML; some sites may block embedding or behave differently due to their headers/CSP. Use Open externally when needed.
- **Custom providers:** Custom providers use the OpenAI-compatible API format and may need manual model IDs if model listing fails.
- **Large workspaces / files:** text reading is capped at 2 MB; directory/search/tool results are bounded and truncated; `@file` results are capped and skip ignored/common build folders.
- **Web search:** requires a Brave Search or Tavily key. Only one configured search provider is used at a time (Brave is preferred when both are saved).
- **System prompt:** installed on first run; edit `%APPDATA%\com.flux.code\system-prompt.md` to customize it.

---

## Troubleshooting

### `npm ci` fails or Node.js version is unsupported

Check versions:

```powershell
node --version
npm --version
```

Install a current Node.js LTS (22 or newer) and rerun `npm ci`.

### Rust or linker errors during build

Confirm Rust is installed, and the Microsoft C++ Build Tools are installed with the **Desktop development with C++** workload and a Windows SDK. Restart the terminal after installing toolchain components. If the app builds but the installer step fails, ensure the NSIS tooling bundled with Tauri can run and that `src-tauri\target\release\bundle\nsis\` is writable.

### The window does not render correctly

Install/update the Microsoft Edge WebView2 Runtime, then relaunch. On Windows 10/11 current builds, WebView2 is normally already present.

### Database error on startup

Flux Code shows an error screen with Retry instead of overwriting the database. Do not delete `%APPDATA%\com.flux.code\flux.db`. Check `%APPDATA%\com.flux.code\backups\` for the pre-migration backup; the error screen states whether the database is newer than the build (`db-newer`) or migration failed (`db-migration`).

### Provider connection fails

Recheck the API key in **Settings → Providers**, confirm network access to the provider, and use the provider's key page link shown in Settings. Some providers require billing/quota enabled before model listing succeeds. For custom providers, confirm the base URL implements the OpenAI-compatible API.

### A site does not load in the Browser tab

Some sites prohibit framing or require headers the child webview cannot provide. Use the **Open externally** button. For local previews, ensure the dev server listens on `localhost`/`127.0.0.1`.

### Update check fails or stays quiet

Network/offline check failures are intentionally muted. If an update was downloaded but signature verification fails, About shows a signature error and clears the pending state; check that the release was signed with the embedded public key. Installing updates is blocked while a turn or command is running.

### Default project folder missing

Flux Code and the installer create `Documents\fluxprojects` when missing. If a file exists at that path instead of a folder, Flux Code reports an error rather than overwriting it. Remove or rename the file and restart.

### Build script refuses to run

`build.ps1` requires `node`, `npm.cmd` and `cargo` on `PATH`, a valid `VERSION` (`MAJOR.MINOR`), a real `https` source remote or `FLUX_SOURCE_URL`, and `node_modules` unless `-SkipInstall` is omitted. Run it through:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\build.ps1
```

---

## Contributing

Contributions, bug reports and feature suggestions are welcome.

1. Check the existing [Issues](https://github.com/imbirat/Flux-Code/issues) before opening a new one.
2. For a bug report, include the Windows version, steps to reproduce, expected behavior, actual behavior, and relevant logs or screenshots. Remove API keys and private project content from reports.
3. For code changes, keep changes focused and add or update tests where appropriate (provider adapter fixtures, permission rules, path safety, database migrations, updater/source metadata).
4. Before submitting, run:

   ```powershell
   npm run build
   cargo test --manifest-path src-tauri/Cargo.toml
   powershell -NoProfile -ExecutionPolicy Bypass -File .\build.ps1 -SkipInstall -Unsigned
   ```

5. Describe what changed and call out provider-specific or Windows-specific behavior reviewers should verify. Do not commit private signing keys, API keys, user data from `%APPDATA%\com.flux.code`, or built `release/` artifacts unless the change intentionally updates the published release binaries and checksums.

---

## Security

- Never commit provider API keys, web-search keys, `TAURI_SIGNING_PRIVATE_KEY` or its password. Use Settings for personal keys and repository secrets for CI.
- Report security issues privately to the repository owner rather than opening a public issue with exploit details.
- Permissions gate agent actions, but approved commands run with your Windows account privileges. Treat the permission mode as a guardrail, not an OS sandbox.
- Attachments and pasted content are sent to your selected model provider; do not include secrets you are not willing to share with that provider.

---

## License

Flux Code is released under the [MIT License](LICENSE). Copyright (c) 2026 imbirat.
