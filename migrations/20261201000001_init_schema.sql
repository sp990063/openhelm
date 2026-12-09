-- OpenHelm PostgreSQL 17+ Multi-Tenant Schema (Clean-Room Original Design)
-- Extensions
CREATE EXTENSION IF NOT EXISTS ltree;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS btree_gist;

-- 1. Organizations (Multi-Tenant Root)
CREATE TABLE organizations (
    id          BIGSERIAL PRIMARY KEY,
    slug        TEXT NOT NULL UNIQUE,
    name        TEXT NOT NULL,
    is_default  BOOLEAN NOT NULL DEFAULT FALSE,
    settings    JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 2. Users & Credentials & MFA & PATs & Token Revocation
CREATE TABLE users (
    id                      BIGSERIAL PRIMARY KEY,
    org_id                  BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    login                   TEXT NOT NULL,
    firstname               TEXT NOT NULL DEFAULT '',
    lastname                TEXT NOT NULL DEFAULT '',
    mail                    TEXT NOT NULL DEFAULT '',
    admin                   BOOLEAN NOT NULL DEFAULT FALSE,
    status                  TEXT NOT NULL DEFAULT 'active'
                            CHECK (status IN ('active', 'registered', 'locked', 'invited', 'deleted')),
    language                TEXT NOT NULL DEFAULT 'en',
    last_login_on           TIMESTAMPTZ,
    failed_login_count      INT NOT NULL DEFAULT 0,
    last_failed_login_on    TIMESTAMPTZ,
    first_login             BOOLEAN NOT NULL DEFAULT TRUE,
    force_password_change   BOOLEAN NOT NULL DEFAULT FALSE,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id)
);
CREATE UNIQUE INDEX uq_users_org_login_lower ON users (org_id, LOWER(login));
CREATE INDEX idx_users_org_mail_lower ON users (org_id, LOWER(mail));
CREATE INDEX idx_users_org_status ON users (org_id, status);

CREATE TABLE user_credentials (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id         BIGINT NOT NULL,
    algorithm       TEXT NOT NULL CHECK (algorithm IN ('argon2id', 'bcrypt')),
    password_hash   TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, user_id),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_user_credentials_user ON user_credentials (user_id);

CREATE TABLE user_totp_devices (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id         BIGINT NOT NULL,
    identifier      TEXT NOT NULL DEFAULT 'Authenticator',
    otp_secret      TEXT NOT NULL,
    active          BOOLEAN NOT NULL DEFAULT FALSE,
    is_default      BOOLEAN NOT NULL DEFAULT TRUE,
    last_used_step  BIGINT,
    last_used_at    TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_user_totp_org_user_active ON user_totp_devices (org_id, user_id, active);

CREATE TABLE personal_access_tokens (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id         BIGINT NOT NULL,
    name            TEXT NOT NULL,
    token_prefix    TEXT NOT NULL,
    token_hash      TEXT NOT NULL UNIQUE,
    scopes          TEXT[] NOT NULL DEFAULT ARRAY['api']::TEXT[],
    last_used_at    TIMESTAMPTZ,
    expires_at      TIMESTAMPTZ,
    revoked_at      TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_pat_org_user ON personal_access_tokens (org_id, user_id);

CREATE TABLE revoked_tokens (
    jti         UUID PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    expires_at  TIMESTAMPTZ NOT NULL
);
CREATE INDEX idx_revoked_tokens_expires ON revoked_tokens (expires_at);

-- 3. External Auth Providers & Identities (Auth-only; NEVER overwrites local groups/supervisors/roles)
CREATE TABLE auth_providers (
    id                      BIGSERIAL PRIMARY KEY,
    org_id                  BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    provider_type           TEXT NOT NULL CHECK (provider_type IN ('oidc', 'ldap', 'saml', 'scim')),
    slug                    TEXT NOT NULL,
    display_name            TEXT NOT NULL,
    enabled                 BOOLEAN NOT NULL DEFAULT TRUE,
    limit_self_registration BOOLEAN NOT NULL DEFAULT FALSE,
    options                 JSONB NOT NULL DEFAULT '{}'::jsonb,
    creator_id              BIGINT,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, slug),
    UNIQUE (org_id, display_name),
    FOREIGN KEY (org_id, creator_id) REFERENCES users(org_id, id) ON DELETE SET NULL (creator_id)
);

CREATE TABLE external_identities (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id             BIGINT NOT NULL,
    auth_provider_id    BIGINT NOT NULL,
    external_subject    TEXT NOT NULL,
    raw_claims          JSONB NOT NULL DEFAULT '{}'::jsonb,
    last_synced_at      TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, auth_provider_id, external_subject),
    UNIQUE (org_id, user_id, auth_provider_id),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, auth_provider_id) REFERENCES auth_providers(org_id, id) ON DELETE CASCADE
);

