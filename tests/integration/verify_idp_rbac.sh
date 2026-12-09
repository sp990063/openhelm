#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:$HOME/.cargo/bin:$HOME/.docker/bin:/Applications/Docker.app/Contents/Resources/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
cd "$ROOT_DIR"

echo "[1/3] Checking mock-oidc (:8081) and mock-ldap (:3890/:17170)..."
curl -sf http://localhost:8081/isalive >/dev/null
docker exec openhelm-postgres pg_isready -U openhelm -d openhelm >/dev/null
docker exec openhelm-mock-ldap true >/dev/null

echo "[2/3] Running live OIDC PKCE/JWKS + local RBAC immutability test..."
cargo test -p openhelm-server --test api_integration t6_ -- --nocapture

echo "[3/3] Running live LDAP bind/filter + local RBAC immutability test..."
cargo test -p openhelm-server --test api_integration t7_ -- --nocapture

echo "Mock OIDC + Mock LDAP local RBAC immutability checks passed."
