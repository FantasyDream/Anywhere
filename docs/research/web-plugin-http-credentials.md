# Scoped HTTP & OS Credentials Assessment (Web Plugin Phase 2)

Status: Design Assessment (`Stage 2 / Phase 2`)
Related guides: [web-plugin-evolution.md](../web-plugin-evolution.md),
[roadmap.md](../roadmap.md),
`crates/anywhere-protocol/src/web_plugin.rs`,
`crates/anywhere-protocol/src/web_bridge.rs`

## Purpose

Evaluate whether and how Anywhere Web plugins should support scoped outbound
HTTP requests (`http.request`) and OS-managed plugin secrets without weakening
Anywhere's WebView sandbox, lockfile discipline (`--locked`), or user approval
contract.

## Constraints Checked Against Current Code

1. **WebView network isolation remains mandatory.** Rendered WebViews enforce
   `connect-src 'none'`; neither inline scripts nor bundled UI pages may initiate
   browser `fetch`, `XMLHttpRequest`, or `WebSocket` connections directly.
2. **Brokered transport belongs in Rust.** Any future HTTP capability must pass
   through `anywhere-core::application::web_plugins::broker` and
   `anywhere-platform`, matching the existing pattern used by `url.open`,
   `resources.read`, and `storage.local`.
3. **Locked Rust workspace (`Cargo.toml` / `Cargo.lock`).** The workspace does
   not depend on `reqwest`, `hyper`, or `ureq`. Adding pure-Rust HTTP crates
   would expand dependency audit surface across TLS stacks (`rustls` /
   `native-tls`), proxy handling, and lockfile churn. Calling native OS HTTP
   APIs (`NSURLSession` on macOS and `WinHTTP` on Windows behind
   `anywhere-platform`) avoids new third-party Rust TLS dependencies and respects
   OS system proxies, TLS trust stores, and enterprise MDM policies.

## Proposed Permission & Secret Boundary

### 1. Scoped Origin Grant (`http.request`)

- Manifest permission shape:
  ```json
  {
    "name": "http.request",
    "origins": ["https://api.example.com"],
    "methods": ["GET", "POST"]
  }
  ```
- Validation rules (reusing `anywhere-plugin::web::urls` normalization):
  - Reject `"*"` wildcard origins and plain `http://` (unless explicitly
    localhost dev opt-in is later reviewed separately; default HTTPS only).
  - Re-validate every HTTP redirect (`301`/`302`/`307`/`308`) target origin
    against the approved origin allowlist before following or returning a manual
    redirect status.
  - Reject literal loopback, link-local, RFC1918 private, and cloud metadata
    (`169.254.169.254`, `::1`, `fc00::/7`) targets at connect time via resolved
    peer address inspection in `anywhere-platform` so DNS rebinding cannot pivot
    into LAN/local host services.
  - Enforce request timeout (`10s`), concurrency cap (`<= 2` in-flight per
    invocation), request body cap (`<= 256 KiB`), and response body cap (`<= 1
    MiB`, keeping existing `MAX_TRANSFER_BYTES` chunking rules).
  - Background resolvers (`WebRole::Resolver`) must stay blocked (`EXPLICIT`
    only for user-initiated `Webview` / `Background` / list `action` turns —
    automatic keystroke capture must never phone home).

### 2. OS Credentials (`credentials.secret` with Blind Substitution)

- Storing raw bearer tokens in `storage.local` (`SQLite`) or exposing a
  readable `secrets.get()` method to plugin JS creates unnecessary exfiltration
  risk if another host call or `url.open` permission is granted.
- Preferred model: **named credential slots written by the user in Native Plugin
  Settings**, backed by OS Keychain (`SecItemAdd` / `kSecClassGenericPassword` on
  macOS) and Windows Credential Manager (`CredWriteW` on Windows), keyed by
  `(storage_namespace, slot_id)`.
- Manifest declares logical slot names plus allowed destination origins:
  ```json
  {
    "name": "http.request",
    "origins": ["https://api.example.com"],
    "credentials": [{"id": "apiToken", "origins": ["https://api.example.com"]}]
  }
  ```
- Plugin requests pass structured header templates referencing a slot ID rather
  than reading the secret bytes:
  `headers: { "Authorization": "Bearer {{credential:apiToken}}" }`.
  Rust validates that the target URL's canonical origin matches that
  credential slot's approved origins **before** interpolating from the OS
  credential store. Plugins can verify configuration status (`credentials.has(id)`
  returning `boolean`) without ever receiving plaintext secret bytes.

## Decision & Staging

- **Decision:** Keep Phase 2 `connect-src 'none'` intact without adding HTTP
  client crates in Stage 2. When scheduling Phase 3 network-connected plugins:
  1. Implement `HttpHost` + `CredentialHost` traits in `anywhere-platform` using
     `NSURLSession` / Keychain on macOS and `WinHTTP` / Credential Manager on
     Windows behind feature review warnings (`insecureHttp` / `credentialUse`
     badges in `WebPackageReview`).
  2. Enforce host-side redirect + peer-IP validation and blind credential header
     injection in `crates/anywhere-core/src/application/web_plugins/broker.rs`.
  3. Keep `WebRole::Resolver` and list `mode: "query"` strictly network-offline.