CREATE TABLE oidc_auth_states (
    state               TEXT PRIMARY KEY,
    nonce               TEXT NOT NULL,
    pkce_verifier       TEXT NOT NULL,
    auth_provider_id    BIGINT NOT NULL,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    redirect_uri        TEXT,
    expires_at          TIMESTAMPTZ NOT NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (org_id, auth_provider_id) REFERENCES auth_providers(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_oidc_auth_states_expires ON oidc_auth_states (expires_at);

-- 4. Decoupled Local Groups & Org Reporting Lines
CREATE TABLE groups (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name                TEXT NOT NULL,
    description         TEXT,
    organizational_unit BOOLEAN NOT NULL DEFAULT FALSE,
    parent_id           BIGINT,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, name),
    FOREIGN KEY (org_id, parent_id) REFERENCES groups(org_id, id) ON DELETE SET NULL (parent_id)
);

CREATE TABLE group_members (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    group_id    BIGINT NOT NULL,
    user_id     BIGINT NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (group_id, user_id),
    FOREIGN KEY (org_id, group_id) REFERENCES groups(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_group_members_org_user ON group_members (org_id, user_id);

CREATE TABLE org_memberships (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id             BIGINT NOT NULL,
    supervisor_user_id  BIGINT,
    department          TEXT,
    job_title           TEXT,
    employee_code       TEXT,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, user_id),
    CHECK (supervisor_user_id IS NULL OR supervisor_user_id <> user_id),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, supervisor_user_id) REFERENCES users(org_id, id) ON DELETE SET NULL (supervisor_user_id)
);
CREATE INDEX idx_org_memberships_org_sup ON org_memberships (org_id, supervisor_user_id);
CREATE INDEX idx_org_memberships_org_dept ON org_memberships (org_id, department);

-- 5. Roles & Permissions
CREATE TABLE roles (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    role_type   TEXT NOT NULL DEFAULT 'project'
                CHECK (role_type IN ('project', 'global', 'work_package')),
    builtin     INT NOT NULL DEFAULT 0 CHECK (builtin IN (0, 1, 2)),
    position    INT NOT NULL DEFAULT 1,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, name)
);

