param([switch]$Local,[switch]$Uninstall,[switch]$NoSchedule,[string]$Root="$env:LOCALAPPDATA\Programs\codex-fast")
$ErrorActionPreference='Stop'
if($Local){$repo=Split-Path $PSScriptRoot; $Root=Join-Path $repo .local}
$Root=[IO.Path]::GetFullPath($Root)
$bin=Join-Path $Root bin
$exe=Join-Path $bin codex-fast.exe
$old=[Environment]::GetEnvironmentVariable('Path','User')
if($Uninstall){
    if(!(Test-Path $exe)){throw 'Missing installation'}
    & $exe auto-off
    if($LASTEXITCODE){throw 'Could not remove task'}
    [Environment]::SetEnvironmentVariable('Path',(($old -split ';' | Where-Object {$_ -ne $bin}) -join ';'),'User')
    if(!$Local -and $Root -eq "$env:LOCALAPPDATA\Programs\codex-fast" -and (Test-Path "$Root/.codex-fast-install")){
        Remove-Item -LiteralPath $Root -Recurse -Force
    }else{"Source retained at $Root"}
    exit
}
New-Item $bin -ItemType Directory -Force | Out-Null
if($Local){
    $env:PATH="$HOME\.cargo\bin;$env:PATH"
    cargo build --manifest-path "$repo/Cargo.toml" --locked --release --target-dir "$Root/launcher-target"
    if($LASTEXITCODE){throw 'launcher build failed'}
    Copy-Item "$Root/launcher-target/release/codex-fast.exe" $exe -Force
    New-Item "$Root/source-mode" -ItemType File -Force | Out-Null
}else{
    $release=Invoke-RestMethod https://api.github.com/repos/le30r/codex-fast/releases/latest
    $asset=$release.assets | Where-Object name -eq 'codex-fast.exe'
    if(!$asset.digest -or $release.tag_name -notmatch '^fast-v\d+\.\d+\.\d+\.\d+$'){throw 'Invalid release'}
    Invoke-WebRequest -UseBasicParsing $asset.browser_download_url -OutFile "$exe.part"
    if("sha256:$((Get-FileHash "$exe.part").Hash)" -ne $asset.digest){throw 'Checksum mismatch'}
    Move-Item "$exe.part" $exe -Force
    New-Item "$Root/.codex-fast-install" -ItemType File -Force | Out-Null
}
& $exe update
if($LASTEXITCODE){throw 'Update failed'}
if($bin -notin ($old -split ';')){[Environment]::SetEnvironmentVariable('Path',"$old;$bin",'User')}
$env:PATH+=";$bin"
if(!$NoSchedule){& $exe auto-on;if($LASTEXITCODE){throw 'Scheduler failed'}}
& $exe doctor
