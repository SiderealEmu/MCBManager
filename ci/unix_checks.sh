#!/usr/bin/env bash
# CI steps for unix-test.yml: start the SFTP servers, run the Rust SFTP round
# trip against the fast one, then the launch checks against the slow one.
# Usage: ci/unix_checks.sh <label>
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$tools/.." && pwd)
SMOKE_SERVERS_ONLY=1 "$tools/smoke_unix.sh" x x
mkdir -p "$RUNNER_TEMP/mcb-server/roundtrip"
remote=$(cd "$RUNNER_TEMP/mcb-server/roundtrip" && pwd -P)
MCB_SFTP_TEST="127.0.0.1:2222:$SFTP_USER:$SFTP_PASSWORD:$remote" \
  cargo test --manifest-path "$root/src-tauri/Cargo.toml" -- --ignored sftp_roundtrip --nocapture
"$tools/smoke_unix.sh" "$root/src-tauri/target/release/mcbmanager" "$1" 3
