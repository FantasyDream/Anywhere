# Anywhere Editor Companion

Lightweight VS Code and Cursor companion extension that shares active workspace folder metadata with Anywhere's local editor context bridge so Git and project build actions work from VS Code, VS Code Insiders, Cursor, Windsurf, and VSCodium.

## Data Boundary

Each open editor window writes only a bounded local session JSON file under the user's private Anywhere configuration directory (`editor-context/sessions/`):

- Canonical editor bundle identifier and extension/parent PID (`process.pid`, `process.ppid`)
- Window focus state and transition timestamps (`windowFocused`, `focusedAtMs`, `focusLostAtMs`, `focusGeneration`)
- Declared local `file://` workspace root paths, optional `.code-workspace` path, and active editor file path (for multi-root folder disambiguation only)
- Remote environment name (`remoteName`, causing Anywhere to ignore remote workspaces as local directories)

No file contents, git diffs, secrets, prompts, or chat transcripts are ever collected or transmitted. See [developer-actions.md](../../docs/developer-actions.md) and [editor-agent-bridge.md](../../docs/research/editor-agent-bridge.md).

## Local Development & Sideloading

Run the extension unit tests:

```sh
cd packages/editor-companion
npm test
```

Load directly in VS Code or Cursor during development:

```sh
code --extensionDevelopmentPath=/path/to/Anywhere/packages/editor-companion
# or
cursor --extensionDevelopmentPath=/path/to/Anywhere/packages/editor-companion
```