CREATE TABLE role_permissions (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    role_id     BIGINT NOT NULL,
    permission  TEXT NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (role_id, permission),
    FOREIGN KEY (org_id, role_id) REFERENCES roles(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_role_permissions_org_role ON role_permissions (org_id, role_id);

-- 6. Projects (ltree Hierarchy & Module Flags & JSONB Custom Fields)
CREATE TABLE projects (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    identifier          TEXT NOT NULL,
    name                TEXT NOT NULL,
    description         TEXT,
    public              BOOLEAN NOT NULL DEFAULT FALSE,
    active              BOOLEAN NOT NULL DEFAULT TRUE,
    parent_id           BIGINT,
    path                LTREE NOT NULL,
    status_code         TEXT CHECK (status_code IN ('on_track', 'at_risk', 'off_track', 'not_started', 'finished', 'discontinued')),
    status_explanation  TEXT,
    enabled_modules     TEXT[] NOT NULL DEFAULT ARRAY[
                            'work_package_tracking', 'gantt', 'boards',
                            'backlogs', 'calendar', 'team_planner',
                            'wiki', 'time_and_costs'
                        ]::TEXT[],
    custom_data         JSONB NOT NULL DEFAULT '{}'::jsonb,
    settings            JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    FOREIGN KEY (org_id, parent_id) REFERENCES projects(org_id, id) ON DELETE SET NULL (parent_id)
);
CREATE UNIQUE INDEX uq_projects_org_identifier ON projects (org_id, LOWER(identifier));
CREATE INDEX idx_projects_path_gist ON projects USING GIST (path);
CREATE INDEX idx_projects_org_parent ON projects (org_id, parent_id);
CREATE INDEX idx_projects_custom_data_gin ON projects USING GIN (custom_data jsonb_path_ops);

CREATE TABLE project_memberships (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id  BIGINT,
    user_id     BIGINT,
    group_id    BIGINT,
    entity_type TEXT,
    entity_id   BIGINT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK ((user_id IS NOT NULL) <> (group_id IS NOT NULL)),
    CHECK ((entity_type IS NULL) = (entity_id IS NULL)),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, group_id) REFERENCES groups(org_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX uq_pm_project_user ON project_memberships (org_id, project_id, user_id)
    WHERE project_id IS NOT NULL AND user_id IS NOT NULL AND entity_type IS NULL;
CREATE UNIQUE INDEX uq_pm_project_group ON project_memberships (org_id, project_id, group_id)
    WHERE project_id IS NOT NULL AND group_id IS NOT NULL AND entity_type IS NULL;
CREATE UNIQUE INDEX uq_pm_global_user ON project_memberships (org_id, user_id)
    WHERE project_id IS NULL AND user_id IS NOT NULL AND entity_type IS NULL;
CREATE UNIQUE INDEX uq_pm_entity_user ON project_memberships (org_id, project_id, user_id, entity_type, entity_id)
    WHERE user_id IS NOT NULL AND entity_type IS NOT NULL;

CREATE TABLE project_member_roles (
    id                              BIGSERIAL PRIMARY KEY,
    org_id                          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_membership_id           BIGINT NOT NULL,
    role_id                         BIGINT NOT NULL,
    inherited_from_membership_id    BIGINT,
    created_at                      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE NULLS NOT DISTINCT (project_membership_id, role_id, inherited_from_membership_id),
    FOREIGN KEY (org_id, project_membership_id) REFERENCES project_memberships(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, role_id) REFERENCES roles(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, inherited_from_membership_id) REFERENCES project_memberships(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_pmr_org_role ON project_member_roles (org_id, role_id);

-- 7. Project Supervisor Overrides & Approval Delegations
CREATE TABLE project_supervisor_overrides (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id          BIGINT NOT NULL,
    user_id             BIGINT NOT NULL,
    supervisor_user_id  BIGINT NOT NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, project_id, user_id),
    CHECK (supervisor_user_id <> user_id),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, supervisor_user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);

CREATE TABLE approval_delegations (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    delegator_id    BIGINT NOT NULL,
    delegate_id     BIGINT NOT NULL,
    project_id      BIGINT,
    valid_from      TIMESTAMPTZ NOT NULL,
    valid_until     TIMESTAMPTZ NOT NULL,
    reason          TEXT,
    active          BOOLEAN NOT NULL DEFAULT TRUE,
    created_by      BIGINT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK (delegator_id <> delegate_id),
    CHECK (valid_until > valid_from),
    FOREIGN KEY (org_id, delegator_id) REFERENCES users(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, delegate_id) REFERENCES users(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, created_by) REFERENCES users(org_id, id) ON DELETE SET NULL (created_by)
);
CREATE INDEX idx_delegations_lookup ON approval_delegations (org_id, delegator_id, active, valid_from, valid_until);
CREATE INDEX idx_delegations_delegate ON approval_delegations (org_id, delegate_id, active);

-- 8. WP Enumerations & Project Metadata
CREATE TABLE wp_types (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name                TEXT NOT NULL,
    color               TEXT NOT NULL DEFAULT '#1A67A3',
    position            INT NOT NULL DEFAULT 1,
    is_default          BOOLEAN NOT NULL DEFAULT FALSE,
    is_milestone        BOOLEAN NOT NULL DEFAULT FALSE,
    is_in_roadmap       BOOLEAN NOT NULL DEFAULT TRUE,
    is_standard         BOOLEAN NOT NULL DEFAULT FALSE,
    description         TEXT,
    attribute_groups    JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, name)
);

CREATE TABLE wp_statuses (
    id                      BIGSERIAL PRIMARY KEY,
    org_id                  BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name                    TEXT NOT NULL,
    color                   TEXT NOT NULL DEFAULT '#1A67A3',
    position                INT NOT NULL DEFAULT 1,
    is_default              BOOLEAN NOT NULL DEFAULT FALSE,
    is_closed               BOOLEAN NOT NULL DEFAULT FALSE,
    is_readonly             BOOLEAN NOT NULL DEFAULT FALSE,
    excluded_from_totals    BOOLEAN NOT NULL DEFAULT FALSE,
    default_done_ratio      INT NOT NULL DEFAULT 0 CHECK (default_done_ratio BETWEEN 0 AND 100),
    category                TEXT NOT NULL DEFAULT 'in_progress'
                            CHECK (category IN ('to_do', 'in_progress', 'closed')),
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, name)
);

CREATE TABLE priorities (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    color       TEXT NOT NULL DEFAULT '#737373',
    position    INT NOT NULL DEFAULT 1,
    is_default  BOOLEAN NOT NULL DEFAULT FALSE,
    active      BOOLEAN NOT NULL DEFAULT TRUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, name)
);

CREATE TABLE categories (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id      BIGINT NOT NULL,
    name            TEXT NOT NULL,
    assigned_to_id  BIGINT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (project_id, name),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, assigned_to_id) REFERENCES users(org_id, id) ON DELETE SET NULL (assigned_to_id)
);

