-- M5.1: SAML 2.0 auth states, SCIM 2.0 clients, and Custom Actions

CREATE TABLE IF NOT EXISTS saml_auth_states (
    request_id       TEXT PRIMARY KEY,
    relay_state      TEXT NOT NULL,
    auth_provider_id BIGINT NOT NULL,
    org_id           BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    redirect_uri     TEXT,
    expires_at       TIMESTAMPTZ NOT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (org_id, auth_provider_id) REFERENCES auth_providers(org_id, id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_saml_auth_states_expires
    ON saml_auth_states (expires_at);

CREATE TABLE IF NOT EXISTS scim_clients (
    id               BIGSERIAL PRIMARY KEY,
    org_id           BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    auth_provider_id BIGINT NOT NULL,
    name             TEXT NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    token_prefix     TEXT NOT NULL,
    token_hash       TEXT NOT NULL UNIQUE,
    enabled          BOOLEAN NOT NULL DEFAULT TRUE,
    last_used_at     TIMESTAMPTZ,
    created_by       BIGINT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, name),
    FOREIGN KEY (org_id, auth_provider_id) REFERENCES auth_providers(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, created_by) REFERENCES users(org_id, id) ON DELETE SET NULL (created_by)
);

CREATE INDEX IF NOT EXISTS idx_scim_clients_org
    ON scim_clients (org_id, id DESC);

CREATE INDEX IF NOT EXISTS idx_scim_clients_token_hash
    ON scim_clients (token_hash)
    WHERE enabled = TRUE;

CREATE TABLE IF NOT EXISTS custom_actions (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name        VARCHAR(255) NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    description TEXT,
    position    INT NOT NULL DEFAULT 0,
    conditions  JSONB NOT NULL DEFAULT '{}'::jsonb,
    actions     JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id)
);

CREATE INDEX IF NOT EXISTS idx_custom_actions_org_pos
    ON custom_actions (org_id, position ASC, id ASC);
