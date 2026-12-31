---
name: anywhere-plugin-dev
description: Build and test an Anywhere API 1 or API 2 plugin with the bundled SDK and CLI.
---

Read the project Manifest and the SDK README in vendor/plugin-sdk first. Use
the editor schema in vendor/plugin-sdk/schemas for the exact field names.

For a native API 1 workspace, edit src/main.ts and use the native SDK.
Keep text in TextHandle values. Run npm run check, npm run build,
npm run validate -- --built and npm run pack. Verify the workspace in Anywhere.
The remaining background sandbox instructions apply to API 2 background and list plugins.

Run npm run dev for the background sandbox. Use
npm run build, npm test, npm run validate and npm run pack to verify a change.
Review the generated archive in Anywhere before enabling the plugin.

Declare only the permissions the command needs. Automatic Context resolvers
use defineResolver and return data under plugin.<package-id>.*. Use the stable
command IDs from the Manifest.