CREATE TABLE versions (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id      BIGINT NOT NULL,
    name            TEXT NOT NULL,
    description     TEXT,
    start_date      DATE,
    effective_date  DATE,
    status          TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'locked', 'closed')),
    sharing         TEXT NOT NULL DEFAULT 'none'
                    CHECK (sharing IN ('none', 'descendants', 'hierarchy', 'tree', 'system')),
    wiki_page_title TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (project_id, name),
    CHECK (effective_date IS NULL OR start_date IS NULL OR effective_date >= start_date),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE
);

-- 9. Workflows & Original Status Gate Approval Engine
CREATE TABLE workflows (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    type_id         BIGINT NOT NULL,
    role_id         BIGINT NOT NULL,
    old_status_id   BIGINT NOT NULL,
    new_status_id   BIGINT NOT NULL,
    assignee        BOOLEAN NOT NULL DEFAULT FALSE,
    author          BOOLEAN NOT NULL DEFAULT FALSE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, type_id, role_id, old_status_id, new_status_id, assignee, author),
    FOREIGN KEY (org_id, type_id) REFERENCES wp_types(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, role_id) REFERENCES roles(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, old_status_id) REFERENCES wp_statuses(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, new_status_id) REFERENCES wp_statuses(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_workflows_lookup ON workflows (org_id, type_id, role_id, old_status_id);

CREATE TABLE workflow_approval_gates (
    id                          BIGSERIAL PRIMARY KEY,
    org_id                      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    type_id                     BIGINT NOT NULL,
    from_status_id              BIGINT NOT NULL,
    to_status_id                BIGINT NOT NULL,
    reject_to_status_id         BIGINT NOT NULL,
    name                        TEXT NOT NULL,
    enabled                     BOOLEAN NOT NULL DEFAULT TRUE,
    require_comment_on_approve  BOOLEAN NOT NULL DEFAULT FALSE,
    created_at                  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at                  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, type_id, from_status_id, to_status_id),
    CHECK (from_status_id <> to_status_id),
    CHECK (reject_to_status_id <> to_status_id),
    FOREIGN KEY (org_id, type_id) REFERENCES wp_types(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, from_status_id) REFERENCES wp_statuses(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, to_status_id) REFERENCES wp_statuses(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, reject_to_status_id) REFERENCES wp_statuses(org_id, id) ON DELETE RESTRICT
);

