#!/usr/bin/env bash
# Bakes the Microsoft (Azure) client id into the build when MS_CLIENT_ID is set.
# Only the constant's definition is rewritten, so the "not configured" guard in
# accounts.rs keeps working. A client id is public; it is not a secret.
set -euo pipefail

[[ -z "${MS_CLIENT_ID:-}" ]] && { echo "MS_CLIENT_ID not set, Microsoft sign-in stays unconfigured."; exit 0; }

if [[ ! "$MS_CLIENT_ID" =~ ^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$ ]]; then
  echo "MS_CLIENT_ID is not a valid GUID" >&2
  exit 1
fi

file="$(dirname "$0")/../src-tauri/src/accounts.rs"
sed -i.bak -E "s|^(pub const MS_CLIENT_ID: &str = )\"[^\"]*\"|\1\"${MS_CLIENT_ID}\"|" "$file"
rm -f "$file.bak"
grep -q "\"${MS_CLIENT_ID}\"" "$file" || { echo "failed to patch MS_CLIENT_ID" >&2; exit 1; }
echo "Microsoft client id set."
