# Flux Code — decisions

The build prompt leaves some implementation choices open. This file records the
choices made here, why they were made, and what is intentionally not in v1.

## Platform and stack

- **Tauri 2 with a Rust core and a thin React renderer.** Provider clients, the
  agent loop, tools, permissions, storage, checkpoints, terminal and browser
  control all live in Rust. The renderer only displays state and forwards user
  intent through commands. No API keys are ever sent to the renderer.
- **WebView2 via Tauri** instead of Electron. This keeps the installer small and
  uses the WebView2 runtime already present on current Windows systems.
- **React 19 + Vite 6 + TypeScript + Tailwind 4** for the interface. Tailwind is
  used for utilities while the product's visual language lives in CSS tokens in
  `src/styles.css`.
- **SQLite (bundled rusqlite)** stores chats, messages, todos, changes,
  checkpoints, provider metadata, settings and terminal history metadata.
  Settings are one JSON blob; chats and messages are normalized tables.
- **Windows Credential Manager** through `keyring` stores provider API keys with
  the service name `flux-code` and the provider id as the user name.

## Identity and files

- Product name **Flux Code**, binary name **Flux**, identifier `com.flux.code`.
  The installer is built from the NSIS target and copied to `dist/Installer.exe`.
- The default workspace is the Windows Documents known folder plus `Project`.
  The path is resolved through the Shell known-folder API so OneDrive-redirected
  Documents folders work. The installer creates the folder empty; the app also
  creates it on first launch if it is missing.
- A chat's `folder` column stays `NULL` until the user explicitly picks a folder
  or the first build-like request creates a kebab-case subfolder. `NULL` means
  "use the default Documents/Project folder" so moving the default folder does
  not leave chats pointing at a stale path.
- `FLUX.md` lives in the chat folder. The app reads it for the system prompt and
  exposes an editor from the chat header. `FLUX.md` is never sent to a provider
  as a user message.

## UI and themes

- The signature palette is near-black (`#000000` through `#0A0A0A`) with panels
  from `#111111` to `#171717`, off-white text and 1px borders. Primary buttons
  are always white with black text, independent of the chosen accent.
- Accents (Default, Blue, Purple, Red, White) drive focus rings, links, selection
  and the thinking/tool shimmer. They do not tint primary button fills, charts
  or the logo.
- Theme `System` follows `prefers-color-scheme` and listens for changes while the
  app is open. Dark is the default when no preference is available.
- One icon set: lucide. The logo is a flat geometric mark (corner brackets and a
  diagonal beam) in `src-tauri/icons/app-icon.svg`; the `.ico` and PNG set are
  generated from it.
- Motion is restrained. The only continuous animation is the status shimmer and
  the spinner; both are disabled or reduced under `prefers-reduced-motion`.

## Providers and models

- Providers: Groq, Google Gemini, Anthropic, OpenAI, OpenRouter, NVIDIA and
  custom OpenAI-compatible endpoints. Provider keys are validated by a real
  model-list request before they are accepted.
- OpenAI uses the **Chat Completions API**, not the Responses API. Chat
  Completions is available across the OpenAI-compatible providers Flux supports
  and keeps one adapter for OpenAI, OpenRouter, Groq, NVIDIA and custom
  endpoints. The adapter still maps tools, vision and reasoning effort.
- Anthropic uses the Messages API; Google uses the Gemini `generateContent` API.
  SSE parsing is shared where the wire format allows it.
- Custom providers are stored with ids of the form `custom:<uuid>` and may have
  an empty API key for local OpenAI-compatible servers. Saving a custom provider
  succeeds even if its model list cannot be fetched; the key and base URL are
  preserved, and the UI explains that no models are cached yet.
- Model capability rules live in `model_capabilities.json` and are merged with
  live model-list metadata. Effort levels are only offered for models that
  advertise or match a reasoning-capable rule.