CREATE TABLE workflow_approval_steps (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    gate_id             BIGINT NOT NULL,
    step_order          INT NOT NULL CHECK (step_order >= 1),
    approver_type       TEXT NOT NULL CHECK (approver_type IN (
                            'submitter_supervisor', 'assignee_supervisor',
                            'project_supervisor', 'project_role', 'specific_user'
                        )),
    role_id             BIGINT,
    specific_user_id    BIGINT,
    name                TEXT,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (gate_id, step_order),
    CHECK ((approver_type <> 'project_role') OR (role_id IS NOT NULL)),
    CHECK ((approver_type <> 'specific_user') OR (specific_user_id IS NOT NULL)),
    FOREIGN KEY (org_id, gate_id) REFERENCES workflow_approval_gates(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, role_id) REFERENCES roles(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, specific_user_id) REFERENCES users(org_id, id) ON DELETE RESTRICT
);

-- 10. Custom Fields & Options
CREATE TABLE custom_fields (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    customized_type TEXT NOT NULL DEFAULT 'WorkPackage'
                    CHECK (customized_type IN ('WorkPackage', 'Project', 'User', 'Group', 'Version', 'TimeEntry')),
    name            TEXT NOT NULL,
    field_key       TEXT NOT NULL,
    field_format    TEXT NOT NULL CHECK (field_format IN (
                        'string', 'text', 'link', 'int', 'float',
                        'list', 'date', 'datetime', 'bool', 'user', 'version'
                    )),
    is_required     BOOLEAN NOT NULL DEFAULT FALSE,
    is_for_all      BOOLEAN NOT NULL DEFAULT FALSE,
    is_filter       BOOLEAN NOT NULL DEFAULT TRUE,
    searchable      BOOLEAN NOT NULL DEFAULT FALSE,
    editable        BOOLEAN NOT NULL DEFAULT TRUE,
    multi_value     BOOLEAN NOT NULL DEFAULT FALSE,
    admin_only      BOOLEAN NOT NULL DEFAULT FALSE,
    default_value   TEXT,
    position        INT NOT NULL DEFAULT 1,
    settings        JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, customized_type, field_key)
);

CREATE TABLE custom_field_options (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    custom_field_id BIGINT NOT NULL,
    value           TEXT NOT NULL,
    position        INT NOT NULL DEFAULT 1,
    is_default      BOOLEAN NOT NULL DEFAULT FALSE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (custom_field_id, value),
    FOREIGN KEY (org_id, custom_field_id) REFERENCES custom_fields(org_id, id) ON DELETE CASCADE
);

