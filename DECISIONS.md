# Flux Code — decisions

This file records implementation choices, why they were made, what is
intentionally out of scope for v1, the research sources used for the desktop
UI, and what could not be verified in this environment.

## Platform and stack

- **Tauri 2 with a Rust core and a thin React renderer.** Provider clients, the
  agent loop, tools, permissions, storage, checkpoints, browser and terminal
  control live in Rust. Tauri commands and events are the only bridge; no
  Electron or Node runtime is embedded.
- **WebView2 via Tauri** with a strict CSP and a minimal capability allowlist.
  The only capability (`src-tauri/capabilities/default.json`) targets the
  `main` window. The child browser webview is created from Rust with label
  `flux-browser` and has no capabilities, so pages loaded in it cannot call
  Tauri commands.
- **React 19 + Vite 6 + TypeScript + Tailwind 4** for the interface. Tailwind
  utilities sit alongside the product's design tokens in `src/styles.css`.
- **SQLite (bundled rusqlite)** stores chats, messages, todos, changes,
  checkpoints, provider metadata, settings and terminal history metadata.
  Settings are one JSON blob; chats and messages are normalized tables.
- **Windows Credential Manager** through `keyring` stores provider API keys.
  Entries use service `flux-code` and the provider id as the user name, which
  keyring 3.6 on Windows stores as generic credential target
  `"{provider_id}.flux-code"`. Built-in ids are `groq`, `google`, `anthropic`,
  `openai`, `openrouter` and `nvidia`; custom providers use `custom:<uuid>`.
  Keys never go to SQLite, logs or the frontend, and each key is only sent to
  its own provider endpoint.
- **No analytics, telemetry, cloud sync, accounts or billing.** Everything
  runs locally on the user's machine.

## Identity, folders and storage

- Product name **Flux Code**, binary name **fluxcode**, identifier
  `com.flux.code`. App data lives under `%APPDATA%\com.flux.code` (SQLite DB,
  checkpoints, logs, system prompt), with WebView/app cache data under
  `%LOCALAPPDATA%\com.flux.code`.
- The default workspace is the real Windows Documents known folder plus
  `fluxprojects` (`Documents\fluxprojects`), resolved through
  `dirs::document_dir()` on Windows (Known Folder API, so OneDrive-redirected
  Documents folders work). The installer uses
  `GetKnownFolderPath FOLDERID_Documents` with `$DOCUMENTS` fallback.
- The installer creates `Documents\fluxprojects` only when it is missing and
  never empties or rewrites an existing folder. The app has the same check in
  `AppPaths::init`. When the app itself creates the folder, `Bootstrap`
  reports `documentsProjectCreated` and the UI shows a dismissible one-time
  notice with the created path; on later launches the folder exists so the
  notice is not shown again.
- A chat remembers its folder. A draft has no folder override until the user
  picks one or a build-style request without a folder creates a unique
  kebab-case subfolder under `Documents\fluxprojects` and assigns it to the
  chat. `NULL` chat folder means the default `Documents\fluxprojects` path.
- `FLUX.md` in the chat folder is loaded into the system prompt and indicated
  in the UI. `FLUX.md` is never sent as a user message.
- Database schema changes are versioned with SQLite `PRAGMA user_version`
  (current `SCHEMA_VERSION = 2`). A legacy unversioned database with existing
  tables is treated as v1. Before migrating, a `VACUUM INTO` backup is written
  under `%APPDATA%\com.flux.code\backups\`. Migrations run in a transaction; a
  newer database is rejected with `db-newer`, and a failed migration keeps the
  database file and returns an actionable `db-migration` error. The app does
  not erase or silently recreate the database. If startup cannot open the DB,
  the window opens on an error screen with Retry instead of panicking.

## Visual system and layout

- Dark shell `#000000`–`#0A0A0A`, charcoal panels `#111111`–`#171717`,
  conversation feed `#171819`, off-white text. Light and System themes share
  the same tokens with light values.
- **Blue is the default accent.** Accent choices are Default, Blue, Purple,
  Red and White; the accent drives primary buttons, focus rings, links,
  selection and shimmer. Appearance changes apply instantly and persist.