- `enabled_models` in settings controls which cached models appear in the
  composer. A provider with no entry means all of its cached models are enabled.
  When a provider is connected for the first time, models are preselected only
  when the user has not already made an explicit selection.

## Chats, streaming and context

- A new composer draft has no database row until the first send (or until the
  user opens something that needs a real chat, such as the right panel or the
  `FLUX.md` editor). This avoids empty chats in the sidebar.
- A turn is persisted before the first token. The renderer never reloads the
  full chat while a turn is streaming; it applies agent events to a local session
  and refreshes once `done` arrives. This keeps streaming flicker-free and avoids
  duplicate pending messages.
- The agent emits one terminal `done` event even after a plan or an error. The
  frontend uses that event to clear its session and refresh persisted messages.
- Compaction triggers automatically above 80% of the model's context window and
  can be invoked with `/compact`. It keeps the last four messages and stores a
  summary with a `through_message_id` boundary. The UI keeps the full visible
  history; only provider history uses summary plus messages after the boundary.
  A persisted compaction marker is not shown as a synthetic message because the
  backend detail response intentionally excludes summaries from the message list.
- Provider history converts tool calls and results back into each provider's
  format. Images are passed only to models marked as vision-capable; text
  attachments are inlined with a size limit.

## Tools, permissions and checkpoints

- Tool set: `read_file`, `list_dir`, `search`, `write_file`, `edit_file`,
  `create_dir`, `move_path`, `delete_path`, `run_command`, `todo_write`,
  `ask_user`, `browser_open`, `web_fetch`.
- All file paths are resolved inside the chat folder. `..`, absolute paths
  outside the workspace, symlink escapes, and drive changes are rejected.
- `run_command` runs through `cmd.exe /C` on Windows, captures stdout/stderr into
  the Terminal tab, and is cancelled as a process tree with `taskkill /T /F`.
- Permission modes are **Ask** and **Full**. Ask pauses before writes, deletes,
  commands and web access; reads are allowed. A permission decision can be
  remembered for the chat, stored per chat in `chat_permissions`.
- Checkpoints are captured before a turn mutates files. Restoring a turn writes
  every recorded file back to its earlier content and deletes files that the turn
  created, except when restoring would delete a directory outside the workspace
  or a file that no longer exists. Restore refuses while a turn is running.
- Plan mode never writes a file before approval. `approve_plan` turns plan mode
  off and converts the plan to todos; the renderer then sends one build turn. If
  the user approves while the plan turn is still finishing, the build turn is
  queued until `done` so the backend's active-turn guard cannot reject it.
- **Revise** keeps plan mode on and focuses the composer. Only the most recent
  plan card in a chat that is still in plan mode is interactive; older plan cards
  are read-only.

## Right panel

- The right panel has Todo, Browser, Changes and Terminal tabs. It is available
  only with a real chat; opening it from a draft creates the chat first, so every
  control is functional immediately.
- The Browser tab is a real Tauri child webview, not an iframe. It has an address
  bar, back, forward, reload, open-in-system-browser and a loading indicator. It
  accepts HTTPS, localhost and local HTML files.
- The child webview paints above the main DOM. It is hidden whenever another
  panel tab is active, Settings or the command palette is open, a modal is open,
  or the window is not showing. Its bounds follow the browser content element.
- The agent can open a URL with `browser_open`. Localhost URLs printed by a
  command open the Browser tab automatically. While a localhost page is active,
  `file-changed` events reload it after a short debounce so a dev server refresh
  does not race a half-written file.
- Changes shows one row per file with additions/deletions. Clicking a row opens
  the diff. Accept marks the change accepted. Reject restores that file from the
  turn checkpoint and marks the change reverted; it refuses while a turn is
  running.

## Terminal

- The Terminal tab runs commands through the same backend terminal service as
  the agent, so output is shared and both sides can stop a process tree.
- Sessions are polled every four seconds so the tab also picks up commands the
  agent started while the tab was closed. Output is buffered in SQLite and can be
  cleared without deleting the session record.

