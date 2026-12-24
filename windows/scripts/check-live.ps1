# The queue against a real Segno: a test server only. Prints no password. Makes no sound. After check-windows.ps1, which
# builds it. Set $env:SEGNO_APP_SIGN_IN to user@address, $env:SEGNO_APP_PASSWORD_FILE to a file with the password that only you can
# read, and $env:SEGNO_APP_TEST_SERVERS to the server's host, unless it is this computer.
$ErrorActionPreference = 'Stop'
if ($env:SEGNO_APP_SIGN_IN -notmatch '^(.+)@([^@]+)$') { throw 'set SEGNO_APP_SIGN_IN to user@address of a test server' }
$user, $address = $Matches[1], $Matches[2]
if (-not $env:SEGNO_APP_PASSWORD_FILE) { throw 'set SEGNO_APP_PASSWORD_FILE to a file with the password' }
$password = (Get-Content $env:SEGNO_APP_PASSWORD_FILE -Raw).Trim()
$env:SEGNO_APP_LIVE = "${user}:$password@$address"
try {
    & "$PSScriptRoot\..\Segno.Tests\bin\Debug\net10.0-windows10.0.26100.0\Segno.Tests.exe" -class Segno.Tests.LiveTests
    if ($LASTEXITCODE) { throw 'the live test' }
}
finally { Remove-Item Env:SEGNO_APP_LIVE }
