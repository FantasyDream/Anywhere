param(
    [string]$Executable = 'build/windows-input/Anywhere/Anywhere.exe'
)

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

$output = 'build/windows-release'
$installer = "$output/Anywhere-windows-x64.msi"
foreach ($path in @($installer, $Executable)) {
    $signature = Get-AuthenticodeSignature -LiteralPath $path
    if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate) {
        throw "Expected a trusted, timestamped Authenticode signature for ${path}: $($signature.Status)"
    }
}

$installerHash = (Get-FileHash $installer -Algorithm SHA256).Hash.ToLowerInvariant()
"$installerHash  Anywhere-windows-x64.msi`n" |
    Set-Content -LiteralPath "$installer.sha256" -NoNewline -Encoding ascii

$commit = git rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or ($env:GITHUB_SHA -and $commit -ne $env:GITHUB_SHA)) {
    throw 'The checkout does not match the workflow source commit.'
}
$info = [xml](Get-Content 'crates/anywhere-gpui/macos/Info.plist' -Raw)
$version = $info.SelectSingleNode('/plist/dict/key[.="CFBundleShortVersionString"]/following-sibling::*[1]').InnerText
if (!$version) { throw 'The source release version is missing.' }
[ordered]@{
    channel = 'release'
    commit = $commit
    architecture = 'x64'
    version = $version
    signing = 'Authenticode (timestamped)'
    installer_sha256 = $installerHash
    executable_sha256 = (Get-FileHash $Executable -Algorithm SHA256).Hash.ToLowerInvariant()
} | ConvertTo-Json |
    Set-Content -LiteralPath "$output/package-provenance-windows-x64.json" -Encoding utf8
