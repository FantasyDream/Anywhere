# Working on Anywhere

Read [docs/README.md](docs/README.md) for the documentation index, [docs/architecture.md](docs/architecture.md) for runtime ownership and [docs/code-style.md](docs/code-style.md) for language and generated-file rules. This file is the compact code map. Current source and the linked documents are the working references.

## Workspace layout

Product Cargo packages live in `crates/<package-name>/`. Patched dependencies live in `crates/vendor/`. Plugin SDK, examples and editor companion live in `plugins/`. Shared inputs live in `resources/`. Build, generation, architecture gates and packaging live in `scripts/`.

## Boundaries

| Area | Owns | Entry points |
| --- | --- | --- |
| Protocol | Serializable Context, Candidate, Launcher, execution and plugin boundary types | `crates/anywhere-protocol/src/` |
| Search | Query normalization, pinyin, matching and numeric scoring | `crates/anywhere-search/src/` |
| Package validation | Web and native manifests, archives, paths and resource checks | `crates/anywhere-plugin/src/` |
| Rust Core | Context graph, Actions, candidate composition, ranking, session facts and execution sessions | `crates/anywhere-core/src/core/` |
| Application | Activation, queries, snapshots, execution, catalogs, packages and service wiring | `crates/anywhere-core/src/application/` |
| Shared runtime | Process services, settings, package stores, per-window Application and Web document binding | `crates/anywhere-core/src/application/frontend_runtime/` |
| Features | Static first-party domains, registrations, providers and actions | `crates/anywhere-core/src/features/` |
| Persistence | SQLite repositories, bounded config reads and package or module storage | `crates/anywhere-core/src/persistence/` |
| Platform | Capability traits and macOS or Windows implementations | `crates/anywhere-platform/src/` |
| GPUI | Product shell, pages, input, focus, settings, windows and WebView mounting | `crates/anywhere-gpui/src/` |
| Plugin SDK | TypeScript Web and native APIs, schemas, build tools and examples | `plugins/plugin-sdk/`, `plugins/examples/` |

First-party features are compiled modules assembled through `features/catalog.rs`, `features/module.rs` and `features/contribution.rs`. They are registered before process publication and are not hot-loaded.

Third-party packages have two current paths. Web packages use API 2 with a WebView UI and finite QuickJS background jobs. Native packages use API 1 with host-owned workspace pages configured through JSON and bounded one-event QuickJS dispatch. Both paths use Rust package approval, manifest validation, grants, namespaced Context types and explicit capability handlers. Scripts never receive native file authority. Third-party Context types stay in `plugin.<package-id>.*`.

## Change map

