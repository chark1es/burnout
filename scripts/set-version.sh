#!/usr/bin/env bash
# Set the version people see in the stores: scripts/set-version.sh 1.1.0
set -euo pipefail
cd "$(dirname "$0")/.."
version=${1:-}
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Usage: scripts/set-version.sh X.Y.Z" >&2
  exit 1
fi
sed -i.bak -E "/^\[workspace.package\]/,/^\[/s/^version = \".*\"/version = \"$version\"/" Cargo.toml
sed -i.bak -E "s/^  \"version\": \".*\"/  \"version\": \"$version\"/" src-tauri/tauri.conf.json
rm Cargo.toml.bak src-tauri/tauri.conf.json.bak
cargo update --workspace --offline --quiet
git diff --stat -- Cargo.toml Cargo.lock src-tauri/tauri.conf.json
echo "Now commit, merge to main and tag that commit: git tag v$version && git push origin v$version"
