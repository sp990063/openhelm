#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:$HOME/.cargo/bin:$HOME/.docker/bin:/Applications/Docker.app/Contents/Resources/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
cd "$ROOT_DIR"

echo "=== [1/4] cargo clippy --workspace --tests -- -D warnings ==="
cargo clippy --workspace --tests -- -D warnings

echo "=== [2/4] cargo test --workspace ==="
cargo test --workspace

echo "=== [3/4] tests/integration/verify_migrator.sh ==="
"$SCRIPT_DIR/verify_migrator.sh"

echo "=== [4/4] tests/integration/verify_idp_rbac.sh ==="
"$SCRIPT_DIR/verify_idp_rbac.sh"

echo "ALL M1.3 INTEGRATION CHECKS PASSED."