- The interface follows the supplied reference screenshots for the composer,
  sidebar, conversation feed and settings without copying account, billing,
  cloud, Library/Code Review/Plugins or microphone controls that are outside
  Flux's scope:
  - Composer: a single rounded box (734px max width, 22px radius, `#353637`
    background, `#393a3b` border, soft shadow; white in light theme) anchored
    at the bottom over the `#171819` feed. Placeholder is "Work with Flux".
    The bottom row has a plain `+` attach icon, muted permission and Plan
    controls, then Flux's context meter, the combined model/effort pill and a
    28px circular send button (`#f4f4f2` with a dark arrow in dark theme,
    `#171716` with a white arrow in light, muted `#535558`/`#d5d5d0` while
    disabled, same circle with a small square Stop while generating). Clicking
    the model name opens the model picker; clicking the effort label opens the
    effort popover and hovering it shows a "Select effort · Ctrl+Shift+M" hint
    while no popover is open.
  - Model picker popover: 254px wide, `#2c2d2e` background (white in light),
    16px radius, "Select model" header, search field, provider-grouped rows
    with a check on the active model, and the "Connect a provider" footer.
  - Effort popover: 254px wide, blue current-level title, muted model subtitle
    that switches back to the model picker, and a 24px rounded slider with a
    `#0285ff` fill, stop dots and a 28px white thumb (drag + keyboard/Home/End).
  - Folder menu: the chat title with a chevron in the borderless 48px header
    opens a rounded `#2c2d2e` (white in light) popover with Open folder, the
    default `Documents\fluxprojects` project and recent folders; the active
    folder is checked. Working-folder switching lives here instead of a
    composer context strip.
  - Feed: 734px content column (782px with padding) on `#171819`; user turns
    are right-aligned deep-blue bubbles (`#173e76`, `#dce9fc` in light, 22px
    radius, 13×18px padding) with right-aligned pill attachment chips
    (`#2c2d2e` dark / `#f1f1ee` light) above them. Assistant Markdown uses
    `#e3e4e6` dark / `#262624` light text, borderless inline code chips
    (`#303031` dark / `#efefec` light) and hover-only message metadata.
  - Tool rows are compact, transparent single-line rows (outline icon, label,
    detail, status/counts, chevron) with no extra "Done" chrome; expanded
    non-file cards use a `#1b1c1e` surface with a `#2a2b2c` border. File
    writes/edits collapse to a plain "Created file"/"Edited file" row above a
    bordered `#222324` card (basename, green `+N`, red `-M`, Copy) and a
    diff capped at 380px height / 80k chars / 2500 lines. Created-file diffs
    use a full `#1f3124` green surface with `#132017` gutter and `#40c977`
    left bar; edits mix `#1f3124` additions and `#3a2024` deletions with
    line numbers and highlight.js colors (`#f67576` keywords, `#6dcbf4`
    titles, `#85df7b` strings, `#f66041` numbers, `#a36076` meta, muted
    italic comments), with light-theme GitHub-style equivalents.
  - Sidebar: 264px (60px rail), `#1b1c1f` surface, `#2b2e35` active pill.
    **Projects** groups distinct non-default chat folders with their chats
    nested underneath; **Recents** lists default-folder chats. Hover
    rename/export/delete, search, Settings footer and collapse stay.
  - Settings: full-screen view with a 260px `#181c23` rail ("Back to app" at
    top, pill search, sentence-case group headings, 30px nav rows selected in
    `#2a2e35`) beside a `#171819` main surface with a centered 764px column,
    28px title, 13px muted subtitle and hairline-separated rows. Accent and
    theme controls use quiet inline controls; destructive settings actions are
    outline danger buttons. Native window decorations are kept, so no custom
    titlebar or account/profile chrome is added.
- The logo is the supplied approved `flux-code-logo.svg` (512×512 dark rounded
  square with a blue-gradient F). `src/components/Brand.tsx` renders the same
  mark in the UI and `src-tauri/icons/app-icon.svg` is a copy of the approved
  source. Windows `.ico`, PNG sizes, installer icon, header bitmap (150×57) and
  sidebar bitmap (164×314) are generated from that mark.
