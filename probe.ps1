param($Rust='1.99.1',$SourceRoot=$PSScriptRoot)
$ErrorActionPreference='Stop'
Set-Location $SourceRoot
$env:PATH="$HOME\.cargo\bin;$env:PATH"
$env:CARGO_HOME="$PSScriptRoot\probe-cache"
$env:CARGO_TARGET_DIR="$PSScriptRoot\probe-target"
foreach($kind in 'baseline','patched'){
    $dir="probe-$kind"
    New-Item $dir -ItemType Directory -Force | Out-Null
    Copy-Item "$PSScriptRoot/bench.rs" $dir
    @"
[package]
name = "bench-$kind"
version = "0.1.0"
edition = "2021"
[[bin]]
name = "bench-$kind"
path = "bench.rs"
[dependencies]
crossterm = { path = "../$kind", features = ["event-stream"] }
winapi = { version = "0.3.9", features = ["consoleapi","processenv","winbase","wincon","impl-default"] }
"@ | Set-Content "$dir\Cargo.toml" -Encoding ASCII
    if($kind -eq 'patched'){Copy-Item probe-baseline\Cargo.lock $dir}
    cargo "+$Rust" build -j 3 --manifest-path "$dir\Cargo.toml" --release
    if($LASTEXITCODE){throw "bench build $kind"}
}
