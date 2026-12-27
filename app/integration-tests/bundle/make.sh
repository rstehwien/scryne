#!/usr/bin/env bash
# Builds the integration-test bundle: everything a machine without a Rust
# toolchain needs to run the suite and the rows scripts against a build.
# CI makes one per OS beside its binaries; see docs/platform-testing.md,
# "The test bundle".
#
#   make.sh <out> [<bin>]
#
#   <out>   the bundle's directory, which must not exist yet
#   <bin>   the directory holding the scry and scryned to bundle
#           (app/target/release by default)
#
# The bundle:
#   bin/            scry, scryned and the WebAssembly client core (release)
#   tests/          the test executables of scryne-integration-tests, by name
#                   (release: without debug information they are a tenth the size)
#   repo/           the repository files the tests read, at their own paths:
#                   app/integration-tests/{fixtures,captures,platform,bundle},
#                   app/node, scripts/scryned-container.sh,
#                   scripts/tui-sandbox.{sh,ps1}, scripts/install.{sh,ps1},
#                   README.md and docs/getting-started.md, whose command
#                   lines tests/docs.rs parses, and the specs 017-020, 023 and 024, whose
#                   Values tables tests/captures.rs reads
#   run-suite.sh    (macOS, Linux) or run-suite.ps1 (Windows): the runner
#
# Run it from Git Bash on Windows. Needs cargo, jq and the
# wasm32-unknown-unknown target.

set -euo pipefail

usage() { sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'; }
[ $# -ge 1 ] && [ $# -le 2 ] || { usage >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd -P)
app=$(cd "$here/../.." && pwd -P)
repo=$(dirname "$app")
out=$1
bin=${2:-$app/target/release}
if [ -e "$out" ]; then
    echo "make.sh: $out exists" >&2
    exit 2
fi
for tool in cargo jq; do
    command -v "$tool" >/dev/null || { echo "make.sh: needs $tool" >&2; exit 2; }
done
case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) exe=.exe runner=run-suite.ps1 ;;
    *) exe="" runner=run-suite.sh ;;
esac

# A path cargo printed, as this shell names it.
local_path() {
    if command -v cygpath >/dev/null; then cygpath -u "$1"; else printf '%s\n' "$1"; fi
}

mkdir -p "$out/bin" "$out/tests" "$out/repo/app/integration-tests" "$out/repo/scripts" "$out/repo/docs" "$out/repo/specs"
out=$(cd "$out" && pwd -P)
bin=$(cd "$bin" && pwd -P)
for program in scry scryned; do
    cp "$bin/$program$exe" "$out/bin/"
done

cd "$app"
core=$(cargo build --quiet --release -p scryne-client --target wasm32-unknown-unknown --message-format=json \
    | jq -r 'select(.reason == "compiler-artifact" and .target.name == "scryne_client")
             | .filenames[] | select(endswith(".wasm"))')
[ -n "$core" ] || { echo "make.sh: cargo built no scryne_client.wasm" >&2; exit 1; }
cp "$(local_path "$core")" "$out/bin/"

cargo test --quiet --release --no-run -p scryne-integration-tests --message-format=json \
    | jq -r 'select(.reason == "compiler-artifact" and .profile.test and .executable != null)
             | "\(.target.name)\t\(.executable)"' \
    | while IFS=$'\t' read -r name path; do
        cp "$(local_path "$path")" "$out/tests/$name$exe"
    done
count=$(find "$out/tests" -type f | wc -l | tr -d ' ')
[ "$count" -gt 0 ] || { echo "make.sh: cargo named no test executables" >&2; exit 1; }

cp -R integration-tests/fixtures integration-tests/captures integration-tests/platform integration-tests/bundle \
    "$out/repo/app/integration-tests/"
cp -R node "$out/repo/app/"
cp "$repo/scripts/scryned-container.sh" "$repo/scripts/tui-sandbox.sh" "$repo/scripts/tui-sandbox.ps1" \
    "$repo/scripts/install.sh" "$repo/scripts/install.ps1" "$out/repo/scripts/"
cp "$repo/README.md" "$out/repo/"
cp "$repo/docs/getting-started.md" "$out/repo/docs/"
cp "$repo/specs/017-visual-design-spec.md" "$repo/specs/018-navigator-spec.md" \
    "$repo/specs/019-arrangement-spec.md" "$repo/specs/020-editing-spec.md" \
    "$repo/specs/023-previews-spec.md" "$repo/specs/024-markdown-spec.md" "$out/repo/specs/"
cp "$here/$runner" "$out/"
echo "bundled $count test executables, scry and scryned from $bin, in $out"
