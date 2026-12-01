$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

$output = 'build/windows-release'
$installer = "$output/Anywhere-windows-x64.msi"
$archive = "$output/Anywhere-windows-x64.zip"
$scratch = Join-Path $output ([System.IO.Path]::GetRandomFileName())
try {
    Expand-Archive -LiteralPath $archive -DestinationPath $scratch
    $executable = "$scratch/Anywhere/Anywhere.exe"
    foreach ($path in @($installer, $executable)) {
        $signature = Get-AuthenticodeSignature -LiteralPath $path
        if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate) {
            throw "Expected a trusted, timestamped Authenticode signature for ${path}: $($signature.Status)"
        }
    }

    $archiveHash = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    $expected = (Get-Content "$archive.sha256" -Raw).Split(' ')[0]
    if ($archiveHash -ne $expected) {
        throw 'Signed portable ZIP checksum mismatch.'
    }
    $installerHash = (Get-FileHash $installer -Algorithm SHA256).Hash.ToLowerInvariant()
    "$installerHash  Anywhere-windows-x64.msi`n" |
        Set-Content -LiteralPath "$installer.sha256" -NoNewline -Encoding ascii

    $commit = git rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or ($env:GITHUB_SHA -and $commit -ne $env:GITHUB_SHA)) {
        throw 'The checkout does not match the workflow source commit.'
    }
    [ordered]@{
        commit = $commit
        architecture = 'x64'
        signing = 'Authenticode (timestamped)'
        installer_sha256 = $installerHash
        archive_sha256 = $archiveHash
        executable_sha256 = (Get-FileHash $executable -Algorithm SHA256).Hash.ToLowerInvariant()
    } | ConvertTo-Json | Set-Content -LiteralPath "$output/package-provenance-windows-x64.json" -Encoding utf8
} finally {
    if (Test-Path -LiteralPath $scratch) {
        Remove-Item -LiteralPath $scratch -Recurse -Force
    }
}