- The sidebar collapses to an icon rail and remembers its state. It contains
  the logo, New chat, **Projects** (distinct non-default working folders with
  their chats nested underneath), **Recents** (default-folder chats, newest
  first), and Settings pinned at the bottom. Chat hover actions rename, export
  and delete; sidebar search filters chats locally. No Library, Code Review,
  Plugins, account or billing rows are shown. Settings opens full-screen with
  a persistent left rail, local search over visible names/descriptions with a
  no-results state, selected-row highlight, and sections General, Appearance,
  Language, Chats, Providers, Privacy & data and About.
- The right panel has Todo, Browser, Changes and Terminal tabs and remembers
  the active tab. Todo opens automatically the first time the agent creates a
  todo list for a chat.

## Conversation feed, markdown and composer

- Assistant paragraphs and tool rows stay in chronological order. Tool rows
  are compact transparent single-line rows; running, error and cancelled
  states stay visible while successful rows omit extra "Done" chrome.
  Expanding a non-file row shows arguments, output and duration inside a
  bordered card. `write_file` and `edit_file` results with a diff or change
  counts render as "Created file"/"Edited file" rows and a bordered card with
  basename, +/- counts, Copy and a syntax-highlighted unified diff (hunks,
  line numbers, 80k-char/2500-line cap); cards auto-open when their diff
  arrives unless the user toggled them. Errors remain visible when collapsed.
- Provider reasoning content is never shown, forwarded or persisted as a
  trace. Providers emit only reasoning timing, and the agent turns that into a
  status event (`reasoningMs` metadata) so the UI can show shimmer/status
  without exposing hidden chain-of-thought.
- Markdown supports CommonMark + GFM, KaTeX, Mermaid and sanitized HTML (no
  scripts), with code block language labels and Copy. Streaming updates without
  reloading the full chat; "Jump to latest" appears when scrolled up. Stream
  statuses use restrained shimmer only, disabled under reduced motion.
- User turns are right-aligned blue bubbles with pill attachment chips above
  them; metadata (time, Copy, Restore files) stays hidden until hover. The chat
  title menu switches the working folder (native folder picker, recent folders,
  default `Documents\fluxprojects`). Placeholder is "Work with Flux".
  File/image attachments are offered only when the selected model supports
  them. Enter sends, Shift+Enter inserts a newline, and Stop is available while
  generating.
- Model picker is searchable and grouped by provider; when no models exist it
  offers "Connect a provider" and opens Settings on Providers. The model name
  opens the picker and the effort label opens the effort popover; `Ctrl+Shift+M`
  opens the effort popover and falls back to the model picker for models
  without effort levels. The effort control only offers supported levels;
  unsupported models show fixed Low and send no effort parameter. Supported
  models default to Medium and remember their per-model choice.

## Providers, models and effort

- Providers: Groq, Google Gemini (native API), Anthropic (native Messages API),
  OpenAI (Chat Completions by default, Responses API for models that require
  it), OpenRouter, NVIDIA and Custom OpenAI-compatible endpoints. Custom
  providers require a base URL, appear above the Custom add row, are editable
  and removable, and support manual model IDs.
- Adding a key validates it with a real provider model-list call before
  accepting it. Connected providers show Connected and Select models. The
  Select models modal supports search, live fetch, cached fallback with
  refresh, manual add and a per-model reasoning-effort toggle (off by default
  for unknown/custom models). Helper links open the system browser.
- Effort detection order: live/cached metadata → `model_capabilities.json` and
  name patterns → manual per-model toggle. Levels map to native parameters:
  OpenAI `reasoning_effort`, Anthropic thinking budget, Gemini
  `thinkingConfig`, including minimal/none where the provider supports them.
- The OpenAI-compatible adapter supports SSE text, tool calls, finish events,
  usage, errors, partial JSON tool arguments, unexpected model-list fields and
  UTF-8 chunk boundaries. Anthropic and Gemini adapters have their own
  recorded non-secret fixtures under `src-tauri/src/providers/fixtures/` and
  tests for streamed text, tools, errors, usage/no-usage and effort mapping.
  Each adapter is independently testable.
- OpenRouter requests send `X-Title: Flux Code` and the resolved configured
  source repository URL as `HTTP-Referer`; no placeholder repository URL is
  shipped.
