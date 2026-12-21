#!/usr/bin/env bash
# Refresh the vendored filter lists and stamp LISTS_VERSION in shields.rs.
set -euo pipefail
cd "$(dirname "$0")/.."
base=https://raw.githubusercontent.com/easylist/easylist/gh-pages
for l in easylist easyprivacy; do
  curl -fsSL "$base/$l.txt" -o "core/lists/$l.txt.new"
  mv "core/lists/$l.txt.new" "core/lists/$l.txt"
done
v=$(date +%Y-%m-%d)
sed -i.bak "s/^pub const LISTS_VERSION: &str = \".*\";/pub const LISTS_VERSION: \&str = \"$v\";/" core/src/shields.rs && rm -f core/src/shields.rs.bak
echo "lists updated: $v"
