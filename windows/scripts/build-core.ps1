# Builds the shared core for Segno for Windows and writes its C# binding. -Release: for the release build.
# Needs Rust, uniffi-bindgen-cs (the command is in the README) and libmpv from build-libmpv.sh.
param([switch]$Release)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\..\.."
$kind = if ($Release) { 'release' } else { 'debug' }
[string[]]$options = if ($Release) { '--release' }
Push-Location $root
$flags = $env:CARGO_ENCODED_RUSTFLAGS
$compiler = $env:CL
try {
    if ($Release) {
        $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
        $env:CARGO_ENCODED_RUSTFLAGS = @(
            # Microsoft's C runtime goes into the DLL: not every PC has it (REQ-QLT-07).
            '-Ctarget-feature=+crt-static'
            # The DLL names its debug file without a folder, and the crates' error messages their source files without this
            # computer's (scripts/release-flags on the other systems).
            '-Clink-arg=/PDBALTPATH:%_PDB%'
            "--remap-path-prefix=$(rustc --print sysroot)=/rust"
            "--remap-path-prefix=$cargo=/cargo"
            "--remap-path-prefix=$root=/segno-desktop"
        ) -join [char]0x1f
        # The same for the C in the crates, by the compiler's own variable. They are compiled by the folder's short name too.
        # Cargo does not notice a change here: cargo clean --release -p aws-lc-sys.
        $short = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($cargo).ShortPath
        $env:CL = "$compiler /d1trimfile:`"$cargo\\`" /d1trimfile:`"$short\\`"".Trim()
        # On ARM64 aws-lc-sys is compiled by clang-cl, which reads that variable too but has another option for it.
        if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') {
            $env:CL += " `"/clang:-ffile-prefix-map=$cargo\=`" `"/clang:-ffile-prefix-map=$short\=`""
        }
    }
    # Dependencies are fetched by their lock file only. What cargo says goes to stderr.
    $ErrorActionPreference = 'Continue'
    cargo build --quiet --locked -p segno-client-ffi @options
    if ($LASTEXITCODE) { throw 'the core does not build' }
    # Its hint about an absent code formatter does not matter: nobody reads the file.
    uniffi-bindgen-cs "target\$kind\segno_client_ffi.dll" --library --config segno-client-ffi\uniffi.toml `
        --out-dir windows\.build\generated 2>$null | Out-Null
    if ($LASTEXITCODE) { throw 'the binding could not be written' }
}
finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags
    $env:CL = $compiler
    Pop-Location
}
