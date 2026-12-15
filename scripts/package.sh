#!/usr/bin/env bash
# Build a single, offline Linux installer. No privileged operations.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ${1:-} != --use-built ]]; then cargo build --locked --release --bins; fi
build=${CARGO_TARGET_DIR:-target}/release
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage"/{bin,assets,scripts} target/dist
cp "$build"/{ruby-notes,ruby-notes-mcp} "$stage/bin/"
cp assets/{icon-256.png,*-OFL.txt} "$stage/assets/"
cp scripts/{install,uninstall}.sh "$stage/scripts/"
cp LICENSE ruby-notes.desktop "$stage/"
cd target/dist
name="Ruby-Notes-Linux-$(uname -m).run"
cat > "$name" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
start=$(LC_ALL=C awk '/^__ARCHIVE__$/ { print NR+1; exit }' "$0")
tail -n +"$start" "$0" | tar -xzf - -C "$work"
bash "$work/scripts/install.sh" "$@"
exit 0
__ARCHIVE__
STUB
tar -czf - -C "$stage" . >> "$name"
chmod 755 "$name"
sha256sum "$name" | tee "$name.sha256"
