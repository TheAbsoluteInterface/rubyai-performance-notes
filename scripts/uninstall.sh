#!/usr/bin/env bash
set -euo pipefail
bin=$HOME/.local/bin
data=${XDG_DATA_HOME:-$HOME/.local/share}
desktop=$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")
shortcut="$desktop/Ruby Notes.desktop"
if [[ -f $shortcut ]] && grep -q '^StartupWMClass=ruby-notes$' "$shortcut"; then
    rm -f -- "$shortcut"
fi
rm -f -- "$data/applications/ruby-notes.desktop" "$data/icons/hicolor/256x256/apps/ruby-notes.png"
rm -f -- "$data/ruby-notes/licenses/"{LICENSE,Inter-OFL.txt,JetBrainsMono-OFL.txt,Silkscreen-OFL.txt,Monocraft-OFL.txt,SourceSerif4-OFL.txt}
rmdir "$data/ruby-notes/licenses" "$data/ruby-notes" 2>/dev/null || :
rm -f -- "$bin/ruby-notes" "$bin/ruby-notes-mcp" "$bin/ruby-notes-uninstall"
if command -v update-desktop-database >/dev/null; then update-desktop-database "$data/applications" || :; fi
echo 'Removed Ruby Notes. Your notes and settings are unchanged.'
