# Builds the release of Segno for Windows for this computer's architecture: .NET, the Windows App SDK, the core and
# libmpv beside Segno.exe, trimmed, so there is nothing to install first. Then a zip and an installer (installer\Segno.iss,
# Inno Setup 6), in windows\.build\release\<version>\. The version is the one in Cargo.toml.
# Needs what build-core.ps1 needs. -NoInstaller: the folder and the zip only.
# -Development: the same build, but as a development build (REQ-QLT-05), to check on a test server. The folder only.
param([switch]$NoInstaller, [switch]$Development)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }
$version = (Select-String "$root\..\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
if (-not (Test-Path "$root\.build\libmpv$(if ($arch -eq 'arm64') { '-arm64' })\dist\libmpv-2.dll")) {
    throw 'Build libmpv first: scripts/build-libmpv.sh'
}
$release = "$root\.build\release\$version"
$folder = if ($Development) { "$root\.build\release\development" } else { "$release\$arch" }
if (Get-Process Segno -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$folder\Segno.exe" }) {
    throw "The app is running from ${folder}: quit it first."
}
if (git -C $root status --porcelain) { Write-Warning 'There are uncommitted changes: the build has them, but names the last commit.' }

# Only what this script made is in there.
if (Test-Path $folder) { Remove-Item $folder -Recurse -Force }
& "$PSScriptRoot\build-core.ps1" -Release
# Compiled as one image with .NET itself: apart, .NET still compiles twice as much at every start.
dotnet publish "$root\Segno" -c Release -r "win-$arch" -p:Platform=$arch --self-contained true -p:AppRelease=true `
    -p:AppDevelopment=$Development -p:PublishTrimmed=true -p:PublishReadyToRun=true `
    -p:PublishReadyToRunComposite=true -p:DebugType=none -o $folder -v quiet -nologo
if ($LASTEXITCODE) { throw 'dotnet publish failed' }

# Not needed at run time: .NET's debugger support and other garbage collectors, metadata for compilers, WebView2, and
# WinUI's own words in other languages.
$unneeded = 'mscordaccore*.dll', 'mscordbi.dll', 'Microsoft.DiaSymReader.Native.*.dll', 'createdump.exe', 'clrgc.dll',
    'clrgcexp.dll', '*.winmd', 'Microsoft.Web.WebView2.*', 'WebView2Loader.dll'
foreach ($pattern in $unneeded) { Get-ChildItem $folder -Filter $pattern -File | Remove-Item -Force }
Get-ChildItem $folder -Directory | Where-Object Name -NotIn 'Assets', 'Licenses', 'en-us', 'Microsoft.UI.Xaml' |
    Where-Object { Get-ChildItem $_.FullName -Recurse -File -Filter *.mui } | Remove-Item -Recurse -Force
# The licences of what is in the package. libmpv's own are there already.
$licences = "$folder\Licenses"
foreach ($own in 'LICENSE', 'NOTICE') { Copy-Item "$root\..\$own" "$licences\$own.txt" }
Copy-Item "$root\Support\Licenses\FluentUI-System-Icons-MIT.txt" $licences
$packages = "$env:USERPROFILE\.nuget\packages"
$runtime = (Get-Content "$folder\Segno.runtimeconfig.json" -Raw | ConvertFrom-Json).runtimeOptions.includedFrameworks[0].version
$used = @((Get-Content "$root\Segno\obj\project.assets.json" -Raw | ConvertFrom-Json).libraries.PSObject.Properties.Value.path) +
    "microsoft.netcore.app.runtime.win-$arch/$runtime"
foreach ($package in $used | Where-Object { $_ -notmatch 'webview2|buildtools|illink' }) {
    Get-ChildItem "$packages\$package" -File | Where-Object Name -Match '^(licen[sc]e|notice|third-?party-?notices)' |
        ForEach-Object { Copy-Item $_.FullName "$licences\$($package.Split('/')[0])-$($_.BaseName).txt" }
}
Push-Location "$root\.."
try {
    $sources = @{}
    (cargo metadata --format-version 1 --locked | ConvertFrom-Json).packages |
        ForEach-Object { $sources["$($_.name) v$($_.version)"] = Split-Path $_.manifest_path }
    Copy-Item "$(rustc --print sysroot)\share\doc\rust\COPYRIGHT-library.html" "$licences\Rust-library.html"
    # Linux and the Mac do the same in scripts/crate-licences.
    cargo tree --locked -p segno-client-ffi -e normal --prefix none -f '{p}|{l}|{r}' |
        ForEach-Object { $_ -replace ' \(\*\)$', '' -replace '^(\S+ v[^\s|]+)[^|]*', '$1' } |
        Sort-Object -Unique | Where-Object { $_ -notmatch '^segno-' } | ForEach-Object {
            $name, $licence, $source = $_.Split('|')
            if (-not $source) { $source = "https://crates.io/crates/$($name.Split(' ')[0])" }
            "==== $name, $licence", "Source: $source"
            Get-ChildItem $sources[$name] -File | Where-Object Name -Match '^(licen[sc]e|copying|notice)' | Get-Content
        } | Out-File "$licences\Rust-crates.txt" -Encoding utf8
}
finally { Pop-Location }

# No folder of the computer that built it, as text of one or two bytes a letter (scripts/check-paths on the other systems).
$latin = [Text.Encoding]::GetEncoding(28591)
$short = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($env:USERPROFILE).ShortPath
$own = "$env:USERPROFILE\", "$short\", "$(Split-Path $root)\", "\Users\$env:USERNAME\", "/home/$env:USERNAME/" | ForEach-Object {
    $letters = foreach ($letter in $_.ToCharArray()) {
        if ($letter -in '\', '/') { '(?:[\\/]\x00?)+' }
        elseif ([int]$letter -lt 128) { [regex]::Escape($letter) + '\x00?' }
        else {
            # In UTF-8 it is two bytes or more, and not those of UTF-16.
            $forms = [Text.Encoding]::UTF8, [Text.Encoding]::Unicode |
                ForEach-Object { [regex]::Escape($latin.GetString($_.GetBytes([string]$letter))) }
            "(?:$($forms -join '|'))"
        }
    }
    -join $letters
}
$own = [regex]::new($own -join '|', 'IgnoreCase, CultureInvariant')
$wrong = Get-ChildItem $folder -Recurse -File | ForEach-Object {
    $found = $own.Matches($latin.GetString([IO.File]::ReadAllBytes($_.FullName)))
    if ($found.Count) { "$($_.Name): $($found.Count) times, first $($found[0].Value -replace '\x00')" }
}
if ($wrong) {
    throw "The app holds folders of this computer:`n$($wrong -join "`n")`n" +
        'If it is segno_client_ffi.dll, an older build may be the reason: cargo clean --release -p aws-lc-sys'
}

$size = [math]::Round((Get-ChildItem $folder -Recurse -File | Measure-Object Length -Sum).Sum / 1MB)
"Segno ${version}: $folder ($size MB)"
if ($Development) { return }

$zip = "$release\segno-windows-$version-$arch.zip"
Compress-Archive "$folder\*" $zip -CompressionLevel Optimal -Force
"zip: $zip ($([math]::Round((Get-Item $zip).Length / 1MB)) MB)"
if ($NoInstaller) { return }
$iscc = "$env:LOCALAPPDATA\Programs", ${env:ProgramFiles(x86)}, $env:ProgramFiles | ForEach-Object { "$_\Inno Setup 6\ISCC.exe" } |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'The installer needs Inno Setup 6. -NoInstaller leaves it out.' }
& $iscc /Q "/DAppVersion=$version" "/DArch=$arch" "/DSourceDir=$folder" "/DOutputDir=$release" "$root\installer\Segno.iss"
if ($LASTEXITCODE) { throw 'Inno Setup failed' }
"installer: $release\segno-windows-$version-$arch-setup.exe"