- `web_search` is optional and only exposed when a search-provider key is
  configured in the app: Settings → Providers → Web search has rows for Brave
  Search and Tavily, validates the pasted key with a one-result lookup, and
  stores it in Windows Credential Manager under `search:brave` / `search:tavily`
  (never in SQLite or the frontend). Environment variables
  (`FLUX_BRAVE_SEARCH_KEY`, `BRAVE_API_KEY`, `TAVILY_API_KEY`) remain a
  development fallback when no vault key is saved. `web_fetch` and `web_search`
  both require approval in Ask mode.

## Tools, permissions and safety

- Tools: `read_file`, `list_dir`, `search`, `write_file`, `edit_file`,
  `create_dir`, `move_path`, `delete_path`, `run_command`, `todo_write`,
  `ask_user`, `browser_open`, `web_fetch` and optional `web_search`.
  `ask_user` accepts one or more questions, each with 2–4 single- or
  multi-select options plus a free-text Other, and returns answers to the
  agent.
- `run_command` runs PowerShell, streams stdout/stderr to the Terminal tab and
  feed, supports timeout, cancels the whole process tree with `taskkill /T /F`
  on Windows, and tracks background processes. Output is redacted for
  credentials and truncated/tail-trimmed for storage and display.
- Paths are canonicalized and confined to the chat folder. `..` traversal and
  symlink/junction escapes are rejected as `invalid-path`; explicit outside
  paths still go through permission gating where a tool supports them.
- Permission modes:
  - **Ask for permissions** (default): reads inside the working folder are
    automatic. Commands, writes, edits, creates, moves, deletes, outside-folder
    access, browser/web tools and other side effects show an inline approval
    card with Allow once / Allow for this chat / Deny and an optional reason.
    Chat-scoped approvals are persisted per chat. A denial passes the model a
    reason only when the user supplied one; no generic reason is invented.
  - **Approve for me**: same sandbox and manual approval for high-risk work.
    Only lower-risk `write_file`, `edit_file` and `create_dir` inside the
    canonical project root, non-catastrophic and not touching sensitive paths
    (credential/key files, `.env*`, `.ssh`, etc.) are auto-approved. Commands,
    moves, deletes, outside reads, browser/web tools, installs, credential
    access and destructive operations still require manual approval.
  - **Full access**: no routine prompts. Catastrophic operations (for example
    disk format/partition commands, system-wide recursive deletes, drive-root
    or profile deletes, shutdown/restart) still emit a separate confirmation
    Permission event; chat-scoped "allow for chat" never applies to
    catastrophic actions.
- Switching to Full access requires a one-time confirmation dialog and keeps a
  persistent visible badge. The command palette's `permissions` action only
  cycles Ask ↔ Approve for me; Full access must go through the composer
  confirmation.
- Plan mode is read-only for the workspace: only read/list/search, `ask_user`
  and `todo_write` (plus plan output) are allowed; writes, commands, browser
  and web tools are blocked. Plan cards offer Approve and build / Revise;
  Approve turns plan mode off and queues one build turn.
- Checkpoints snapshot files a turn is about to touch under the app data
  folder before mutation, keyed by chat and turn. Restore puts files back and
  deletes files created by the turn, without requiring git. Reject in the
  Changes tab restores that file from its turn checkpoint.
- Additional features: `@file` fuzzy mentions (`.gitignore`-aware), slash
  commands `/new /model /clear /compact /plan /init /settings`, context meter
  with automatic compaction around 80% and `/compact`, export chat as Markdown,
  Ctrl+K command palette, and drag/drop images to vision-capable models only.

## Right panel, browser and terminal

- Browser tab is a real Tauri child webview (not an iframe) with address bar,
  back, forward, reload, open external and loading indicator. It accepts HTTPS,
  localhost and local HTML files. Agent `browser_open` can navigate it. A
  localhost URL discovered in command output opens the Browser tab
  automatically and reloads on confirmed project changes. The child webview
  is positioned over the browser content area and hidden when another tab,
  Settings, the palette or a modal covers it; its `flux-browser` label is not in
  the capability allowlist.
- Terminal tab shows live output, one session per command/background process,
  Stop for the process tree, and a prompt for user commands through the same
  Rust terminal service. Background sessions remain tracked; running
  processes are terminated on app exit.

## Languages and settings

- Locales are flat JSON under `src/locales`: `en-US`, `pt-BR` and `es-ES`.
  Settings offer Default, English (US), Português (Brasil) and Español (España)
  and apply instantly with no restart. All UI labels live in locale files,
  missing keys fall back to English, and missing-key warnings are dev-only.
  Locale key parity is enforced by checking the three files (575 keys).
