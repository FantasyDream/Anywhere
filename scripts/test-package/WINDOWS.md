# Anywhere Windows Test Package

This ZIP is the dedicated Windows test artifact. It retains the portable
`Anywhere.exe` and adds local QA resources under `Anywhere/QA/`.

```powershell
Get-FileHash .\Anywhere-test-windows-x64.zip -Algorithm SHA256
Expand-Archive .\Anywhere-test-windows-x64.zip -DestinationPath build\anywhere-test
cd build\anywhere-test\Anywhere
python QA\self_test.py
python QA\run-app.py
```

`QA/fixtures.py` creates synthetic file-search, Git, JSON and Unicode fixtures.
`QA/desktop-acceptance/run.py list --platform windows` prints the current
Windows acceptance inventory. `QA/tools.zip` contains release-mode measurement
utilities. `QA/manifest.json` records the source commit, executable hash and
bundled feature set.

Python 3.10+ and Git are required for the QA scripts and synthetic Git fixture.
`QA/run-app.py` launches with fresh data and plugin directories and prints the
location of its fixtures and logs. `--preview` selects the UI fixture shell.
`QA/self_test.py` checks the executable hash, tools archive and required files.

```powershell
python QA\fixtures.py build\fixtures
python QA\desktop-acceptance\run.py list --platform windows
```

Windows native desktop driving remains Pending in the maintained acceptance
runbook. The packaged inventory and fixtures do not replace the physical
Windows acceptance matrix.
