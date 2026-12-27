param([int]$Jobs=4,[switch]$Patched,[string]$SourceRoot=$PSScriptRoot)
$ErrorActionPreference='Stop'
$root=Join-Path (Split-Path $PSScriptRoot) .local
Set-Location "$SourceRoot/upstream/codex-rs"
$mac=$IsMacOS -eq $true
$env:PATH=(Join-Path $HOME '.cargo/bin')+[IO.Path]::PathSeparator+$env:PATH
$env:CARGO_NET_GIT_FETCH_WITH_CLI='true'
$env:CARGO_PROFILE_RELEASE_LTO='off'
$env:CARGO_PROFILE_RELEASE_DEBUG='0'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
$env:CARGO_TARGET_DIR=Join-Path $root target
$env:LIBSQLITE3_FLAGS='SQLITE_DISABLE_INTRINSIC'
$env:STABLE_GIT_COMMIT=git rev-parse HEAD
$env:CMAKE_POLICY_VERSION_MINIMUM='3.5'
$env:CARGO_HTTP_TIMEOUT='180'
$env:CARGO_NET_RETRY='5'
$target='x86_64-pc-windows-msvc'
if($mac){$target='aarch64-apple-darwin'}
$rust=([regex]::Match((Get-Content rust-toolchain.toml -Raw),'channel = "(\d+\.\d+\.\d+)"')).Groups[1].Value
if(!$rust){throw 'Unknown toolchain'}
$version=([regex]::Match((Get-Content Cargo.lock -Raw),'name = "v8"\s+version = "([\d.]+)"')).Groups[1].Value
$cache=Join-Path $root "v8/$version"
New-Item $cache -ItemType Directory -Force | Out-Null
function Get-Verified($name,$manifest){
    $hash=(Get-Content $manifest | Where-Object { $_.EndsWith("  $name") }) -split ' ' | Select-Object -First 1
    $dest=Join-Path $cache $name
    if(!(Test-Path $dest)){
        $curl=if($mac){'/usr/bin/curl'}else{'curl.exe'}
        & $curl -qfsSL --retry 3 "https://github.com/openai/codex/releases/download/rusty-v8-v$version/$name" -o "$dest.tmp"
        if($LASTEXITCODE -or (Get-FileHash "$dest.tmp").Hash -ne $hash){throw "download $name"}
        Move-Item "$dest.tmp" $dest
    }
    if((Get-FileHash $dest).Hash -ne $hash){throw "hash $name"}
    $dest
}
$profileName="ptrcomp_sandbox_release_$target"
$manifest=Get-Verified "rusty_v8_$profileName.sha256" "..\third_party\v8\rusty_v8_$($version.Replace('.','_'))_release_manifests.sha256"
$archive=if($mac){"librusty_v8_$profileName.a.gz"}else{"rusty_v8_$profileName.lib.gz"}
$env:RUSTY_V8_ARCHIVE=Get-Verified $archive $manifest
$env:RUSTY_V8_SRC_BINDING_PATH=Get-Verified "src_binding_$profileName.rs" $manifest
$bins='codex','codex-code-mode-host','codex-exec-server','codex-responses-api-proxy','codex-windows-sandbox-setup','codex-windows-sandbox-service','codex-command-runner','codex-app-server'
if($mac){$bins=$bins | Where-Object {$_ -notmatch 'windows|command-runner'}}
$options=foreach($b in $bins){'--bin';$b}
$rev=([regex]::Match((Get-Content Cargo.lock -Raw),'rusty_v8.git\?rev=([0-9a-f]{40})#')).Groups[1].Value
if(!$rev){throw 'Unknown v8 dependency'}
# The release uses prebuilt, verified V8. Fetch the exact Rust tree without Chromium submodules.
$vendor=Join-Path $cache $rev
$src=Join-Path $vendor v8
if(!(Test-Path "$src\.cargo-checksum.json")){
    git init $src
    git -C $src fetch --depth 1 https://github.com/openai-oss-forks/rusty_v8.git $rev
    if($LASTEXITCODE){throw 'v8 fetch'}
    git -C $src checkout --detach $rev
    if($LASTEXITCODE){throw 'v8 checkout'}
    '{"files":{},"package":null}' | Set-Content "$src\.cargo-checksum.json" -Encoding ASCII
}
if((git -C $src rev-parse HEAD) -ne $rev -or (git -C $src status --porcelain --untracked-files=no)){throw 'v8 tree changed'}
@"
[source.codex-v8]
git = "https://github.com/openai-oss-forks/rusty_v8.git"
rev = "$rev"
replace-with = "prebuilt-v8"
[source.prebuilt-v8]
directory = '$vendor'
"@ | Set-Content "$cache\source.toml" -Encoding ASCII
$options+=@('--config',"$cache/source.toml")
if($Patched){
    "paths = ['$SourceRoot/patched']" | Set-Content "$cache/patched.toml" -Encoding ASCII
    $options+=@('--config',"$cache/patched.toml")
}
$ErrorActionPreference='Continue'
# Official release tags bump Cargo.toml while leaving local versions at 0.0.0.
cargo "+$rust" metadata --format-version 1 --no-deps | Out-Null
if($LASTEXITCODE){throw 'workspace metadata'}
cargo "+$rust" tree --config "$cache/source.toml" --target $target -p codex-cli --depth 0 2>&1 | ForEach-Object {"$_"}
if($LASTEXITCODE){throw 'lock preparation failed'}
$versionLine=(Select-String '^version = "' Cargo.toml | Select-Object -First 1).Line
git diff -- Cargo.lock | Where-Object { $_ -match '^[+-][^+-]' -and $_ -notin '-version = "0.0.0"',"+$versionLine" } | ForEach-Object {throw "unexpected dependency change $_"}
cargo "+$rust" build --target $target --release --locked -j $Jobs @options 2>&1 | ForEach-Object { "$_" }
if($LASTEXITCODE){throw 'cargo build failed'}
