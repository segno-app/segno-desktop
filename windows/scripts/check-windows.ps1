# Everything a commit to Segno for Windows must pass. Silent, and without a server.
# Needs what build-core.ps1 needs, and ffmpeg on the PATH for the player's tests.
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\..\.."
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }
$libmpv = if ($arch -eq 'arm64') { 'libmpv-arm64' } else { 'libmpv' }
if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
    throw 'The checks need ffmpeg.exe on the PATH: https://ffmpeg.org/download.html#build-windows'
}
if (-not (Test-Path "$root\windows\.build\$libmpv\dist\libmpv-2.dll")) {
    throw 'The checks need libmpv. This builds it, in the MSYS2 shell: windows/scripts/build-libmpv.sh'
}
Push-Location $root
try {
    # Colour is decided in the core and applied in one place of the app (REQ-COL-04).
    $own = Get-ChildItem windows\Segno -Recurse -Include *.cs, *.xaml |
        Where-Object FullName -NotMatch '\\(bin|obj|Themes)\\|\\App\.xaml$' |
        Select-String '#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?\b|FromArgb\(|\bColors\.(?!Transparent\b)|Color="(?!Transparent"|\{)'
    if ($own) { $own; throw 'colour belongs into windows\Segno\Themes' }
    $prints = Get-ChildItem windows\Segno, windows\Segno.Tests -Recurse -Include *.cs |
        Where-Object FullName -NotMatch '\\(bin|obj)\\' |
        Select-String '\bConsole\.|\b(Debug|Trace)\.(Write|Print|Trace)|OutputDebugString'
    if ($prints) { $prints; throw 'log through Segno.Core.Log' }
    & "$PSScriptRoot\build-core.ps1"
    $env:PATH = "$root\windows\.build\$libmpv\dist;$env:PATH"
    $ErrorActionPreference = 'Continue'
    $core = @('-p', 'segno-client', '-p', 'segno-player-mpv', '-p', 'segno-client-ffi')
    # Beside the core's checks: nothing in it is shared with them.
    $log = "$root\windows\.build\app-build.log"
    $app = Start-Process dotnet "build windows\Segno -v quiet -nologo -p:Platform=$arch" -NoNewWindow -PassThru -RedirectStandardOutput $log
    $null = $app.Handle # else its exit code is lost
    cargo fmt --all --check
    if ($LASTEXITCODE) { throw 'format' }
    cargo clippy --quiet --locked @core --all-targets -- -D warnings
    if ($LASTEXITCODE) { throw 'clippy' }
    cargo test --quiet --locked @core
    if ($LASTEXITCODE) { throw 'the core''s tests' }
    dotnet build windows\Segno.Tests -v quiet -nologo
    if ($LASTEXITCODE) { throw 'the C# tests do not build' }
    & windows\Segno.Tests\bin\Debug\net10.0-windows10.0.26100.0\Segno.Tests.exe
    if ($LASTEXITCODE) { throw 'the C# tests' }
    $app.WaitForExit()
    if ($app.ExitCode) { Get-Content $log; throw 'the app does not build' }
    'all checks passed'
}
finally { Pop-Location }