| Change | Start here |
| --- | --- |
| Desktop shell or startup | `anywhere-gpui/src/main.rs`, `app.rs`, `app/startup.rs`, `app/events.rs`, `app/windows.rs`. Runtime requests enter `host/runtime/mod.rs` through `LiveLauncher`. |
| Window sessions or navigation | `launcher/view/live_state.rs`, `launcher/snapshot_gate.rs`, `launcher/view/navigation.rs` and `tool_window.rs`. |
| Activation or Context capture | `application/session/activate.rs`, `capture.rs`, `capture/clipboard.rs` and `source_runtime.rs`. Late results publish through `resolver.rs` and `resolver/publication.rs`. |
| Matching, ranking or scopes | `anywhere-search`, `core/action/matcher.rs`, `core/ranking/usage.rs` and `core/search/`. Empty action lists rank by Usage, recency, relevance and stable ID. Keyword, file and history lists keep separate contracts. GPUI filters the chosen scope and limits visible rows. |
| Catalogs, applications or shortcuts | `features/catalog.rs`, `features/module.rs`, `features/contribution.rs`, `application/catalog/features.rs`, `applications.rs`, `shortcuts.rs` and `app_actions.rs`. `features/app_actions/` owns Current App menu construction. |
| Action execution | `application/execution/request.rs` freezes candidate, target, source and authorization before queueing. `request/worker.rs` runs blocking work, Web or process handoff and Usage recording. `execute.rs`, `objects.rs` and `history_objects.rs` map results. |
| File search or preview | `features/filesystem/scan.rs` and `scan/` own query lifetime, scope, records, traversal, budgets, progress and pagination. `result_store.rs` performs external sorting. `application/files/workspace.rs` and `preview.rs` gate enrichment and preview. Preview bridges live in `anywhere-gpui/src/platform/`. |
| History, clipboard or browser | Domain code is in `features/clipboard/`, `features/application_history/` and `features/browser/`. Matching `application/` directories coordinate them. `persistence/` owns their stores. Launcher Usage, application history and clipboard history remain separate. |
| Settings or native effects | `launcher/view/settings/` and `settings/` own drafts and decisions. `host/runtime/settings.rs`, `host/preferences.rs`, `native_window.rs`, `hotkeys.rs`, `login_item.rs` and `directory_access.rs` apply saved values. `host/runtime_support.rs` projects domain values into GPUI state. |
| Native plugins | `anywhere-protocol/src/native_plugin.rs` and `native_bridge.rs`, `anywhere-plugin/src/native/`, `application/native_plugins/` and `persistence/native_packages.rs`. Use `launcher/view/plugin_workspace/` for pages, `launcher/view/web/native_*.rs` for package management and `host/runtime/native.rs` or `plugin_workspace.rs` for requests. |
| Web plugins | `anywhere-protocol/src/web_plugin.rs` and `web_bridge.rs`, `application/web_plugins/`, `anywhere-gpui/src/web_tool.rs`, `launcher/view/web/`, `web_list/` and `host/runtime/web.rs`. |
| Platform behavior | Add narrow capabilities to `anywhere-platform/src/traits.rs` and implement them under `src/macos/` or `src/windows/`. GPUI-only window, tray, material, identity and preview bridges stay under `crates/anywhere-gpui/src/platform/`. |

New first-party tools register a compiled feature and route a typed `HostView::NativeTool` through the existing catalog and GPUI interfaces. Unknown or ambiguous tool IDs are rejected. Shared lock poisoning policy lives in `core/sync.rs`. Production code must not call `.lock().unwrap()` or `.expect()`.

## Preserve these contracts

- Scope filters actions. Context determines applicability. Current App aggregates available domains and includes menus. Missing Accessibility permission removes menus and leaves other actions available.
- Version checks belong immediately before async publication and execution. A stable action ID alone never authorizes an old candidate or a changed target.
- Keep files, directories, workspace files and remote URIs distinct. Never infer the first workspace directory or silently choose among ambiguous applications.
- Window-close actions clean previews, Web documents and plugin workspaces before hiding GPUI windows. A hidden launcher session keeps input for up to 15 seconds and revokes execution immediately.
- Launcher Usage records action counts. Application history reads one selected external source. Clipboard history stores explicitly enabled clipboard data. Do not merge them.
- Web documents are reachable only through Rust-owned bindings. Late IPC replies, state events and close callbacks from a replaced document are ignored.
- Native `TextHandle` values are valid only in the exact session, page and generation scope that issued them. Package, catalog, window or session changes invalidate pending compute, paste, copy and command tokens.
- Web and native packages cross trust boundaries through validated manifests, grants and broker calls. Do not expose graph internals, arbitrary paths or raw OS authority to scripts.

## Shared UI and generated sources

Product UI uses GPUI through `gpui-kit`. Use ordinary components first and localize customizations to real layout or semantic exceptions. Shared values come from `resources/design-tokens.json`, file icons and filters from `resources/file-types.json` and strings from `resources/localization/`. Rust projections live in `crates/anywhere-gpui/src/ui/design_tokens.rs` and `src/l10n/generated.rs`. Web documents receive shared bootstrap, controls, fonts and theme from Rust.

Do not hand-edit generated localization, token, policy, file-type, schema, SDK contract or feature-catalog outputs. Change the source configuration and run its generator in `scripts/`. Python and Node tools are development dependencies. The installed app does not require Node.

## Verify

Use `rg` to locate callers before deleting or changing an API. Apply [docs/code-style.md](docs/code-style.md) and run the checks relevant to the change.

```sh
python3 scripts/check-code-style.py
scripts/check-gpui.sh
scripts/check.sh
git diff --check
```

Automated checks do not establish physical focus, IME, material, permission, WebView or Quick Look behavior. Record native manual verification separately from automated results.
