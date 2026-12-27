param([string]$Id,[string]$Stage,[int]$Jobs=3,[switch]$Prepared)
$ErrorActionPreference='Stop'
if($Id -notmatch '^(\d+\.\d+\.\d+)\.\d+$'){throw 'Invalid version'}
$tag="rust-v$($Matches[1])"
$repo=Split-Path $PSScriptRoot
$root=Join-Path $repo .local
New-Item $root -ItemType Directory -Force | Out-Null
$mac=$IsMacOS -eq $true
$env:PATH=(Join-Path $HOME '.cargo/bin')+[IO.Path]::PathSeparator+$env:PATH
if(!$env:CI -and !$mac){
    (Get-Process -Id $PID).PriorityClass='BelowNormal'
    if((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory -lt 10MB){throw 'Deferred: need 10 GiB available memory'}
    if((Get-PSDrive (Get-Item $root).PSDrive.Name).Free -lt 18GB){throw 'Deferred: need 18 GiB free disk'}
}
function Invoke-GitChecked {
    & git @args
    if($LASTEXITCODE){throw "git failed: $args"}
}
function Set-Patch($tree,$file,$equivalent){
    $sub=if($file -eq "routing.patch"){"common"}else{"windows"}
    $patch=Join-Path $repo "patches/$sub/$file"
    if($equivalent){return "$file upstream"}
    git -C $tree apply --reverse --check --quiet $patch
    if(!$LASTEXITCODE){return "$file already present"}
    Invoke-GitChecked -C $tree apply --check $patch
    Invoke-GitChecked -C $tree apply $patch
    "$file applied"
}
$source=if($Prepared){$root}else{Join-Path $root "sources/$Id"}
New-Item $source,$Stage -ItemType Directory -Force | Out-Null
Set-Location $source
if(!(Test-Path upstream)){
    Invoke-GitChecked clone --quiet --depth 1 --branch $tag https://github.com/openai/codex.git upstream
}
$commit=Invoke-GitChecked -C upstream rev-parse HEAD
if($commit -ne (Invoke-GitChecked -C upstream rev-list -1 $tag)){throw 'tag mismatch'}
$manifest=Get-Content upstream/codex-rs/rust-toolchain.toml -Raw
if($manifest -notmatch 'channel = "(\d+\.\d+\.\d+)"'){throw 'unknown compiler'}
$rust=$Matches[1]
rustup toolchain install $rust --profile minimal --no-self-update
if($LASTEXITCODE){throw 'toolchain'}
$patches=@("$tag $commit Rust $rust")
$patches+=Set-Patch upstream routing.patch $false
Copy-Item "$repo/patches/common/routing.rs" upstream/codex-rs/codex-api/src/routing.rs -Force
$lock=Get-Content upstream/codex-rs/Cargo.lock -Raw
if($lock -notmatch 'openai-oss-forks/crossterm\?rev=([0-9a-f]{40})#\1'){throw 'unknown crossterm source'}
$rev=$Matches[1]
$patches+="crossterm $rev"
if(!$mac){
    $patches+=Set-Patch upstream dispatch.patch $false
    if(!(Test-Path baseline)){
        Invoke-GitChecked init -q baseline
        Invoke-GitChecked -C baseline fetch --quiet --depth 1 https://github.com/openai-oss-forks/crossterm.git $rev
        Invoke-GitChecked -C baseline checkout --quiet --detach $rev
    }
    if(!(Test-Path patched)){Invoke-GitChecked clone --quiet --local baseline patched}
    foreach($d in 'baseline','patched'){if((Invoke-GitChecked -C $d rev-parse HEAD) -ne $rev){throw 'wrong crossterm revision'}}
    $win=Get-Content patched/src/event/source/windows.rs -Raw
    $equiv=($win -match 'ReadConsoleInputW\(' -and $win -notmatch 'read_single_input_event' -and $win -match 'push_record\(InputRecord::from\(\*record\), vt\)')
    $patches+=Set-Patch patched native.patch $equiv
    $patches+=Set-Patch patched vt.patch $false
    & "$PSScriptRoot/probe.ps1" $rust $source
    Set-Location $source
    cargo "+$rust" test --manifest-path patched/Cargo.toml -j 2 --release --lib --features event-stream event::sys::windows
    if($LASTEXITCODE){throw 'crossterm tests'}
    Copy-Item "$root/probe-target/release/bench-*.exe" $Stage
    Remove-Item Env:CARGO_HOME -ErrorAction SilentlyContinue
    $target='x86_64-pc-windows-msvc'
}else{
    $target='aarch64-apple-darwin'
    Copy-Item "$repo/tests/bench-vt" $Stage
    chmod +x "$Stage/bench-vt"
}
& "$PSScriptRoot/build.ps1" -Jobs $Jobs -Patched:(!$mac) -SourceRoot $source
Set-Location $source
$ext=if($mac){''}else{'.exe'}
$bins='codex','codex-code-mode-host','codex-exec-server','codex-responses-api-proxy','codex-app-server'
if(!$mac){$bins+=@('codex-windows-sandbox-setup','codex-windows-sandbox-service','codex-command-runner')}
foreach($bin in $bins){Copy-Item "$root/target/$target/release/$bin$ext" $Stage}
Copy-Item upstream/LICENSE,upstream/NOTICE,"$repo/docs/THIRD_PARTY.md" $Stage
if(!$mac){Copy-Item patched/LICENSE "$Stage/CROSSTERM-LICENSE"}
$Id | Set-Content "$Stage/version" -Encoding ASCII
$patches | Set-Content "$Stage/patches.txt" -Encoding ASCII
& "$Stage/codex$ext" --version
if($LASTEXITCODE){throw 'CLI failed'}
& "$Stage/codex$ext" --help | Out-Null
if($LASTEXITCODE){throw 'help failed'}