## Languages

- Locales are `en-US`, `pt-BR` and `es-ES`, stored as flat JSON. Language changes
  re-render instantly from settings; no restart is needed. Provider model replies
  are never translated.
- The custom dropdown is a listbox with keyboard navigation rather than a native
  `<select>`, so it matches the rest of the interface.

## Updates and releases

- App version is `MAJOR.MINOR.BUILD`. `VERSION` contains the hand-bumped
  `MAJOR.MINOR`; the build number is the commit count on `main` (or the
  `FLUX_BUILD_NUMBER`/`FLUX_VERSION` environment overrides in CI).
- `build.ps1` stamps the version and build metadata into `package.json`,
  `Cargo.toml`, `tauri.conf.json`, and the Rust `option_env!` values, then runs
  the Tauri build. It copies the executable and the NSIS installer into `dist`.
- `FLUX_SOURCE_URL` drives both the `option_env!` metadata and, through
  `build.ps1`, the updater endpoint written into `tauri.conf.json` for the build.
  Local builds keep the placeholder `OWNER/REPO`, so `updates_url()` returns
  `None` and the About tab says updates are not configured instead of failing
  silently.
- Signed updater artifacts require a Tauri signing key. `build.ps1` uses
  `TAURI_SIGNING_PRIVATE_KEY` (and its password) from the environment, or a local
  ignored `.secrets/updater.key` for development. Without a key it builds the app
  and installer unsigned instead of failing.
- The public key in `tauri.conf.json` belongs to the keypair in `.secrets/`
  (ignored). The release workflow must receive that same private key and password
  as repository secrets; a different key would make every update fail signature
  verification.
- `latest.json` is generated next to the installer when a signature exists. The
  GitHub workflow publishes `Flux.exe`, `Installer.exe`, `Installer.exe.sig` and
  `latest.json` on every release.
- Update checks run at launch, every six hours, and from **Check for updates**.
  With automatic updates on, the update downloads in the background, verifies
  the signature and shows **Restart and install**. Flux does not restart while an
  agent turn is running; the user can stop the turn first. With automatic updates
  off, Flux only reports the version and offers **Update now**.
- The release workflow sets `FLUX_SOURCE_URL` to the repository so each build
  points at its own release feed. The app never contains a GitHub token.

## Installer

- NSIS per-user install (`currentUser`), no admin prompt, into
  `%LOCALAPPDATA%\Programs\Flux`. Start menu folder `Flux`. The finish page offers
  **Launch Flux** and an optional desktop shortcut; the uninstaller is registered
  in Apps & features.
- Tauri's default current-user path is `%LOCALAPPDATA%\<product>`. To match the
  requested `Programs\Flux` location, `src-tauri/installer/installer.nsi` is a
  pinned copy of the Tauri CLI 2.13.1 template with only that default path
  changed. Upgrade notes are in the file header.
- The uninstall confirmation page shows Tauri's **Delete app data** checkbox.
  Chats and settings stay on disk unless it is ticked. `Documents\Project` is
  never removed by the uninstaller.
- The installer hook creates `Documents\Project` if it does not exist and leaves
  an existing folder untouched.
- WebView2 uses Tauri's downloaded bootstrapper with silent install, so a machine
  without the runtime can still install Flux.
- Installer artwork is generated from the same geometric mark with
  `src-tauri/installer/make-assets.ps1`. The header and sidebar are flat
  black/white, not gradients.

## Out of scope for v1

- Accounts, cloud sync, plugins and MCP are intentionally absent.
- There is no web-search-provider tool. The agent can fetch a known URL with
  `web_fetch`; it cannot run a search engine query through a provider API.
- No live provider key was available while building, so provider chat, live
  model-list validation, the real child webview, and a signed auto-update were
  not exercised end to end. The code compiles and the local UI/build were
  smoke-tested; those integrations need a key and a real GitHub release to
  verify.