- Settings writes are atomic/validated in Rust; backend-managed fields
  (window/panel/browser state, last chat) are preserved when the frontend saves
  a settings patch.
- Chats → Delete all chats asks for confirmation, warns that project files are
  not deleted, asks again if a chat is active/running, and keeps provider
  credentials. Copy diagnostics contains only version, commit, OS and WebView2.

## Updates and releases

- Version is `MAJOR.MINOR.BUILD`: `VERSION` stores `MAJOR.MINOR` (currently
  `0.1`), and BUILD is `git rev-list --count HEAD` (the committed prebuilt
  binaries use build 8, giving `0.1.8`; later builds derive BUILD from the
  commit count). `build.ps1` stamps the resolved version into
  `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and the
  Rust build env, plus `FLUX_COMMIT` and `FLUX_BUILD_DATE`.
- The actual configured Git remote is
  `https://github.com/imbirat/Flux-Code.git` (normalized to
  `https://github.com/imbirat/Flux-Code`). `build.ps1` resolves the source URL
  from `FLUX_SOURCE_URL` or the checkout's `origin` remote and refuses to
  continue with a placeholder `OWNER/REPO` URL. `src-tauri/build.rs` does the
  same at compile time (env → git origin → the real configured repository as
  archive fallback). About shows that repository link and the updater endpoint
  is `https://github.com/imbirat/Flux-Code/releases/latest/download/latest.json`.
- `build.ps1` builds the app and NSIS installer without launching either, then
  writes the fixed lower-case release contract:
  - `release/fluxcode.exe`
  - `release/fluxinstaller.exe`
  - `release/fluxinstaller.exe.sig` (signed builds only)
  - `release/latest.json` (signed builds only, URL `.../fluxinstaller.exe`)
  - `release/SHA256SUMS.txt`
  It verifies both executables exist, start with `MZ`, report ProductName
  `Flux Code` and have the expected FileVersion. It does not use `dist/` as a
  release contract; `dist/` remains frontend build output only.
- Signed builds come from `TAURI_SIGNING_PRIVATE_KEY` and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in the environment (CI secrets only;
  no private key is stored in the repo). Local builds without the key are
  intentionally usable: `-Unsigned` (or any build without the key) disables
  updater artifacts and leaves no stale signature/manifest behind. The public
  updater key stays embedded in `tauri.conf.json`.
- GitHub Actions on push to `main` (or manual dispatch) checks the origin
  remote matches `FLUX_SOURCE_URL`, refuses to publish if either signing secret
  is missing, builds with `FLUX_VERSION=vMAJOR.MINOR.BUILD`, verifies the new
  release assets and metadata, rejects obsolete `Flux.exe`/`Installer.exe`
  names, creates tag `vMAJOR.MINOR.BUILD`, writes release notes and publishes
  only the new assets. Commits containing `[skip release]` skip automatic
  publication.
- Update checks run at launch, every 6 hours and from **Check for updates**;
  versions compare numerically. With auto-update on (default), an available
  update is downloaded and signature-verified in the background and noted in
  localStorage (`flux.pendingUpdate`, `flux.lastReleaseNotes`). On the next
  launch, if auto-update is on and no agent turn or command is active, the
  app downloads/verifies and installs the pending update (Windows launches the
  installer and exits). Otherwise the UI notifies and offers **Update now**,
  which downloads if needed and installs only after checking
  `has_active_work`. Turns and running commands are never interrupted.
- Signature failures are classified and shown clearly with pending state
  cleared; offline/network check failures stay quiet (muted status, no toast).
  The Tauri updater plugin verifies the minisign signature against the embedded
  public key before installing. The Settings sidebar shows an update dot while
  an update is available/downloading/ready/installing. About shows the Updates
  block first, then logo/name/version/commit/build date/source link/release
  notes and Copy diagnostics.

## Installer

- NSIS per-user install (`currentUser`, no admin prompt) into
  `%LOCALAPPDATA%\Programs\Flux Code`. Start menu folder and shortcut are
  **Flux Code**; the finish page offers "Launch Flux Code" and an optional
  desktop shortcut; a normal uninstaller is registered under Apps & features.
  Tauri's WebView2 bootstrapper is silent and only runs when WebView2 is
  missing (minimum `110.0.1531.0`).
