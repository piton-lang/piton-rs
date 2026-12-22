#!/bin/sh
# Measures the fidelity of an import with the configured model. It costs money
# and needs the network, so no test suite runs it.
#
#   crates/piton-chat-core/evals/import/reconstruct.sh path/to/piton [work directory]
#
# AGENT is the coding agent that rebuilds the program. It gets the prompt of
# piton chat --build as its last argument, and must work without questions:
#
#   AGENT="codex exec --full-auto" crates/piton-chat-core/evals/import/reconstruct.sh target/release/piton
#
# 1. Import a fresh copy of the fixture.
# 2. Give the agent only the generated specification. bubblewrap hides this
#    repository, the copy and the saved sessions.
# 3. Compare both programs on inputs that the import did not see.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../.." && pwd)
piton=$(realpath "$1")
agent=${AGENT:?name the coding agent, such as AGENT="codex exec --full-auto"}
work=${2:-$(mktemp -d)}
mkdir -p "$work/hidden" "$work/rebuild/ws"
work=$(cd "$work" && pwd)

cp -r "$repo/crates/piton-chat-core/fixtures/takeaway" "$work/hidden/original"
cp -r "$repo/crates/piton-chat-core/fixtures/takeaway" "$work/hidden/imported"
files() { (cd "$1" && find . -type f ! -path './.git/*' ! -path './.piton/*' ! -path './spec/*' ! -name piton.config.pi -exec sha256sum {} + | sort -k2); }
# Piton Chat writes only in a git repository.
repository() {
    git -C "$1" init -q
    git -C "$1" config user.name eval
    git -C "$1" config user.email eval@example.invalid
    git -C "$1" add -A
    git -C "$1" commit -q -m start
}
repository "$work/hidden/imported"
files "$work/hidden/imported" > "$work/hidden/before"

(cd "$work/hidden/imported" && PITON_CHAT_DATA="$work/hidden/data" "$piton" chat --approve \
    --print "Import this whole project into Piton." > "$work/import.txt" 2> "$work/import.log")
files "$work/hidden/imported" > "$work/hidden/after"
cmp "$work/hidden/before" "$work/hidden/after"
"$piton" check "$work/hidden/imported"

cp -r "$work/hidden/imported/spec" "$work/hidden/imported/piton.config.pi" "$work/rebuild/ws/"
repository "$work/rebuild/ws"
cp "$piton" "$work/rebuild/piton"
prompt=$(cd "$work/rebuild/ws" && "$piton" chat --build "Make cargo build work.")
# shellcheck disable=SC2086 # AGENT is a command with its options.
bwrap --dev-bind / / --tmpfs "$repo" --tmpfs "$work/hidden" --die-with-parent \
    --chdir "$work/rebuild/ws" env PATH="$work/rebuild:$PATH" $agent "$prompt" \
    > "$work/rebuild.txt" 2> "$work/rebuild.log"

(cd "$work/hidden/original" && cargo build -q)
(cd "$work/rebuild/ws" && cargo build -q)
python3 -I "$here/heldout.py" "$work/hidden/original/target/debug/takeaway" "$work/rebuild/ws/target/debug/takeaway"
echo "Everything is in $work"
