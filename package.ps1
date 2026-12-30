# Builds the ZIP for the rustyfiles add-on store, with rustymeter.exe at its top level, and the entry for its addons.json with the
# ZIP's size and SHA-256. The release workflow runs this; run it yourself to look at the result.
param([string]$Repo = $env:GITHUB_REPOSITORY)
$ErrorActionPreference = 'Stop'
$v = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
cargo build --release --locked --bins
if ($LASTEXITCODE -ne 0) { throw 'the build failed' }
New-Item -ItemType Directory -Force dist | Out-Null
$zip = "dist/rustymeter-$v-x64.zip"
$built = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
Compress-Archive -Force -DestinationPath $zip -Path "$built/release/rustymeter.exe", "$built/release/rustymeter-cli.exe", LICENSE, THIRD-PARTY-NOTICES.md, README.md
$entry = Get-Content -Raw -Encoding utf8 docs/addons-entry.json
$entry = $entry.Replace('{version}', $v).Replace('{repo}', $Repo).Replace('{author}', ($Repo -split '/')[0])
$entry = $entry.Replace('{sha256}', (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()).Replace('"{size}"', (Get-Item $zip).Length)
[IO.File]::WriteAllText("$PWD/dist/addons-entry.json", $entry)
$entry