CREATE TABLE custom_field_projects (
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    custom_field_id BIGINT NOT NULL,
    project_id      BIGINT NOT NULL,
    PRIMARY KEY (custom_field_id, project_id),
    FOREIGN KEY (org_id, custom_field_id) REFERENCES custom_fields(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE
);

CREATE TABLE custom_field_types (
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    custom_field_id BIGINT NOT NULL,
    type_id         BIGINT NOT NULL,
    PRIMARY KEY (custom_field_id, type_id),
    FOREIGN KEY (org_id, custom_field_id) REFERENCES custom_fields(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, type_id) REFERENCES wp_types(org_id, id) ON DELETE CASCADE
);

-- 11. Work Packages & Relations & Approval Execution
CREATE TABLE work_packages (
    id                      BIGSERIAL PRIMARY KEY,
    org_id                  BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id              BIGINT NOT NULL,
    type_id                 BIGINT NOT NULL,
    status_id               BIGINT NOT NULL,
    priority_id             BIGINT,
    category_id             BIGINT,
    version_id              BIGINT,
    author_id               BIGINT NOT NULL,
    assigned_to_id          BIGINT,
    responsible_id          BIGINT,
    parent_id               BIGINT,
    hierarchy_path          LTREE NOT NULL,
    subject                 TEXT NOT NULL,
    description             TEXT,
    start_date              DATE,
    due_date                DATE,
    duration                INT CHECK (duration IS NULL OR duration >= 0),
    done_ratio              INT NOT NULL DEFAULT 0 CHECK (done_ratio BETWEEN 0 AND 100),
    derived_done_ratio      INT,
    estimated_hours         DOUBLE PRECISION,
    derived_estimated_hours DOUBLE PRECISION,
    remaining_hours         DOUBLE PRECISION,
    schedule_manually       BOOLEAN NOT NULL DEFAULT TRUE,
    ignore_non_working_days BOOLEAN NOT NULL DEFAULT FALSE,
    story_points            INT,
    sprint_id               BIGINT,
    position                INT NOT NULL DEFAULT 0,
    lock_version            INT NOT NULL DEFAULT 0,
    custom_data             JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK (due_date IS NULL OR start_date IS NULL OR due_date >= start_date),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, type_id) REFERENCES wp_types(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, status_id) REFERENCES wp_statuses(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, priority_id) REFERENCES priorities(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, category_id) REFERENCES categories(org_id, id) ON DELETE SET NULL (category_id),
    FOREIGN KEY (org_id, version_id) REFERENCES versions(org_id, id) ON DELETE SET NULL (version_id),
    FOREIGN KEY (org_id, author_id) REFERENCES users(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, assigned_to_id) REFERENCES users(org_id, id) ON DELETE SET NULL (assigned_to_id),
    FOREIGN KEY (org_id, responsible_id) REFERENCES users(org_id, id) ON DELETE SET NULL (responsible_id),
    FOREIGN KEY (org_id, parent_id) REFERENCES work_packages(org_id, id) ON DELETE SET NULL (parent_id)
);
CREATE INDEX idx_wp_org_project_id_desc ON work_packages (org_id, project_id, id DESC);
CREATE INDEX idx_wp_org_status_updated ON work_packages (org_id, status_id, updated_at DESC);
CREATE INDEX idx_wp_org_assignee_due ON work_packages (org_id, assigned_to_id, due_date);
CREATE INDEX idx_wp_org_parent ON work_packages (org_id, parent_id);
CREATE INDEX idx_wp_hierarchy_path_gist ON work_packages USING GIST (hierarchy_path);
CREATE INDEX idx_wp_custom_data_gin ON work_packages USING GIN (custom_data jsonb_path_ops);
CREATE INDEX idx_wp_subject_trgm ON work_packages USING GIN (subject gin_trgm_ops);
CREATE INDEX idx_wp_description_trgm ON work_packages USING GIN (description gin_trgm_ops);