- `src-tauri/installer/installer.nsi` is a pinned copy of the Tauri CLI 2.13.1
  template. Changes are documented in its header: default install path
  `Programs\Flux Code`, legacy `Programs\Flux` install paths are not restored
  on upgrade (the new default is used without running any old uninstaller),
  uninstall confirm text explains the full scope of data removal, and the
  opt-in checkbox is labeled "Also remove my data".
- Uninstall removes the app and its shortcuts/registry entry. By default it
  keeps `%APPDATA%\com.flux.code` (SQLite chats, settings, checkpoints, logs,
  system prompt), `%LOCALAPPDATA%\com.flux.code` caches, Windows Credential
  Manager provider keys and `Documents\fluxprojects`. If the user ticks "Also
  remove my data" (or passes `/DELETEAPPDATA`, never during an `/UPDATE`), the
  Tauri uninstaller removes `%APPDATA%\com.flux.code` and
  `%LOCALAPPDATA%\com.flux.code` (local chats, settings, checkpoints, logs and
  app caches). Provider keys and Documents project files are still kept. The
  uninstall confirmation page states this scope explicitly.
- `src-tauri/installer/hooks.nsh` sets the finish-page run label to
  "Launch Flux Code" and, post-install, resolves the real Documents known
  folder (`GetKnownFolderPath` for `FDD39AD0-238F-46AF-ADB4-6C85480369C7`,
  fallback `$DOCUMENTS`) and calls `CreateDirectory` for `fluxprojects`, which
  is a no-op when the folder already exists and never deletes contents.
- Installer artwork (`header.bmp`, `sidebar.bmp`) is generated by
  `src-tauri/installer/make-assets.ps1` from the approved logo's generated
  `src-tauri/icons/icon.png`, matching the approved dark/blue identity.
- Legacy release outputs `dist/Flux.exe`, `dist/Installer.exe`,
  `dist/Installer.exe.sig`, `dist/latest.json` and `dist/SHA256SUMS.txt` were
  retired; only frontend outputs remain in `dist/`. Installed user data,
  chats, keys, settings and `Documents\fluxprojects` were not removed. The old
  uninstaller was not run.

## UI research sources (accessed 2026-12-20)

Official Codex desktop documentation was reviewed only for interaction
patterns and information architecture; no Codex branding, logos, copy,
account, billing or cloud features were copied.

- https://learn.chatgpt.com/docs/windows/windows-app — Windows app surface,
  sidebar/chat/navigation conventions and desktop behavior.
- https://learn.chatgpt.com/docs/changelog — current desktop capabilities and
  recent UI changes.
- https://learn.chatgpt.com/docs/models?surface=app — model picker grouping,
  capability display and effort controls.
- https://learn.chatgpt.com/docs/permission-modes — permission selector labels,
  explanations, approval cards and mode behavior.
- https://learn.chatgpt.com/docs/app/commands — slash commands, keyboard
  shortcuts and composer interactions.

## Verification status and intentionally unverified items

- `cargo test --manifest-path src-tauri/Cargo.toml`: 42 passed, 0 failed
  (SSE/provider fixture parsers, effort mapping/detection, permission rules,
  path traversal/symlink/junction safety, Documents project folder creation,
  database migration/backup/failure behavior, source/updater URL metadata,
  and optional web-search provider registry/vault namespacing).
- `tsc --noEmit` and `npm.cmd run build` pass; the production frontend builds
  into `dist/` (frontend assets only: `index.html`, `browser-empty.html` and
  `assets/`).
