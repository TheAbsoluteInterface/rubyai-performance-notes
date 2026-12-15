#!/usr/bin/env bash
# Shared by the source tree and the self-contained Linux installer.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ${1:-} == --help ]]; then
    echo 'Usage: install.sh [--no-desktop]   Install for this user, without sudo.'
    exit 0
fi
if (( $# > 1 )) || [[ $# == 1 && $1 != --no-desktop ]]; then
    echo 'Expected no arguments or --no-desktop.' >&2; exit 2
fi
if [[ -f Cargo.toml ]]; then
    echo 'Building Ruby Notes…'
    cargo build --locked --release --bins
    build="${CARGO_TARGET_DIR:-target}/release"
else
    build=bin
fi
# Refuse an incompatible binary before touching the installed copy.
"$build/ruby-notes" --version
bin=$HOME/.local/bin
data=${XDG_DATA_HOME:-$HOME/.local/share}
applications=$data/applications
icons=$data/icons/hicolor/256x256/apps
licenses=$data/ruby-notes/licenses
mkdir -p "$bin" "$applications" "$icons" "$licenses"
for app in ruby-notes ruby-notes-mcp; do
    install -m755 "$build/$app" "$bin/$app"
done
install -m755 scripts/uninstall.sh "$bin/ruby-notes-uninstall"
install -m644 LICENSE assets/*-OFL.txt "$licenses/"
install -m644 assets/icon-256.png "$icons/ruby-notes.png"
entry=$applications/ruby-notes.desktop
# Use an absolute, quoted executable even when ~/.local/bin isn't on the GUI PATH.
while IFS= read -r line; do
    case "$line" in
        Exec=ruby-notes*) printf 'Exec="%s/ruby-notes"%s\n' "$bin" "${line#Exec=ruby-notes}" ;;
        *) printf '%s\n' "$line" ;;
    esac
done < ruby-notes.desktop > "$entry"
chmod 644 "$entry"
if [[ ${1:-} != --no-desktop ]]; then
    desktop=$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")
    if [[ -d $desktop && $desktop != "$HOME" ]]; then
        shortcut="$desktop/Ruby Notes.desktop"
        if [[ ! -e $shortcut ]] || grep -q '^StartupWMClass=ruby-notes$' "$shortcut"; then
            install -m755 "$entry" "$shortcut"
            echo "Desktop shortcut: $shortcut"
        fi
    fi
fi
if command -v update-desktop-database >/dev/null; then update-desktop-database "$applications" || :; fi
echo 'Installed. Open Ruby Notes from the applications menu.'
echo "Terminal: $bin/ruby-notes"
echo "Uninstall (keeps notes): $bin/ruby-notes-uninstall"
