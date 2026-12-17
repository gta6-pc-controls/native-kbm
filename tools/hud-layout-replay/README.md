# HUD layout offline replay

This standalone Rust harness preserves the tested horizontal layout math separately from the runtime integration. It has no dependencies on the launcher, game binary, assets, or GPU, and is not linked into the application.

It covers both key/text orders, shared visible edges, mixed-pass rejection, clipping/safe-area fallback, native row spacing, and projection math. These tests validate the calculations with fixed inputs; they do not validate where the game obtains coordinates or what it finally draws. Runtime alignment changes, vertical alignment, and final-frame probes are intentionally not included.

Run from the repository root in PowerShell:

~~~powershell
$test = Join-Path $env:TEMP 'larp-hud-layout-replay-tests.exe'
rustc --edition=2024 --test tools/hud-layout-replay/replay.rs -o $test
if ($LASTEXITCODE -eq 0) { & $test }
~~~