- The restyled composer, sidebar, chat feed, file-change cards, folder menu,
  model picker, effort slider and settings screens were rendered in headless
  Edge against a temporary mock of the Tauri IPC bridge (kept outside the
  repository, no production code changed for it) with several project folders
  and file diffs, in dark/light themes and en-US/pt-BR, and inspected against
  the reference screenshots. Computed geometry and colors confirmed the 734px
  composer box with 22px radius, 28px send button (`#f4f4f2` dark / `#171716`
  light, muted `#535558` / `#d5d5d0` disabled), muted permission/Plan text
  with white model name, 254px popovers, 48px borderless header, 264px sidebar
  with `#1b1c1f` surface / `#2b2e35` active pill, `#173e76` user bubble
  (`#dce9fc` light) with 22px radius, `#1f3124` created-file diff surface with
  `#132017` gutter and `#40c977` bar, 380px diff scroll cap, 24px slider track
  with 28px thumb, 260px settings rail, `#171819` settings surface, `#2a2e35`
  selected nav row and hairline-separated settings rows. Interaction checks
  covered clicking the model name (opens the model picker), the effort label
  (opens the effort popover plus hover hint), `Ctrl+Shift+M` (effort popover,
  and model-picker fallback for a fixed-effort model), and the chat title
  folder menu. Real Tauri event/IPC behavior and native WebView2 font
  rasterization still need a desktop smoke test on a machine with a display.
- `build.ps1 -SkipInstall -Unsigned` (run via `powershell -ExecutionPolicy
  Bypass`) produced `release/fluxcode.exe` (11,788,288 bytes) and
  `release/fluxinstaller.exe` (5,917,545 bytes) for `0.1.8`, plus
  `release/SHA256SUMS.txt`. Both are Windows executables (MZ header) with
  ProductName `Flux Code`, FileDescription `Flux Code` and FileVersion
  `0.1.8`; unsigned mode intentionally produced no `.sig`/`latest.json`.
  The `0.1.7` build earlier in this session produced 11,780,096 / 5,906,833
  bytes with the same metadata. Signed release builds and CI publication were
  not run because the repository has no real signing secrets available in this
  environment.
- Installer behavior was verified in isolated local tests (on the `0.1.7`
  build with identical installer sources; the `0.1.8` installer was rebuilt
  from the same NSIS definition and passed build-time metadata verification)
  without running the old installer/uninstaller or deleting real user data:
  - Fresh silent install with `/D=<temp dir>`: exit 0, installed `fluxcode.exe`
    and `uninstall.exe`, no legacy `Flux.exe`, registered uninstaller metadata
    (DisplayName/Publisher Flux Code, version 0.1.7, MainBinaryName
    `fluxcode.exe`), created Start menu `Flux Code` and desktop shortcuts
    targeting the installed app, and created empty `Documents\fluxprojects`
    via the known-folder hook.
  - Reinstall over the temp install preserved an existing marker file under
    `Documents\fluxprojects`.
  - Default silent uninstall removed the temp app folder, registry key and
    shortcuts while leaving `Documents\fluxprojects`, the existing
    `%APPDATA%\com.flux.code` tree (hash snapshot) and credential-manager
    targets unchanged.
  - Simulated older installed version (0.1.0 uninstall registry entry and
    `Programs\Flux` folder with legacy `Flux.exe`; no old installer or old
    uninstaller executed): the new installer installed to the default
    `%LOCALAPPDATA%\Programs\Flux Code`, updated registry metadata, left the
    legacy folder untouched, and preserved `Documents\fluxprojects`,
    `%APPDATA%\com.flux.code` and credential targets. Default uninstall after
    the upgrade removed the new install/shortcuts/registry key and kept all
    user data; test-only artifacts were cleaned up afterwards.
  - Generated NSIS script (`src-tauri/target/release/nsis/x64/installer.nsi`)
    was checked to contain the uninstall scope text, "Also remove my data"
    label override and "Launch Flux Code" finish-page define.
- The opt-in "Also remove my data" deletion path was inspected statically
  (Tauri uninstaller condition `$DeleteAppDataCheckboxState = 1` and
  `$UpdateMode <> 1`, deleting `$APPDATA\com.flux.code` and
  `$LOCALAPPDATA\com.flux.code`) but not executed against the real user
  profile, because doing so would delete the existing user's data. Provider
  keys in Windows Credential Manager and `Documents\fluxprojects` are outside
  that deletion scope and are stated as kept in the confirmation text.
- Not exercised end-to-end in this environment: live provider key validation
  and chat streaming (no API keys), the real child webview and localhost
  auto-open/reload behavior, signed update download/install and tampered
  update rejection against a real release feed, live WebView2 bootstrapper
  download (WebView2 is present; only the detection path applies here), and
  GitHub Actions release publishing. Those paths are implemented and
  unit-tested where possible, but need real keys/a real signed release to
  confirm live.