CREATE TABLE work_package_relations (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    from_id         BIGINT NOT NULL,
    to_id           BIGINT NOT NULL,
    relation_type   TEXT NOT NULL CHECK (relation_type IN (
                        'blocks', 'precedes', 'follows', 'relates',
                        'duplicates', 'includes', 'requires', 'partof'
                    )),
    lag             INT CHECK (lag IS NULL OR lag BETWEEN -2000 AND 2000),
    description     TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CHECK (from_id <> to_id),
    UNIQUE (org_id, from_id, to_id, relation_type),
    FOREIGN KEY (org_id, from_id) REFERENCES work_packages(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, to_id) REFERENCES work_packages(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_wp_relations_from ON work_package_relations (org_id, from_id);
CREATE INDEX idx_wp_relations_to ON work_package_relations (org_id, to_id);

CREATE TABLE work_package_approval_requests (
    id                      BIGSERIAL PRIMARY KEY,
    org_id                  BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    work_package_id         BIGINT NOT NULL,
    gate_id                 BIGINT NOT NULL,
    from_status_id          BIGINT NOT NULL,
    target_status_id        BIGINT NOT NULL,
    reject_to_status_id     BIGINT NOT NULL,
    requested_by_id         BIGINT NOT NULL,
    current_step_order      INT NOT NULL DEFAULT 1,
    total_steps             INT NOT NULL DEFAULT 1,
    status                  TEXT NOT NULL DEFAULT 'pending'
                            CHECK (status IN ('pending', 'approved', 'rejected', 'cancelled')),
    resolved_at             TIMESTAMPTZ,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    FOREIGN KEY (org_id, work_package_id) REFERENCES work_packages(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, gate_id) REFERENCES workflow_approval_gates(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, from_status_id) REFERENCES wp_statuses(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, target_status_id) REFERENCES wp_statuses(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, reject_to_status_id) REFERENCES wp_statuses(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, requested_by_id) REFERENCES users(org_id, id) ON DELETE RESTRICT
);
CREATE UNIQUE INDEX uq_wp_pending_approval ON work_package_approval_requests (work_package_id)
    WHERE status = 'pending';
CREATE INDEX idx_wp_approval_req_org_status ON work_package_approval_requests (org_id, status, work_package_id);

CREATE TABLE work_package_approval_decisions (
    id                      BIGSERIAL PRIMARY KEY,
    org_id                  BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    request_id              BIGINT NOT NULL,
    step_id                 BIGINT NOT NULL,
    step_order              INT NOT NULL,
    expected_approver_id    BIGINT,
    actual_approver_id      BIGINT,
    delegation_id           BIGINT,
    delegation_note         TEXT,
    decision                TEXT NOT NULL DEFAULT 'pending'
                            CHECK (decision IN ('pending', 'approved', 'rejected', 'skipped')),
    reason                  TEXT,
    decided_at              TIMESTAMPTZ,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (request_id, step_order),
    CHECK (decision <> 'rejected' OR (reason IS NOT NULL AND LENGTH(TRIM(reason)) > 0)),
    FOREIGN KEY (org_id, request_id) REFERENCES work_package_approval_requests(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, step_id) REFERENCES workflow_approval_steps(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, expected_approver_id) REFERENCES users(org_id, id) ON DELETE SET NULL (expected_approver_id),
    FOREIGN KEY (org_id, actual_approver_id) REFERENCES users(org_id, id) ON DELETE SET NULL (actual_approver_id),
    FOREIGN KEY (org_id, delegation_id) REFERENCES approval_delegations(org_id, id) ON DELETE SET NULL (delegation_id)
);
CREATE INDEX idx_wp_approval_dec_pending ON work_package_approval_decisions (org_id, expected_approver_id, decision);
CREATE INDEX idx_wp_approval_dec_req ON work_package_approval_decisions (org_id, request_id);

-- 12. Journals (tstzrange + GiST Exclusion + Internal Comments + pg_trgm)
CREATE TABLE journals (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    journable_type  TEXT NOT NULL CHECK (journable_type IN ('WorkPackage', 'WikiPage', 'TimeEntry')),
    journable_id    BIGINT NOT NULL,
    user_id         BIGINT NOT NULL,
    version         INT NOT NULL DEFAULT 1,
    notes           TEXT,
    restricted      BOOLEAN NOT NULL DEFAULT FALSE,
    cause           JSONB NOT NULL DEFAULT '{}'::jsonb,
    validity_period TSTZRANGE NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, journable_type, journable_id, version),
    CHECK (NOT isempty(validity_period)),
    CONSTRAINT excl_journals_validity EXCLUDE USING GIST (
        org_id WITH =,
        journable_type WITH =,
        journable_id WITH =,
        validity_period WITH &&
    ),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE RESTRICT
);
CREATE INDEX idx_journals_journable ON journals (org_id, journable_type, journable_id, version);
CREATE INDEX idx_journals_notes_trgm ON journals USING GIN (notes gin_trgm_ops) WHERE notes IS NOT NULL;
CREATE INDEX idx_journals_validity_gist ON journals USING GIST (validity_period);

CREATE TABLE journal_changes (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    journal_id  BIGINT NOT NULL,
    field_name  TEXT NOT NULL,
    old_value   JSONB,
    new_value   JSONB,
    FOREIGN KEY (org_id, journal_id) REFERENCES journals(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_journal_changes_journal ON journal_changes (journal_id);
CREATE INDEX idx_journal_changes_org_field ON journal_changes (org_id, field_name);

-- 13. Attachments, Watchers, Notifications, Saved Queries, Dashboards
CREATE TABLE attachments (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    container_type  TEXT NOT NULL CHECK (container_type IN ('WorkPackage', 'WikiPage')),
    container_id    BIGINT NOT NULL,
    filename        TEXT NOT NULL,
    disk_path       TEXT NOT NULL,
    content_type    TEXT NOT NULL DEFAULT 'application/octet-stream',
    filesize        BIGINT NOT NULL CHECK (filesize >= 0),
    sha256          CHAR(64) NOT NULL,
    description     TEXT,
    author_id       BIGINT NOT NULL,
    downloads       INT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (org_id, author_id) REFERENCES users(org_id, id) ON DELETE RESTRICT
);
CREATE INDEX idx_attachments_container ON attachments (org_id, container_type, container_id);
CREATE INDEX idx_attachments_sha256 ON attachments (org_id, sha256);

CREATE TABLE watchers (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    watchable_type  TEXT NOT NULL CHECK (watchable_type IN ('WorkPackage', 'WikiPage')),
    watchable_id    BIGINT NOT NULL,
    user_id         BIGINT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, watchable_type, watchable_id, user_id),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_watchers_org_user ON watchers (org_id, user_id);

CREATE TABLE notifications (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    recipient_id    BIGINT NOT NULL,
    actor_id        BIGINT,
    resource_type   TEXT NOT NULL,
    resource_id     BIGINT NOT NULL,
    journal_id      BIGINT,
    reason          TEXT NOT NULL,
    payload         JSONB NOT NULL DEFAULT '{}'::jsonb,
    read_at         TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (org_id, recipient_id) REFERENCES users(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, actor_id) REFERENCES users(org_id, id) ON DELETE SET NULL (actor_id),
    FOREIGN KEY (org_id, journal_id) REFERENCES journals(org_id, id) ON DELETE SET NULL (journal_id)
);
CREATE INDEX idx_notifications_recipient ON notifications (org_id, recipient_id, read_at, created_at DESC);

CREATE TABLE saved_queries (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id          BIGINT,
    user_id             BIGINT NOT NULL,
    name                TEXT NOT NULL,
    is_public           BOOLEAN NOT NULL DEFAULT FALSE,
    starred             BOOLEAN NOT NULL DEFAULT FALSE,
    include_subprojects BOOLEAN NOT NULL DEFAULT TRUE,
    show_hierarchies    BOOLEAN NOT NULL DEFAULT TRUE,
    display_sums        BOOLEAN NOT NULL DEFAULT FALSE,
    filters             JSONB NOT NULL DEFAULT '[]'::jsonb,
    columns             JSONB NOT NULL DEFAULT '["id","subject","type","status","priority","assigned_to","updated_at"]'::jsonb,
    sort_by             JSONB NOT NULL DEFAULT '[["id","desc"]]'::jsonb,
    group_by            TEXT,
    timeline_visible    BOOLEAN NOT NULL DEFAULT FALSE,
    timeline_zoom_level TEXT DEFAULT 'days',
    timestamps          JSONB NOT NULL DEFAULT '[]'::jsonb,
    options             JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);
CREATE INDEX idx_saved_queries_org_proj ON saved_queries (org_id, project_id, is_public);
CREATE INDEX idx_saved_queries_org_user ON saved_queries (org_id, user_id);

CREATE TABLE dashboards (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    dashboard_type  TEXT NOT NULL CHECK (dashboard_type IN ('my_page', 'project_overview')),
    project_id      BIGINT,
    user_id         BIGINT,
    name            TEXT NOT NULL DEFAULT 'Dashboard',
    row_count       INT NOT NULL DEFAULT 6,
    column_count    INT NOT NULL DEFAULT 4,
    widgets         JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX uq_dashboards_my_page ON dashboards (org_id, user_id)
    WHERE dashboard_type = 'my_page';
CREATE UNIQUE INDEX uq_dashboards_project_overview ON dashboards (org_id, project_id)
    WHERE dashboard_type = 'project_overview';
