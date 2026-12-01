# Browser Workbench (B0): Feasibility, Security & Degradation Matrix

Status: Completed B0 engineering baseline for Stage 3 Mainline A (**Browser Workbench**), covering **Google Chrome** and **Microsoft Edge** across **macOS** and **Windows**.

## Scope & Constraints

- **Included Browsers**: Google Chrome and Microsoft Edge (Chromium family).
- **Non-Goals**: Background browser-sync daemons, third-party browser extensions, remote debugging ports (`--remote-debugging-port`), or writing a permanent mirror of browser history into Anywhere's own SQLite database. Safari/Firefox remain outside this slice (Safari keeps its existing single foreground-tab context read via `safari_url.applescript`).
- **Isolation Rule**: Browser History stays an on-demand read directly against browser profile SQLite files with bounded results and cancelable reads; it is never merged with Launcher **Usage**, **application history**, or **clipboard history**.

## Cross-Platform Capability Matrix

| Capability | Chrome / Edge on macOS | Chrome / Edge on Windows | Failure / Degradation Contract |
|---|---|---|---|
| **Installed & Profile Discovery** | `Local State` + profile dirs under `~/Library/Application Support/Google/Chrome` and `~/Library/Application Support/Microsoft Edge` | `Local State` + profile dirs under `%LOCALAPPDATA%\Google\Chrome\User Data` and `%LOCALAPPDATA%\Microsoft\Edge\User Data` | Missing `Local State` falls back to validating `Default` and `Profile *` dirs directly; invalid/symlinked dirs are skipped. |
| **B1 · Live Tab List** | Supported without activating the browser via PID-bound Apple Events (`Chromium Suite` `window` + `tab` `id`, `title`, `URL`, `active tab`) | **Degraded (`LiveTabsUnavailable`)**: Win32/UIA only exposes the foreground address bar URL, with no safe multi-tab IPC without an extension or DevTools flag | Missing macOS Automation permission returns explicit permission status for **Tabs** without blocking **Bookmarks** or **History**. Windows shows clear empty/degraded guidance on the **Tabs** segment while **Bookmarks** & **History** remain active. |
| **B1 · Activate / Switch Tab** | Supported via PID + kernel start identity + exact `(window_id, tab_id)` revalidation before setting `active tab index` & window front index | **Unsupported / Degraded** (unavailable where live tab listing is unavailable) | If the browser restarted, window closed, or tab moved/closed, fail closed and refresh the tab list instead of guessing by title or URL. |
| **B1 · Close Single Tab** | Supported via explicit user confirmation / action with exact `(pid, instance_id, window_id, tab_id)` revalidation (`close tab`) | **Unsupported / Degraded** | Must confirm exact `(window_id, tab_id)` at execution time; never close a window or guess an index after list mutation. |
| **B2 · Multi-Profile Bookmarks** | Supported read-only from `<Profile>/Bookmarks` UTF-8 JSON (`8 MiB` bound) + nested folder breadcrumb path | Supported identically from `<Profile>/Bookmarks` UTF-8 JSON (`8 MiB` bound) | Malformed or oversized files fail isolated to that profile so healthy profiles still appear. |
| **B2 · Open Bookmark in Profile** | Pass `--profile-directory=<dir>` to Chromium's running binary / `NSWorkspace` launch with validated `http`/`https` URL | Pass `--profile-directory=<dir>` to Chromium's resolved executable with validated `http`/`https` URL | Reject non-`http`/`https` schemes (such as `javascript:`, `file:`, `chrome:`, `edge:`) and symlink/invalid profile directory names before execution. |
| **B3 · Multi-Profile History** | Supported on-demand read-only SQLite query against `<Profile>/History` (`urls` + `visits`), WAL-safe & cancellable | Supported identically against `<Profile>/History` when the browser permits shared reads | A locked profile reports an error and can be queried again. The progress handler interrupts canceled queries. |

## Identity, Validation & Safety Rules

1. **No Text-to-Script Interpolation (macOS Apple Events)**
   - macOS Chromium `.sdef` (`Chromium Suite`) exposes persistent string `id` (`uniqueID`) on both `window` and `tab`, plus writable `active tab index`, `index` (z-order), and `close` command on `tab`.
   - Tab listing runs read-only static AppleScript over the existing serialized Carbon OSA worker (`osa_worker_main`) with `kOSAModeNeverInteract | kOSAModeDontReconnect | kOSAModeCantSwitchLayer`, kernel-PID addressing (`typeKernelProcessID`), and pre/post `instance_id` checks.
   - Tab activate/close calls bind strict ASCII target IDs passed as Carbon/NSAppleEventDescriptor subroutine parameters (no dynamic AppleScript code synthesis) and never run unless `(pid, instance_id, window_id, tab_id)` still match.
2. **Bounded I/O & WAL Safety (B2 / B3)**
   - `Local State` and `Bookmarks` JSON reads open regular non-symlink files with bounded reads (`<= 8 MiB` each) and recursive depth cap (`<= 64` nested folders) to prevent pathological trees.
   - `History` SQLite queries reuse `rusqlite` `SQLITE_OPEN_READ_ONLY`, `query_only = true`, authorizer allowlisting only `urls` and `visits`, byte/row caps (`<= 12 MiB` / `<= 256` query hits per query), and `progress_handler` checking the caller's atomic cancellation flag.
   - One read-only SQLite transaction keeps the recent scan and older matches consistent. An exclusive lock or sharing violation is surfaced as a retryable profile error.
   - Chromium timestamp conversion from WebKit microseconds (`visits.visit_time` / `urls.last_visit_time`, epoch `1601-01-01T00:00:00Z`) to Unix milliseconds uses `((webkit_us / 1_000) - 11_644_473_600_000)` saturating safely at `0`.

## Implementation Breakdown (B1–B3)

- **B1**: Platform running-browser instance enumeration + macOS Chromium live-tab read/activate/close + Windows explicit `LiveTabsUnavailable` degradation.
- **B2**: Cross-platform `Local State` profile discovery + `Bookmarks` recursive parser + validated `--profile-directory` URL opener.
- **B3**: Persistence module for cancellable bounded `History` SQLite search + Chrome/Edge merged sorting.
- **Core + GPUI**: First-party `browser` feature contribution (`core.browser.workbench` -> `HostView::NativeTool { id: "browser.workbench" }`), `BrowserWorkbenchService`, segmented GPUI tool page (`Tabs` | `Bookmarks` | `History`), localized EN/ZH strings, action popover (`Activate` / `Close Tab` with confirmation / `Open` / `Open in Profile` / `Copy URL`).
