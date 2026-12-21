#!/usr/bin/env bash
# Runs what GitHub CI runs, on your computer, before you push.
#
# Like a practice test before the real exam: if this passes, CI passes too.
# It checks formatting, clippy on Linux AND for Windows (code that is only
# used on Linux becomes "never used" on Windows, which CI treats as an
# error), the tests, the docs check, and cargo-deny (licences and known
# security problems in dependencies).
#
# Everything runs in Docker, so it doesn't touch your system: Ubuntu 24.04
# like CI, and Debian 13 for the Windows check (its Windows cross-compiler is
# new enough for whisper.cpp; Ubuntu 24.04's and Debian 12's are not). The first run downloads and compiles a lot (about 20 minutes);
# later runs reuse the caches in the `kairo-ci-*` Docker volumes.
#
#   ./scripts/ci-local.sh          # everything
#   ./scripts/ci-local.sh windows  # only the Windows clippy check
#   ./scripts/ci-local.sh deny     # only cargo-deny
#   ./scripts/ci-local.sh fast     # skip the Windows check (Linux + deny)
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
ONLY=${1:-all}

command -v docker >/dev/null || { echo "❌ Docker is needed: https://docs.docker.com/engine/install/"; exit 1; }

# A clean copy of the sources, so the container never writes into your folder
# (no root-owned files, no clash with a running dev server).
SRC=$(mktemp -d "${TMPDIR:-/tmp}/kairo-ci.XXXXXX")
trap 'rm -rf "$SRC" 2>/dev/null || docker run --rm -v "$SRC":/s alpine rm -rf /s/* >/dev/null 2>&1 || true' EXIT
git ls-files -z --cached --others --exclude-standard | rsync -a --from0 --files-from=- ./ "$SRC"/

cat > "$SRC/.ci-inside.sh" <<'INSIDE'
#!/usr/bin/env bash
set -uo pipefail
export DEBIAN_FRONTEND=noninteractive RUSTFLAGS="-D warnings" CARGO_TERM_COLOR=always
FAILED=()
step() { echo; echo "━━ $1"; }
run() { local name=$1; shift; if "$@"; then echo "✅ $name"; else echo "❌ $name"; FAILED+=("$name"); fi; }

step "Installing build tools"
apt-get update -qq >/dev/null
apt-get install -y -qq curl ca-certificates xz-utils build-essential git rsync \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev \
  libdbus-1-dev libxdo-dev libasound2-dev cmake pkg-config libpipewire-0.3-dev libclang-dev clang \
  mingw-w64 >/dev/null 2>&1
update-alternatives --set x86_64-w64-mingw32-gcc /usr/bin/x86_64-w64-mingw32-gcc-posix >/dev/null
update-alternatives --set x86_64-w64-mingw32-g++ /usr/bin/x86_64-w64-mingw32-g++-posix >/dev/null
[ -x "$HOME/.cargo/bin/cargo" ] || curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal >/dev/null 2>&1
. "$HOME/.cargo/env"
rustup component add rustfmt clippy >/dev/null 2>&1
rustup target add x86_64-pc-windows-gnu >/dev/null 2>&1
cd /src

if [ "$STAGE" = linux ] && { [ "$ONLY" = all ] || [ "$ONLY" = fast ]; }; then
  if [ ! -x /opt/node/bin/node ]; then
    mkdir -p /opt/node && curl -fsSL https://nodejs.org/dist/v22.12.0/node-v22.12.0-linux-x64.tar.xz | tar -xJ -C /opt/node --strip-components=1
  fi
  export PATH=/opt/node/bin:$PATH
  npm install -g --silent pnpm@10.31.0 >/dev/null 2>&1
  step "UI (pnpm install, typecheck, build)"
  run "pnpm install" pnpm install --frozen-lockfile --silent
  run "typecheck" pnpm -r typecheck
  run "UI build" pnpm --filter @kairo/desktop build
  step "Docs"
  run "docs check" ./scripts/check-docs.sh
  step "Rust (Linux)"
  run "cargo fmt" cargo fmt --all -- --check
  run "clippy (Linux)" cargo clippy --workspace --all-targets
  run "tests" cargo test --workspace
fi

if [ "$STAGE" = windows ]; then
  step "Rust (Windows): clippy for the Windows target"
  # The desktop app embeds the built UI; an empty one is enough for clippy.
  mkdir -p apps/desktop/dist && [ -e apps/desktop/dist/index.html ] || echo '<!doctype html>' > apps/desktop/dist/index.html
  # whisper.cpp builds its C++ for Windows with mingw here (CI uses MSVC):
  # clippy needs its build script to run, not to link.
  run "clippy (Windows)" cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu
fi

if [ "$STAGE" = linux ] && { [ "$ONLY" = all ] || [ "$ONLY" = fast ] || [ "$ONLY" = deny ]; }; then
  step "Licences & advisories (cargo-deny)"
  command -v cargo-deny >/dev/null || cargo install -q cargo-deny --locked >/dev/null 2>&1
  run "cargo deny" cargo deny check
fi

[ ${#FAILED[@]} -eq 0 ] || { echo "❌ Failed: ${FAILED[*]}"; exit 1; }
INSIDE

# One run per system; each keeps its own caches.
inside() {
  local stage=$1 image=$2
  docker run --rm --network host -e ONLY="$ONLY" -e STAGE="$stage" -e CARGO_TARGET_DIR=/target \
    -v "$SRC":/src \
    -v "kairo-ci-$stage-rustup":/root/.rustup -v "kairo-ci-$stage-cargo":/root/.cargo \
    -v "kairo-ci-$stage-target":/target -v kairo-ci-node:/opt/node \
    "$image" bash /src/.ci-inside.sh
}
OK=true
if [ "$ONLY" != windows ]; then inside linux ubuntu:24.04 || OK=false; fi
if [ "$ONLY" = all ] || [ "$ONLY" = windows ]; then inside windows debian:trixie || OK=false; fi
echo
if $OK; then echo "✅ All CI checks passed: safe to push."; else echo "❌ Some checks failed (see ❌ above). CI would fail too."; exit 1; fi
