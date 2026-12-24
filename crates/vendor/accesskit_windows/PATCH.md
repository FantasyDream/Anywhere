# Local AccessKit Windows patch

This directory vendors `accesskit_windows` 0.35.3 from crates.io. The original
`LICENSE-MIT` and `LICENSE-APACHE` files are retained here alongside the
patched source.

The only source changes make UIA calls non-fatal when a client still queries a
provider after its HWND has been destroyed:

- `util::client_top_left` returns the logical origin when `ClientToScreen`
  reports an invalid window.
- `QueuedEvents::raise` ignores errors from the two UIA event delivery calls.

Anywhere reproduces the upstream failure by opening the built-in JSON Workspace
in an independent window through Windows UI Automation, closing that window,
and then observing a panic at `client_top_left` from a non-unwinding
`extern "system"` callback.

Keep this patch limited to teardown safety. Re-check it before changing the
`accesskit_windows` version.
