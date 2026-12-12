# Flux Code

**A local-first AI coding agent for Windows.**

Flux Code is a native desktop application that pairs a React and TypeScript interface with a Rust backend powered by Tauri 2. It lets you work with an AI coding agent that can inspect a project, plan work, modify files, execute PowerShell commands, manage long-running processes such as development servers, and ask questions when it needs input.

Flux Code is **local-first, not offline-only**: project files and application data are handled on your computer, while prompts and the relevant context needed by the agent are sent to the model provider you configure.

- **Repository:** <https://github.com/imbirat/Flux-Code>
- **Platform:** Windows 10 and Windows 11
- **Application framework:** Tauri 2
- **Frontend:** React 18, TypeScript, and Vite
- **Backend:** Rust

## Contents

- [Features](#features)
- [Supported AI providers](#supported-ai-providers)
- [How Flux Code works](#how-flux-code-works)
- [Permissions and safety](#permissions-and-safety)
- [Workspaces and file access](#workspaces-and-file-access)
- [Getting started](#getting-started)
- [Build from source](#build-from-source)
- [Development commands](#development-commands)
- [Data storage and privacy](#data-storage-and-privacy)
- [Known limitations](#known-limitations)
- [Troubleshooting](#troubleshooting)
- [Project structure](#project-structure)
- [Technology stack](#technology-stack)
- [Contributing](#contributing)
- [License](#license)

## Features

### AI coding agent

Flux Code is more than a chat interface. The agent can use tools to work with files and processes in the selected workspace.

| Capability | What it does |
| --- | --- |
| Inspect files | List directories and read text files. |
| Create and edit files | Create files, replace exact text in existing files, and create folders. |
| Organize files | Rename or move files and folders, and delete files. |
| Search a project | Search file contents using plain text or regular expressions, with optional case sensitivity. |
| Run commands | Execute PowerShell commands in the workspace and return their output and exit code. |
| Manage processes | Start long-running processes, such as development servers, and list or stop processes started by the conversation. |
| Plan work | Maintain a task to-do list as work progresses. |
| Ask for input | Present structured questions when a choice or clarification is needed. |

The agent can combine these capabilities to inspect a project, propose a plan, make changes, run checks, and report the results.

### Multiple AI providers

Flux Code includes built-in support for:

- [Groq](https://console.groq.com/keys)
- [Google Gemini](https://aistudio.google.com/apikey)
- [Anthropic](https://console.anthropic.com/settings/keys)
- [OpenAI](https://platform.openai.com/api-keys)
- [OpenRouter](https://openrouter.ai/settings/keys)
- [NVIDIA](https://build.nvidia.com/)

A **Custom** provider option is also available for compatible endpoints using OpenAI-compatible, Anthropic, or Gemini request formats. Custom provider configuration supports custom headers.

Model availability is retrieved from provider APIs. For a Custom provider, model IDs may need to be added manually after the connection has been tested. Model availability and capabilities depend on the provider and the selected model.

### Streaming chat and rich responses

The chat interface supports:

- Streaming assistant responses.
- Markdown and GitHub Flavored Markdown tables.
- Syntax-highlighted code blocks, including PowerShell.
- Mathematical notation rendered with KaTeX.
- Collapsible reasoning sections when the provider/model supplies reasoning content.
- Image attachments for supported provider formats.

Image input is supported for OpenAI-compatible, Anthropic, and Gemini providers. Other provider formats receive the text portion of an attachment rather than its image content.

### Model reasoning controls

A reasoning-effort selector is shown only when the selected model is recognized as supporting effort control. The available choices depend on the provider and model. If a provider rejects an effort parameter, Flux Code can retry without that parameter where supported by its fallback logic.

### Workspace panels

The application includes a right-side workspace area with:

- **Preview** — view a local development server in an embedded frame.
- **Browser** — open web content in the application.
- **To-do** — follow the agent's task list.
- **Files** — browse the workspace tree and view files.

The Preview panel is intended for local development servers. Some sites prevent embedding through browser security headers; see [Known limitations](#known-limitations).

### Personalization and accessibility

- Dark, light, and system appearance modes.
- Five accent color choices.
- Reduced-motion preference.
- Interface localization for English (US), Portuguese (Brazil), and Spanish.

## Supported AI providers

Flux Code uses provider adapters for three API formats:

| API format | Built-in providers |
| --- | --- |
| OpenAI-compatible | OpenAI, Groq, OpenRouter, NVIDIA |
| Anthropic | Anthropic |
| Gemini | Google Gemini |

The Custom provider can be configured to use a compatible API format and endpoint. Compatibility depends on the endpoint implementing the request and streaming behavior expected by that format; not every model or third-party endpoint exposes the same capabilities.

You must supply your own provider API key. Provider billing, quotas, rate limits, model availability, and terms are controlled by the provider, not by Flux Code.

## How Flux Code works

1. You select a workspace and choose a configured provider and model.
2. You send a request in the chat.
3. The selected model generates a response and, when appropriate, requests agent tools.
4. Flux Code checks the relevant permission rules before executing tools that need approval.
5. Tool results are returned to the agent, which can continue working, ask you a question, or report the outcome.

For example, you can ask the agent to inspect a project, identify a bug, edit the relevant files, run the project's tests, and summarize what changed. The agent's actual ability to complete a task depends on the selected model, provider limits, workspace permissions, and the project itself.

## Permissions and safety

Flux Code provides permission controls for agent actions.

### Ask for Permissions

In this mode, operations that modify files or run commands require approval before execution. Approval cards let you review an operation. The interface also supports **Allow for session** for repeated matching operations; this is not a blanket approval for every possible action.

### Full Access

This mode lets the agent perform normal workspace operations without asking for approval each time. Commands identified as risky can still require explicit approval.

### Practical safety guidance

- Review a command before approving it, especially commands that install software, delete data, change system settings, or access files outside the project.
- Use a dedicated project folder and keep important work backed up or under version control.
- Prefer Ask for Permissions when working in an unfamiliar repository or with an unfamiliar model.
- Do not treat permission prompts as an operating-system sandbox. A command you approve runs with the privileges of your Windows account and may have effects beyond the project directory.

File tools are designed around the selected workspace and explicitly added folders. Command execution is more powerful than ordinary file editing, so review command requests carefully.

## Workspaces and file access

On first run, Flux Code creates a default workspace at:

```text
%USERPROFILE%\Documents\Flux Projects
```

You can change the workspace and add additional folders to the agent's access scope in the application.

The agent's file tools work with paths relative to an authorized workspace. The file browser omits common generated or dependency directories from directory listings to keep project trees manageable. Directory traversal also avoids following directory symlinks and junctions.

**File handling notes:**

- Text-file reading is limited to files up to 2,000,000 bytes (approximately 2 MB).
- Directory listing is bounded; very large trees may be truncated. The documented listing limit is approximately 2,000 entries and a maximum depth of 6.
- Dragging paths into chat attaches them as file paths. Dragging a directory is not the same as recursively importing all files in that directory.

## Getting started

### 1. Install Flux Code

Use a release installer if one is published on the repository's [Releases page](https://github.com/imbirat/Flux-Code/releases). If you are building from source, follow [Build from source](#build-from-source).

### 2. Configure an AI provider

1. Launch Flux Code.
2. Open **Settings → Providers**.
3. Choose a built-in provider or configure a Custom provider.
4. Enter the API key for that provider.
5. Test the connection, then refresh the model list.
6. Enable the models you want to use in the model picker.

API keys are stored using Windows Credential Manager rather than in the SQLite application database.

### 3. Choose a workspace and model

Open or configure the workspace you want the agent to work in. Select a provider and model from the chat composer, then describe the task you want help with.

### 4. Review agent actions

Keep the permission mode appropriate to the task. In Ask for Permissions mode, review each approval card before allowing a file change or command to run.

## Build from source

Flux Code is configured as a Windows desktop application. The instructions below describe building the Windows application; they are not cross-platform Linux or macOS installation instructions.

### Prerequisites

| Requirement | Details |
| --- | --- |
| Operating system | Windows 10 or Windows 11. |
| Git | Required to clone the repository. |
| Node.js | `22.22.2` or newer in the `22.x` line, `24.15.0` or newer in the `24.x` line, or `26.0.0` or newer. These ranges match the `engines.node` entry in `package.json`. |
| npm | Installed with Node.js. Use the version supplied with your Node.js installation. |
| Rust | Rust toolchain with the MSVC Windows target. |
| Microsoft C++ Build Tools | Install the **Desktop development with C++** workload and a Windows SDK. Required by Tauri for Windows development. |
| WebView2 Runtime | Required to render the application window. It is normally present on current Windows 10 and Windows 11 systems; install the Evergreen Runtime if it is missing. |

Useful setup links:

- [Node.js downloads](https://nodejs.org/en/download)
- [Rust installation](https://www.rust-lang.org/tools/install)
- [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
- [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/)
- [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/)

If you plan to build the MSI installer, Tauri's Windows packaging documentation also notes that the optional **VBScript** Windows feature may need to be enabled. This is specific to MSI packaging; it is not a prerequisite for running the development server.

### 1. Clone the repository

Open PowerShell and run:

```powershell
git clone https://github.com/imbirat/Flux-Code.git
cd Flux-Code
```

### 2. Install JavaScript dependencies

```powershell
npm ci
```

The repository includes a `package-lock.json`, so `npm ci` installs the dependency versions recorded in the lockfile. Use a Node.js version that satisfies the package's `engines` setting.

### 3. Run the desktop application in development mode

```powershell
npm run tauri dev
```

This starts the Vite development server and launches the Tauri desktop application. The Vite server is configured to use port `5173`.

### 4. Build the Windows application

```powershell
npm run tauri build
```

The Tauri configuration creates Windows **NSIS** and **MSI** bundles.

Expected build outputs:

| Artifact | Output location |
| --- | --- |
| Standalone executable | `src-tauri\target\release\Flux.exe` |
| NSIS installer | `src-tauri\target\release\bundle\nsis\` |
| MSI installer | `src-tauri\target\release\bundle\msi\` |

The exact installer filenames depend on the version and bundle metadata.

## Development commands

Run these commands from the repository root.

| Command | Purpose |
| --- | --- |
| `npm run tauri dev` | Run the desktop application in development mode. |
| `npm run tauri build` | Build the Windows desktop application and configured bundles. |
| `npm run dev` | Run the Vite frontend development server without launching the Tauri desktop wrapper. |
| `npm run build` | Build the frontend with Vite. |
| `npm run check` | Run the TypeScript compiler without emitting files. |
| `npm test` | Run the Vitest test suite once. |
| `npm run icon` | Run the icon-generation script in `scripts/gen-icons.mjs`. |

## Data storage and privacy

Flux Code keeps its application database and default workspace on the local Windows machine.

| Data | Location |
| --- | --- |
| SQLite database (chats, messages, to-dos, and application settings) | `%APPDATA%\com.fluxcode.desktop\flux.sqlite` |
| Default workspace | `%USERPROFILE%\Documents\Flux Projects` |
| Provider API keys | Windows Credential Manager |

### What local-first means

- Chat history and application state are persisted in a local SQLite database.
- Provider API keys are stored through the Windows credential store rather than as plaintext values in the SQLite database.
- Project files are read and modified on your computer through the local agent tools.
- **Network requests are still required for hosted AI providers.** Your prompts, conversation context, and any project content needed by the model may be sent to the provider you selected. Review that provider's privacy policy, retention settings, and terms before using Flux Code with private or sensitive code.

Flux Code should therefore not be described as an offline-only application. Whether a configured custom endpoint runs locally or remotely depends on the endpoint you choose.

## Known limitations

- **Provider-specific image support:** Image attachments are supported for OpenAI-compatible, Anthropic, and Gemini provider formats. Other providers receive only the text portion.
- **Embedded website restrictions:** The Preview panel requires a development server to bind to `localhost`. Websites that send `X-Frame-Options: DENY` or a restrictive Content Security Policy `frame-ancestors` directive may not render inside the Browser or Preview panel. Use the available option to open the site in your external browser.
- **Command output:** Command output is shown in chat output cards with a live tail; Flux Code does not provide a separate interactive terminal panel.
- **Directory drag-and-drop:** Dragged paths are attached as files; dropping a directory does not recursively attach its contents.
- **Large workspaces:** File listings are bounded and may be truncated for very large directory trees.
- **Custom provider models:** Model IDs for a Custom provider may need to be entered manually after testing the connection.
- **Provider differences:** Available models, tool-calling support, reasoning controls, image support, rate limits, and response formats vary by provider and model.

## Troubleshooting

### `npm install` or `npm ci` reports an unsupported Node.js version

Check the installed version:

```powershell
node --version
npm --version
```

Install a Node.js release that matches the ranges in the [Prerequisites](#prerequisites) table, then run `npm ci` again.

### Rust or linker errors during a build

Confirm that Rust is installed and that the Microsoft C++ Build Tools are installed with the **Desktop development with C++** workload and a Windows SDK. Restart the terminal after installing toolchain components so the updated environment is available.

### The application window does not render correctly

Check that the Microsoft Edge WebView2 Runtime is installed. Tauri uses WebView2 to render the Windows desktop interface.

### The MSI build fails

Check whether the Windows **VBScript** optional feature is enabled. Tauri documents this as an MSI packaging requirement on Windows. An NSIS bundle does not use this MSI-specific requirement.

### A provider cannot connect or returns no models

- Confirm that the API key belongs to the selected provider and has not been revoked.
- Check the provider's service status, account quota, billing status, and model access.
- Use the provider connection test and refresh the model list again.
- For a Custom provider, verify the base URL, API format, required headers, and model-list configuration. Enter model IDs manually when the endpoint does not expose a compatible model list.

### The Preview panel is blank

Make sure the development server is running and bound to `localhost`. The target website may also block embedding through `X-Frame-Options` or Content Security Policy headers. Open the page in your external browser when embedding is not allowed.

## Project structure

```text
Flux-Code/
├── .github/
│   └── workflows/             # GitHub Actions workflows
├── release/                   # Release-related project files
├── scripts/                   # Project utility scripts
├── src/                       # React frontend, components, state, i18n, and design tokens
├── src-tauri/
│   ├── src/
│   │   ├── agent.rs           # Agent loop, streaming, permission and question handling
│   │   ├── commands.rs        # Tauri commands exposed to the frontend
│   │   ├── creds.rs           # Provider API key storage
│   │   ├── db.rs              # SQLite persistence
│   │   ├── fsops.rs           # Filesystem operations
│   │   ├── llm/               # OpenAI-compatible, Anthropic, and Gemini adapters
│   │   ├── permissions.rs     # Workspace path checks and permission gates
│   │   ├── providers.rs       # Built-in and custom provider configuration
│   │   ├── terminal.rs        # PowerShell commands and process management
│   │   └── tools.rs            # Agent tool definitions and execution
│   ├── icons/                 # Application icons
│   ├── Cargo.toml             # Rust dependencies and package metadata
│   └── tauri.conf.json        # Tauri application and bundle configuration
├── index.html
├── package.json               # Frontend scripts and dependencies
├── package-lock.json
├── tsconfig.json
└── vite.config.ts
```

### Architecture overview

- **React frontend (`src/`)** — application interface, chat experience, state management, localization, and visual styling.
- **Tauri bridge** — exposes backend commands and events to the frontend.
- **Rust backend (`src-tauri/src/`)** — manages agent turns, provider communication, permission checks, file operations, processes, and persistence.
- **LLM adapters (`src-tauri/src/llm/`)** — handle OpenAI-compatible, Anthropic, and Gemini API formats and streaming responses.
- **SQLite and Windows Credential Manager** — store application data and provider credentials separately.

## Technology stack

| Area | Technology |
| --- | --- |
| Desktop runtime | Tauri 2 |
| Backend | Rust (2021 edition) |
| Frontend | React 18, TypeScript |
| Frontend build tooling | Vite 6 |
| Styling | Tailwind CSS 4 |
| State management | Zustand |
| Local persistence | SQLite via `rusqlite` |
| Credential storage | Windows Credential Manager via `keyring` |
| Chat rendering | `react-markdown`, `remark-gfm`, `rehype-highlight`, KaTeX |
| Tests | Vitest and React Testing Library |

## Contributing

Contributions, bug reports, and feature suggestions are welcome.

1. Check the existing [Issues](https://github.com/imbirat/Flux-Code/issues) before opening a new one.
2. For a bug report, include the Windows version, steps to reproduce, expected behavior, actual behavior, and relevant logs or screenshots. Remove API keys and private project content from any report.
3. For a code change, keep the change focused and include or update tests where appropriate.
4. Before submitting a pull request, run:

   ```powershell
   npm run check
   npm test
   npm run tauri build
   ```

5. Describe what changed and note any provider-specific or Windows-specific behavior that reviewers should verify.

## License

The repository's existing documentation identifies Flux Code as **MIT licensed**. Ensure the repository includes the corresponding `LICENSE` file when distributing the project.
