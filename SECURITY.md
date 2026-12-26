# Security Policy

## Supported versions

| Version | Supported |
|---|---|
| Latest release (0.1.x) | ✅ |
| Older releases | ❌ |

Security fixes are applied to the latest release line. Self-hosters should
upgrade promptly when a security release is published.

## Reporting a vulnerability

Please report vulnerabilities privately — do not open a public issue.

- Preferred: GitHub private vulnerability reporting
  (**Security → Report a vulnerability**) on this repository.
- Include: affected version, deployment mode (binary/Docker), reproduction
  steps, and impact. Proof-of-concept code is welcome.

You can expect an acknowledgement within 7 days. Please allow a reasonable
window for a fix and coordinated disclosure before publishing details.

## Deployment hardening checklist

OpenHelm is self-hosted; the operator controls the security boundary.

- Set strong, unique values for every secret in `.env`
  (`OPENHELM_JWT_SECRET`, `OPENHELM_ADMIN_PASSWORD`, database password).
  Never run production with example/default values.
- Terminate TLS at your reverse proxy and set `OPENHELM_BASE_URL` to the
  public HTTPS origin.
- Restrict network access to PostgreSQL; only the OpenHelm server should
  reach it.
- Back up the database and the files directory (`OPENHELM_FILES_DIR`)
  together, and test restores.
- Prefer OIDC/LDAP/SAML with your organisation's IdP policies (MFA,
  lockout) for human accounts; scope personal access tokens minimally and
  rotate SCIM client secrets periodically.
- Keep the host OS, Docker base images and PostgreSQL patched.

## Scope notes

- The governance invariant (external IdPs authenticate only; they never
  overwrite local groups/org memberships/project RBAC) is a security
  property — reports of bypasses are treated as vulnerabilities.
- Denial-of-service via resource exhaustion on an operator's own
  deployment, and issues requiring already-compromised admin credentials,
  are generally out of scope unless they cross a privilege boundary.

## Webhook SSRF note

Webhook URLs pointing at loopback/private/link-local addresses are rejected
by default (`OPENHELM_WEBHOOK_ALLOW_PRIVATE=1` opts in for internal
automation). The check inspects the literal host; it does not resolve DNS,
so a public hostname that resolves to a private address (DNS rebinding)
is not blocked. If that matters in your deployment, egress-filter the
server or resolve-and-pin at your reverse proxy.
