# Anywhere Test Package

This bundle is the dedicated test build. It keeps the product runtime and adds
local QA resources under `Contents/Resources/QA/`.

## Contents

- `desktop-acceptance/` runs the maintained macOS desktop acceptance cases.
- `docs/test-acceptance-macos.md` is the matching acceptance runbook.
- `fixtures.py` creates deterministic file-search, Git, JSON and Unicode
  fixtures without reading user content.
- `run-app.sh` launches the app with isolated data and plugin directories.
- `self_test.py` checks the test-package metadata and embedded resources.
- `tools.zip` contains release-mode measurement utilities.
- `anywhere-sdk-*.tgz` is the matching Web plugin SDK.
- `manifest.json` records the source commit, version, build and payload hashes.

## Start

The normal installed app can remain in `/Applications`. Run the test app from
its unpacked `.app` path and keep its state under a separate directory.
The QA scripts require Python 3.10+ and Git. Desktop automation additionally
requires the Swift command line tools and an unlocked test desktop.

```bash
QA="Anywhere-test.app/Contents/Resources/QA"
python3 "$QA/self_test.py"
"$QA/run-app.sh"
```

Use `run-app.sh --preview` for a visible UI fixture shell. The default test
launch uses isolated data and plugin directories and keeps the normal runtime.

## Desktop Acceptance

Run the self-test first, then open the dedicated test user desktop and grant
Accessibility, Screen Recording and Input Monitoring only to the QA tools that
the runbook requests.

```bash
QA="Anywhere-test.app/Contents/Resources/QA"
python3 "$QA/desktop-acceptance/run.py" list
python3 "$QA/desktop-acceptance/run.py" doctor
python3 "$QA/desktop-acceptance/run.py" run --all \
  --app "$PWD/Anywhere-test.app" \
  --sha256 "$(shasum -a 256 "$PWD/Anywhere-test.app/Contents/MacOS/Anywhere" | awk '{print $1}')"
```

Reports stay in the current working directory's `build/` folder. A scripted
subset never marks its parent acceptance case complete.

## Fixtures And Tools

```bash
QA="Anywhere-test.app/Contents/Resources/QA"
python3 "$QA/fixtures.py" "$PWD/build/test-fixtures"
mkdir -p "$PWD/build/test-tools"
ditto -x -k "$QA/tools.zip" "$PWD/build/test-tools"
```

The fixture generator refuses a non-empty destination unless `--add` is passed.
It creates only synthetic files and does not read user documents or clipboard
content.
