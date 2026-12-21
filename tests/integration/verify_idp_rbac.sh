#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:$HOME/.cargo/bin:$HOME/.docker/bin:/Applications/Docker.app/Contents/Resources/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
cd "$ROOT_DIR"

echo "[1/5] Checking mock-oidc (:8081), mock-ldap (:3890/:17170), and mock-saml (:8082)..."
curl -sf http://localhost:8081/isalive >/dev/null
curl -sf http://localhost:8082/api/saml/metadata | grep -q "EntityDescriptor"
docker exec openhelm-postgres pg_isready -U openhelm -d openhelm >/dev/null
docker exec openhelm-mock-ldap true >/dev/null

echo "[2/5] Running live OIDC PKCE/JWKS + local RBAC immutability test..."
cargo test -p openhelm-server --test api_integration t6_ -- --nocapture

echo "[3/5] Running live LDAP bind/filter + local RBAC immutability test..."
cargo test -p openhelm-server --test api_integration t7_ -- --nocapture

echo "[4/5] Running SCIM 2.0 lifecycle + local RBAC immutability test..."
cargo test -p openhelm-server --test api_integration t11_ -- --nocapture

echo "[5/5] Running live SAML 2.0 + local RBAC immutability test..."
cargo test -p openhelm-server --test api_integration t12_ -- --nocapture

echo "Mock OIDC + Mock LDAP + Mock SAML + SCIM 2.0 local RBAC immutability checks passed."
