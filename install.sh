#!/bin/sh
# Builds the working tree and installs it as `noble-dev`, next to (never over)
# a stable `noble` from `cargo install noble` or a release. The Linux/macOS
# counterpart of install.cmd. Works while noble-dev is running: the new binary is
# moved into place with a rename, the running one keeps its old file.
set -eu
dir=$(cd "$(dirname "$0")" && pwd)
bin="${CARGO_HOME:-$HOME/.cargo}/bin"
mkdir -p "$bin"
stage=$(mktemp -d "$bin/.noble-dev.XXXXXX")
trap 'rm -rf "$stage"' EXIT
# Cargo installs the actual artifact from its configured target and profile into the staging root.
# Keeping the root next to the installed binary lets the final rename replace it atomically.
if ! cargo install --path "$dir" --root "$stage" --bin noble --locked --no-track --quiet; then
  echo "NOBLE build failed." >&2
  exit 1
fi
if ! "$stage/bin/noble" --version >/dev/null; then
  echo "NOBLE install failed: the built binary does not run on this machine." >&2
  exit 1
fi
if ! mv -f "$stage/bin/noble" "$bin/noble-dev"; then
  echo "NOBLE install failed." >&2
  exit 1
fi
echo "Installed: $("$bin/noble-dev" --version)  (run: noble-dev)"
