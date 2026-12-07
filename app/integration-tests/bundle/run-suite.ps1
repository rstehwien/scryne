# Runs the integration suite from this test bundle, with no Rust toolchain:
# every test executable in tests\, against bin\'s scry.exe and scryned.exe
# (or the directory SCRYNE_TEST_BIN names, as rows.ps1 -Suite sets it),
# reading the bundle's copy of the repository's files (SCRYNE_TEST_ROOT).
# Arguments go to each executable: a test name to filter by, --nocapture,
# --list. SCRYNE_TEST_REQUIRE passes through. Exit status 0 when every one
# passed.
#
#   powershell -ExecutionPolicy Bypass -File run-suite.ps1 [<test executable arguments>]
#   rows.ps1 -Suite <bundle>\run-suite.ps1 <bin>

$here = $PSScriptRoot
function Get-Absolute([string]$path) {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($path)
}
if (-not $env:SCRYNE_TEST_BIN) { $env:SCRYNE_TEST_BIN = Join-Path $here 'bin' }
if (-not $env:SCRYNE_TEST_ROOT) { $env:SCRYNE_TEST_ROOT = Join-Path $here 'repo' }
$env:SCRYNE_TEST_BIN = Get-Absolute $env:SCRYNE_TEST_BIN
$env:SCRYNE_TEST_ROOT = Get-Absolute $env:SCRYNE_TEST_ROOT

"SCRYNE_TEST_BIN=$env:SCRYNE_TEST_BIN"
"SCRYNE_TEST_ROOT=$env:SCRYNE_TEST_ROOT"
"SCRYNE_TEST_REQUIRE=$env:SCRYNE_TEST_REQUIRE"
$tests = @(Get-ChildItem -Path (Join-Path $here 'tests') -Filter '*.exe' | Sort-Object Name)
if ($tests.Count -eq 0) {
    "no test executables in $(Join-Path $here 'tests')"
    exit 1
}
$failed = @()
# Where cargo test runs them: the crate's directory.
Push-Location (Join-Path $env:SCRYNE_TEST_ROOT 'app\integration-tests')
try {
    foreach ($test in $tests) {
        "== $($test.Name)"
        & $test.FullName @args
        if ($LASTEXITCODE -ne 0) { $failed += $test.Name }
    }
} finally {
    Pop-Location
}
if ($failed.Count -gt 0) {
    "FAILED: $($failed -join ' ')"
    exit 1
}
"all $($tests.Count) test executables passed"
exit 0
