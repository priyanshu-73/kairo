#!/usr/bin/env bash
# Checks your machine has what Kairo needs, then installs JS dependencies.
# It never installs system packages for you: it prints the command to run instead.
set -uo pipefail
cd "$(dirname "$0")/.."

ok()   { printf '  \033[32m✔\033[0m %s\n' "$1"; }
miss() { printf '  \033[31m✘\033[0m %s\n      → %s\n' "$1" "$2"; missing=1; }
missing=0

echo "Checking tools…"
command -v cargo >/dev/null && ok "Rust $(rustc --version | cut -d' ' -f2)" \
  || miss "Rust" "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
command -v node >/dev/null && ok "Node $(node --version)" || miss "Node 20+" "https://nodejs.org or your package manager"
command -v pnpm >/dev/null && ok "pnpm $(pnpm --version)" || miss "pnpm" "corepack enable && corepack prepare pnpm@latest --activate"
command -v just >/dev/null && ok "just" || miss "just (optional)" "cargo install just"

if [[ "$(uname -s)" == "Linux" ]]; then
  echo "Checking Linux libraries…"
  for lib in webkit2gtk-4.1 gtk+-3.0 dbus-1 openssl libpipewire-0.3; do
    pkg-config --exists "$lib" 2>/dev/null && ok "$lib" || miss "$lib" "see apps/desktop/README.md for the install command"
  done
  echo "Session: ${XDG_SESSION_TYPE:-unknown} (Wayland users: read docs/WAYLAND.md)"
fi

if command -v pnpm >/dev/null; then
  echo "Installing JS dependencies…"
  pnpm install
fi

if [[ $missing -eq 1 ]]; then
  echo; echo "Some things are missing (see above). Install them and run this again."
  exit 1
fi
echo; echo "All set! Try: just desktop"
