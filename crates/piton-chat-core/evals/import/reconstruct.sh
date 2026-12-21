#!/bin/sh
# Measures the fidelity of an import with the configured model. It costs money
# and needs the network, so no test suite runs it.
#
#   crates/piton-chat-core/evals/import/reconstruct.sh path/to/piton [work directory]
#
# 1. Import a fresh copy of the fixture.
# 2. Give a fresh implementer only the generated specification. bubblewrap
#    hides this repository, the copy and the saved sessions.
# 3. Compare both programs on inputs that the import did not see.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../.." && pwd)
piton=$(realpath "$1")
work=${2:-$(mktemp -d)}
mkdir -p "$work/hidden" "$work/rebuild/ws" "$work/rebuild/data"
work=$(cd "$work" && pwd)

cp -r "$repo/crates/piton-chat-core/fixtures/takeaway" "$work/hidden/original"
cp -r "$repo/crates/piton-chat-core/fixtures/takeaway" "$work/hidden/imported"
files() { (cd "$1" && find . -type f ! -path './.piton/*' ! -path './spec/*' ! -name piton.config.pi -exec sha256sum {} + | sort -k2); }
files "$work/hidden/imported" > "$work/hidden/before"

(cd "$work/hidden/imported" && PITON_CHAT_DATA="$work/hidden/data" "$piton" chat --approve \
    --print "Import this whole project into Piton." > "$work/import.txt" 2> "$work/import.log")
files "$work/hidden/imported" > "$work/hidden/after"
cmp "$work/hidden/before" "$work/hidden/after"
"$piton" check "$work/hidden/imported"

cp -r "$work/hidden/imported/spec" "$work/hidden/imported/piton.config.pi" "$work/rebuild/ws/"
cp "$piton" "$work/rebuild/piton"
bwrap --dev-bind / / --tmpfs "$repo" --tmpfs "$work/hidden" --die-with-parent \
    --chdir "$work/rebuild/ws" env PITON_CHAT_DATA="$work/rebuild/data" \
    "$work/rebuild/piton" chat --approve --spec-only=off \
    --print "Implement the whole application as the specification says it, so that cargo build works. Do not change the specification." \
    > "$work/rebuild.txt" 2> "$work/rebuild.log"

(cd "$work/hidden/original" && cargo build -q)
(cd "$work/rebuild/ws" && cargo build -q)
python3 -I "$here/heldout.py" "$work/hidden/original/target/debug/takeaway" "$work/rebuild/ws/target/debug/takeaway"
echo "Everything is in $work"
