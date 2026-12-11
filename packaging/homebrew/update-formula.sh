#!/usr/bin/env bash
# Rewrites the Homebrew formula for a released NOBLE version: the version, the four archive URLs and their sha256,
# taken from the `<archive>.sha256` files `release.yml` publishes next to each archive.
# Usage: update-formula.sh <version, e.g. 1.16.2 or v1.16.2> [formula path, default Formula/noble.rb]
set -euo pipefail

version="${1:?usage: $0 <version> [formula]}"
version="${version#v}"
formula="${2:-Formula/noble.rb}"
repo="${NOBLE_REPO:-MertSoylu/noble}"
base="https://github.com/$repo/releases/download/v$version"

[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "not a version: $version" >&2; exit 1; }
[[ -f "$formula" ]] || { echo "no formula at $formula" >&2; exit 1; }

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
cp "$formula" "$tmp"
sed -i.bak -E "s/^  version \"[^\"]*\"/  version \"$version\"/" "$tmp"
for archive in noble-macos-aarch64 noble-macos-x86_64 noble-linux-aarch64 noble-linux-x86_64; do
  sum=$(curl -fsSL "$base/$archive.tar.gz.sha256" | awk '{ print $1 }')
  [[ "$sum" =~ ^[0-9a-f]{64}$ ]] || { echo "no checksum for $archive in v$version" >&2; exit 1; }
  # The url line names the archive; the sha256 line follows it.
  awk -v a="$archive.tar.gz" -v u="$base/$archive.tar.gz" -v s="$sum" '
    index($0, "url \"") && index($0, "/" a "\"") { sub(/url "[^"]*"/, "url \"" u "\""); fix = 1; print; next }
    fix && /sha256 "/ { sub(/sha256 "[^"]*"/, "sha256 \"" s "\""); fix = 0 }
    { print }' "$tmp" > "$tmp.new"
  mv "$tmp.new" "$tmp"
done
rm -f "$tmp.bak"
cp "$tmp" "$formula"
echo "updated $formula to $version"
