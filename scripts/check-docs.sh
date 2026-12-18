#!/usr/bin/env bash
# Makes sure every module has a kid-friendly README with all eight sections.
# Run locally with `just docs-check`. CI runs it on every pull request.
set -euo pipefail
cd "$(dirname "$0")/.."

SECTIONS=(
  "## What is this?"
  "## Imagine"
  "## Picture"
  "## What goes in, what comes out"
  "## The main pieces"
  "## How to run and test it"
  "## Things that can go wrong"
  "## Words to know"
)

# Every direct child of these folders is a "module".
MODULE_PARENTS=(crates services packages apps)
EXTRA_MODULES=(ee apps/desktop/src-tauri apps/desktop/ui landing)

fail=0
check() {
  local dir="$1" readme="$1/README.md"
  if [[ ! -f "$readme" ]]; then
    echo "❌ $dir has no README.md (copy docs/templates/MODULE_README.md)"
    fail=1
    return
  fi
  for s in "${SECTIONS[@]}"; do
    if ! grep -qF -- "$s" "$readme"; then
      echo "❌ $readme is missing the section: $s"
      fail=1
    fi
  done
  if grep -qE '<module-name>|^One or two sentences\. If a 5-year-old' "$readme"; then
    echo "❌ $readme still contains template placeholder text"
    fail=1
  fi
}

for parent in "${MODULE_PARENTS[@]}"; do
  [[ -d "$parent" ]] || continue
  for dir in "$parent"/*/; do
    check "${dir%/}"
  done
done
for dir in "${EXTRA_MODULES[@]}"; do
  [[ -d "$dir" ]] && check "$dir"
done

for doc in docs/README.md docs/TECH_STACK.md docs/HOW_KAIRO_WORKS.md docs/GLOSSARY.md docs/ARCHITECTURE.md; do
  [[ -f "$doc" ]] || { echo "❌ missing global doc: $doc"; fail=1; }
done

if [[ $fail -eq 0 ]]; then
  echo "✅ every module has a complete README"
fi
exit $fail
