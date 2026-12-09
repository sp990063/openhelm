#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:$HOME/.cargo/bin:$HOME/.docker/bin:/Applications/Docker.app/Contents/Resources/bin:$PATH"

LLDAP_HTTP_URL="${LLDAP_HTTP_URL:-http://localhost:17170}"
LLDAP_ADMIN_USER="${LLDAP_ADMIN_USER:-admin}"
LLDAP_ADMIN_PASS="${LLDAP_ADMIN_PASS:-openhelm_ldap_admin}"

echo "Waiting for lldap HTTP endpoint at ${LLDAP_HTTP_URL}..."
for i in $(seq 1 30); do
  if curl -sf -X POST "${LLDAP_HTTP_URL}/auth/simple/login" \
      -H 'Content-Type: application/json' \
      -d "{\"username\":\"${LLDAP_ADMIN_USER}\",\"password\":\"${LLDAP_ADMIN_PASS}\"}" >/dev/null 2>&1; then
    break
  fi
  sleep 2
done

TOKEN="$(curl -sf -X POST "${LLDAP_HTTP_URL}/auth/simple/login" \
  -H 'Content-Type: application/json' \
  -d "{\"username\":\"${LLDAP_ADMIN_USER}\",\"password\":\"${LLDAP_ADMIN_PASS}\"}" \
  | node -e 'const fs=require("fs"); const d=JSON.parse(fs.readFileSync(0,"utf8")); if(!d.token) process.exit(1); process.stdout.write(d.token);')"

gql() {
  local query="$1"
  curl -sf -X POST "${LLDAP_HTTP_URL}/api/graphql" \
    -H "Authorization: Bearer ${TOKEN}" \
    -H 'Content-Type: application/json' \
    -d "${query}"
}

echo "Creating LDAP groups..."
gql '{"query":"mutation { createGroup(name: \"ext_ad_admins\") { id displayName } }"}' || true
gql '{"query":"mutation { createGroup(name: \"ext_ad_eng\") { id displayName } }"}' || true

echo "Creating LDAP users..."
gql '{"query":"mutation { createUser(user: { id: \"ldap_alice\", email: \"alice@openhelm.local\", displayName: \"Alice Ldap\", firstName: \"Alice\", lastName: \"Ldap\" }) { id } }"}' || true
gql '{"query":"mutation { createUser(user: { id: \"ldap_bob\", email: \"bob@openhelm.local\", displayName: \"Bob Ldap\", firstName: \"Bob\", lastName: \"Ldap\" }) { id } }"}' || true

GROUPS_JSON="$(gql '{"query":"query { groups { id displayName } }"}')"
ADMIN_GROUP_ID="$(echo "${GROUPS_JSON}" | node -e 'const d=JSON.parse(require("fs").readFileSync(0,"utf8")); const g=d.data.groups.find(x=>x.displayName==="ext_ad_admins"); if(!g) process.exit(1); process.stdout.write(String(g.id));')"
ENG_GROUP_ID="$(echo "${GROUPS_JSON}" | node -e 'const d=JSON.parse(require("fs").readFileSync(0,"utf8")); const g=d.data.groups.find(x=>x.displayName==="ext_ad_eng"); if(!g) process.exit(1); process.stdout.write(String(g.id));')"

echo "Assigning group memberships..."
gql "{\"query\":\"mutation { addUserToGroup(userId: \\\"ldap_alice\\\", groupId: ${ADMIN_GROUP_ID}) { ok } }\"}" || true
gql "{\"query\":\"mutation { addUserToGroup(userId: \\\"ldap_bob\\\", groupId: ${ENG_GROUP_ID}) { ok } }\"}" || true

echo "Setting user passwords via lldap_set_password..."
docker exec openhelm-mock-ldap /app/lldap_set_password \
  --base-url http://localhost:17170 \
  --admin-username "${LLDAP_ADMIN_USER}" \
  --admin-password "${LLDAP_ADMIN_PASS}" \
  --username ldap_alice \
  --password 'Password123!'

docker exec openhelm-mock-ldap /app/lldap_set_password \
  --base-url http://localhost:17170 \
  --admin-username "${LLDAP_ADMIN_USER}" \
  --admin-password "${LLDAP_ADMIN_PASS}" \
  --username ldap_bob \
  --password 'Password123!'

echo "lldap seeded successfully."
