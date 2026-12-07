#!/usr/bin/env bash
# Runs the integration suite from this test bundle, with no Rust toolchain:
# every test executable in tests/, against bin/'s scry and scryned (or the
# directory SCRYNE_TEST_BIN names, as rows.sh --suite sets it), reading the
# bundle's copy of the repository's files (SCRYNE_TEST_ROOT). Arguments go
# to each executable: a test name to filter by, --nocapture, --list.
# SCRYNE_TEST_REQUIRE passes through. Exit status 0 when every one passed.
#
#   run-suite.sh [<test executable arguments>]
#   rows.sh --suite <bundle>/run-suite.sh <bin>

set -u
here=$(cd "$(dirname "$0")" && pwd -P)
absolute() { case $1 in /*) printf '%s\n' "$1" ;; *) printf '%s\n' "$PWD/$1" ;; esac; }
SCRYNE_TEST_BIN=$(absolute "${SCRYNE_TEST_BIN:-$here/bin}")
SCRYNE_TEST_ROOT=$(absolute "${SCRYNE_TEST_ROOT:-$here/repo}")
export SCRYNE_TEST_BIN SCRYNE_TEST_ROOT
# An artifact downloaded as a zip loses the executable bit.
chmod +x "$here"/tests/* "$here/bin/scry" "$here/bin/scryned" 2>/dev/null

echo "SCRYNE_TEST_BIN=$SCRYNE_TEST_BIN"
echo "SCRYNE_TEST_ROOT=$SCRYNE_TEST_ROOT"
echo "SCRYNE_TEST_REQUIRE=${SCRYNE_TEST_REQUIRE:-}"
# Where cargo test runs them: the crate's directory.
cd "$SCRYNE_TEST_ROOT/app/integration-tests" || exit 1
failed="" ran=0
for test in "$here"/tests/*; do
    name=$(basename "$test")
    echo "== $name"
    ran=$((ran + 1))
    "$test" "$@" || failed="$failed $name"
done
if [ "$ran" -eq 0 ]; then
    echo "no test executables in $here/tests"
    exit 1
fi
if [ -n "$failed" ]; then
    echo "FAILED:$failed"
    exit 1
fi
echo "all $ran test executables passed"
