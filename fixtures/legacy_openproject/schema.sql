-- Synthetic Legacy OpenProject PostgreSQL Schema (for openhelm-migrate v1 verification)
-- Mirrors OpenProject's legacy schema tables (in-scope + out-of-scope) cleanly.

CREATE EXTENSION IF NOT EXISTS btree_gist;

-- 1. Users, Credentials, Auth Providers & Groups
CREATE TABLE users (
    id                  BIGSERIAL PRIMARY KEY,
    login               VARCHAR(256) NOT NULL DEFAULT '',
    firstname           VARCHAR(256) NOT NULL DEFAULT '',
    lastname            VARCHAR(256) NOT NULL DEFAULT '',
    mail                VARCHAR(256) NOT NULL DEFAULT '',
    admin               BOOLEAN NOT NULL DEFAULT FALSE,
    status              INTEGER NOT NULL DEFAULT 1,
    language            VARCHAR(10) DEFAULT 'en',
    type                VARCHAR(256) NOT NULL DEFAULT 'User',
    identity_url        VARCHAR(256),
    ldap_auth_source_id BIGINT,
    last_login_on       TIMESTAMP WITHOUT TIME ZONE,
    failed_login_count  INTEGER NOT NULL DEFAULT 0,
    last_failed_login_on TIMESTAMP WITHOUT TIME ZONE,
    first_login         BOOLEAN NOT NULL DEFAULT TRUE,
    force_password_change BOOLEAN DEFAULT FALSE,
    created_at          TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE user_passwords (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    hashed_password VARCHAR(256) NOT NULL,
    salt            VARCHAR(64),
    type            VARCHAR(256) NOT NULL DEFAULT 'UserPassword::Bcrypt',
    created_at      TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE auth_providers (
    id                      BIGSERIAL PRIMARY KEY,
    type                    VARCHAR(256) NOT NULL,
    slug                    VARCHAR(256) NOT NULL UNIQUE,
    display_name            VARCHAR(256) NOT NULL,
    available               BOOLEAN NOT NULL DEFAULT TRUE,
    limit_self_registration BOOLEAN NOT NULL DEFAULT FALSE,
    options                 JSONB NOT NULL DEFAULT '{}'::jsonb,
    creator_id              BIGINT REFERENCES users(id) ON DELETE SET NULL,
    created_at              TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE ldap_auth_sources (
    id                BIGSERIAL PRIMARY KEY,
    name              VARCHAR(256) NOT NULL,
    host              VARCHAR(256) NOT NULL,
    port              INTEGER NOT NULL DEFAULT 389,
    account           VARCHAR(256),
    account_password  VARCHAR(256),
    base_dn           VARCHAR(256),
    attr_login        VARCHAR(128) DEFAULT 'uid',
    attr_firstname    VARCHAR(128) DEFAULT 'givenName',
    attr_lastname     VARCHAR(128) DEFAULT 'sn',
    attr_mail         VARCHAR(128) DEFAULT 'mail',
    onthefly_register BOOLEAN NOT NULL DEFAULT FALSE,
    tls_mode          INTEGER NOT NULL DEFAULT 0,
    verify_peer       BOOLEAN NOT NULL DEFAULT TRUE,
    tls_certificate_string TEXT,
    filter_string     TEXT,
    created_at        TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at        TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE user_auth_provider_links (
    id               BIGSERIAL PRIMARY KEY,
    user_id          BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    auth_provider_id BIGINT NOT NULL REFERENCES auth_providers(id) ON DELETE CASCADE,
    external_id      VARCHAR(256) NOT NULL,
    created_at       TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at       TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    UNIQUE (auth_provider_id, external_id)
);

CREATE TABLE group_users (
    group_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    user_id  BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, user_id)
);

-- 2. Roles & Permissions
CREATE TABLE roles (
    id       BIGSERIAL PRIMARY KEY,
    name     VARCHAR(256) NOT NULL,
    type     VARCHAR(128) NOT NULL DEFAULT 'ProjectRole',
    builtin  INTEGER NOT NULL DEFAULT 0,
    position INTEGER NOT NULL DEFAULT 1,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE role_permissions (
    id         BIGSERIAL PRIMARY KEY,
    role_id    BIGINT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    permission VARCHAR(256) NOT NULL,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    UNIQUE (role_id, permission)
);

-- 3. Projects, Modules, Members
CREATE TABLE projects (
    id                 BIGSERIAL PRIMARY KEY,
    name               VARCHAR(256) NOT NULL,
    description        TEXT,
    public             BOOLEAN NOT NULL DEFAULT TRUE,
    parent_id          BIGINT REFERENCES projects(id) ON DELETE SET NULL,
    identifier         VARCHAR(256) NOT NULL UNIQUE,
    active             BOOLEAN NOT NULL DEFAULT TRUE,
    lft                INTEGER,
    rgt                INTEGER,
    status_code        INTEGER,
    status_explanation TEXT,
    created_at         TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at         TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE enabled_modules (
    id         BIGSERIAL PRIMARY KEY,
    project_id BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       VARCHAR(256) NOT NULL,
    UNIQUE (project_id, name)
);

CREATE TABLE members (
    id          BIGSERIAL PRIMARY KEY,
    user_id     BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id  BIGINT REFERENCES projects(id) ON DELETE CASCADE,
    entity_type VARCHAR(128),
    entity_id   BIGINT,
    created_at  TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE member_roles (
    id             BIGSERIAL PRIMARY KEY,
    member_id      BIGINT NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    role_id        BIGINT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    inherited_from BIGINT
);

-- 4. Colors, Types, Statuses, Workflows, Enumerations, Categories, Versions
CREATE TABLE colors (
    id         BIGSERIAL PRIMARY KEY,
    name       VARCHAR(256) NOT NULL,
    hexcode    VARCHAR(32) NOT NULL,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE types (
    id            BIGSERIAL PRIMARY KEY,
    name          VARCHAR(256) NOT NULL,
    position      INTEGER NOT NULL DEFAULT 1,
    is_in_roadmap BOOLEAN NOT NULL DEFAULT TRUE,
    is_milestone  BOOLEAN NOT NULL DEFAULT FALSE,
    is_default    BOOLEAN NOT NULL DEFAULT FALSE,
    is_standard   BOOLEAN NOT NULL DEFAULT FALSE,
    color_id      BIGINT REFERENCES colors(id) ON DELETE SET NULL,
    description   TEXT,
    attribute_groups TEXT,
    created_at    TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at    TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE projects_types (
    project_id BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    type_id    BIGINT NOT NULL REFERENCES types(id) ON DELETE CASCADE,
    PRIMARY KEY (project_id, type_id)
);

CREATE TABLE statuses (
    id                   BIGSERIAL PRIMARY KEY,
    name                 VARCHAR(256) NOT NULL,
    is_closed            BOOLEAN NOT NULL DEFAULT FALSE,
    is_default           BOOLEAN NOT NULL DEFAULT FALSE,
    is_readonly          BOOLEAN NOT NULL DEFAULT FALSE,
    excluded_from_totals BOOLEAN NOT NULL DEFAULT FALSE,
    position             INTEGER NOT NULL DEFAULT 1,
    default_done_ratio   INTEGER DEFAULT 0,
    color_id             BIGINT REFERENCES colors(id) ON DELETE SET NULL,
    created_at           TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at           TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE workflows (
    id            BIGSERIAL PRIMARY KEY,
    type_id       BIGINT NOT NULL REFERENCES types(id) ON DELETE CASCADE,
    old_status_id BIGINT NOT NULL REFERENCES statuses(id) ON DELETE CASCADE,
    new_status_id BIGINT NOT NULL REFERENCES statuses(id) ON DELETE CASCADE,
    role_id       BIGINT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    assignee      BOOLEAN NOT NULL DEFAULT FALSE,
    author        BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE TABLE enumerations (
    id         BIGSERIAL PRIMARY KEY,
    name       VARCHAR(256) NOT NULL,
    position   INTEGER NOT NULL DEFAULT 1,
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    type       VARCHAR(128) NOT NULL,
    active     BOOLEAN NOT NULL DEFAULT TRUE,
    project_id BIGINT,
    parent_id  BIGINT,
    color_id   BIGINT REFERENCES colors(id) ON DELETE SET NULL,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE categories (
    id             BIGSERIAL PRIMARY KEY,
    project_id     BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name           VARCHAR(256) NOT NULL,
    assigned_to_id BIGINT REFERENCES users(id) ON DELETE SET NULL,
    created_at     TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at     TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE versions (
    id              BIGSERIAL PRIMARY KEY,
    project_id      BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name            VARCHAR(256) NOT NULL,
    description     TEXT,
    start_date      DATE,
    effective_date  DATE,
    status          VARCHAR(64) NOT NULL DEFAULT 'open',
    sharing         VARCHAR(64) NOT NULL DEFAULT 'none',
    wiki_page_title VARCHAR(256),
    created_at      TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

-- 5. Custom Fields, Options, Values
CREATE TABLE custom_fields (
    id               BIGSERIAL PRIMARY KEY,
    type             VARCHAR(128) NOT NULL DEFAULT 'WorkPackageCustomField',
    name             VARCHAR(256) NOT NULL DEFAULT '',
    field_format     VARCHAR(64) NOT NULL,
    regexp           VARCHAR(256),
    min_length       INTEGER,
    max_length       INTEGER,
    is_required      BOOLEAN NOT NULL DEFAULT FALSE,
    is_for_all       BOOLEAN NOT NULL DEFAULT FALSE,
    is_filter        BOOLEAN NOT NULL DEFAULT FALSE,
    searchable       BOOLEAN NOT NULL DEFAULT FALSE,
    editable         BOOLEAN NOT NULL DEFAULT TRUE,
    multi_value      BOOLEAN NOT NULL DEFAULT FALSE,
    admin_only       BOOLEAN NOT NULL DEFAULT FALSE,
    default_value    TEXT,
    position         INTEGER NOT NULL DEFAULT 1,
    content_right_to_left BOOLEAN NOT NULL DEFAULT FALSE,
    allow_non_open_versions BOOLEAN NOT NULL DEFAULT FALSE,
    created_at       TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at       TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE custom_options (
    id              BIGSERIAL PRIMARY KEY,
    custom_field_id BIGINT NOT NULL REFERENCES custom_fields(id) ON DELETE CASCADE,
    position        INTEGER NOT NULL DEFAULT 1,
    default_value   BOOLEAN NOT NULL DEFAULT FALSE,
    value           TEXT NOT NULL,
    created_at      TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE custom_fields_projects (
    custom_field_id BIGINT NOT NULL REFERENCES custom_fields(id) ON DELETE CASCADE,
    project_id      BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    PRIMARY KEY (custom_field_id, project_id)
);

CREATE TABLE custom_fields_types (
    custom_field_id BIGINT NOT NULL REFERENCES custom_fields(id) ON DELETE CASCADE,
    type_id         BIGINT NOT NULL REFERENCES types(id) ON DELETE CASCADE,
    PRIMARY KEY (custom_field_id, type_id)
);

CREATE TABLE custom_values (
    id              BIGSERIAL PRIMARY KEY,
    customized_type VARCHAR(128) NOT NULL,
    customized_id   BIGINT NOT NULL,
    custom_field_id BIGINT NOT NULL REFERENCES custom_fields(id) ON DELETE CASCADE,
    value           TEXT
);

-- 6. Work Packages & Relations
CREATE TABLE work_packages (
    id                      BIGSERIAL PRIMARY KEY,
    type_id                 BIGINT NOT NULL REFERENCES types(id),
    project_id              BIGINT NOT NULL REFERENCES projects(id),
    subject                 VARCHAR(256) NOT NULL,
    description             TEXT,
    due_date                DATE,
    category_id             BIGINT REFERENCES categories(id),
    status_id               BIGINT NOT NULL REFERENCES statuses(id),
    assigned_to_id          BIGINT REFERENCES users(id),
    priority_id             BIGINT REFERENCES enumerations(id),
    version_id              BIGINT REFERENCES versions(id),
    author_id               BIGINT NOT NULL REFERENCES users(id),
    lock_version            INTEGER NOT NULL DEFAULT 0,
    done_ratio              INTEGER NOT NULL DEFAULT 0,
    derived_done_ratio      INTEGER,
    estimated_hours         DOUBLE PRECISION,
    derived_estimated_hours DOUBLE PRECISION,
    derived_remaining_hours DOUBLE PRECISION,
    start_date              DATE,
    duration                INTEGER,
    parent_id               BIGINT REFERENCES work_packages(id),
    responsible_id          BIGINT REFERENCES users(id),
    schedule_manually       BOOLEAN NOT NULL DEFAULT TRUE,
    ignore_non_working_days BOOLEAN NOT NULL DEFAULT FALSE,
    story_points            INTEGER,
    sprint_id               BIGINT,
    position                INTEGER NOT NULL DEFAULT 0,
    created_at              TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE relations (
    id            BIGSERIAL PRIMARY KEY,
    from_id       BIGINT NOT NULL REFERENCES work_packages(id) ON DELETE CASCADE,
    to_id         BIGINT NOT NULL REFERENCES work_packages(id) ON DELETE CASCADE,
    relation_type VARCHAR(64) NOT NULL,
    lag           INTEGER,
    description   TEXT,
    created_at    TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

-- 7. Journals, WorkPackageJournals, CustomizableJournals, AttachableJournals
CREATE TABLE work_package_journals (
    id              BIGSERIAL PRIMARY KEY,
    type_id         BIGINT NOT NULL,
    project_id      BIGINT NOT NULL,
    subject         VARCHAR(256) NOT NULL,
    description     TEXT,
    due_date        DATE,
    category_id     BIGINT,
    status_id       BIGINT NOT NULL,
    assigned_to_id  BIGINT,
    priority_id     BIGINT,
    version_id      BIGINT,
    author_id       BIGINT NOT NULL,
    done_ratio      INTEGER NOT NULL DEFAULT 0,
    estimated_hours DOUBLE PRECISION,
    start_date      DATE,
    duration        INTEGER,
    parent_id       BIGINT,
    responsible_id  BIGINT,
    schedule_manually BOOLEAN DEFAULT TRUE,
    ignore_non_working_days BOOLEAN DEFAULT FALSE,
    story_points INTEGER,
    sprint_id BIGINT
);

CREATE TABLE journals (
    id              BIGSERIAL PRIMARY KEY,
    journable_type  VARCHAR(128) NOT NULL,
    journable_id    BIGINT NOT NULL,
    user_id         BIGINT NOT NULL REFERENCES users(id),
    notes           TEXT,
    restricted      BOOLEAN NOT NULL DEFAULT FALSE,
    version         INTEGER NOT NULL DEFAULT 1,
    data_id         BIGINT,
    data_type       VARCHAR(128),
    cause           JSONB NOT NULL DEFAULT '{}'::jsonb,
    validity_period TSTZRANGE NOT NULL,
    created_at      TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE customizable_journals (
    id              BIGSERIAL PRIMARY KEY,
    journal_id      BIGINT NOT NULL REFERENCES journals(id) ON DELETE CASCADE,
    custom_field_id BIGINT NOT NULL REFERENCES custom_fields(id) ON DELETE CASCADE,
    value           TEXT
);

CREATE TABLE attachable_journals (
    id            BIGSERIAL PRIMARY KEY,
    journal_id    BIGINT NOT NULL REFERENCES journals(id) ON DELETE CASCADE,
    attachment_id BIGINT NOT NULL,
    filename      VARCHAR(256) NOT NULL
);

-- 8. Attachments, Watchers, Queries, Views
CREATE TABLE attachments (
    id             BIGSERIAL PRIMARY KEY,
    container_id   BIGINT,
    container_type VARCHAR(128),
    filename       VARCHAR(256) NOT NULL,
    disk_filename  VARCHAR(256) NOT NULL DEFAULT '',
    filesize       BIGINT NOT NULL DEFAULT 0,
    content_type   VARCHAR(256) DEFAULT 'application/octet-stream',
    digest         VARCHAR(64) NOT NULL DEFAULT '',
    downloads      INTEGER NOT NULL DEFAULT 0,
    author_id      BIGINT NOT NULL REFERENCES users(id),
    description    TEXT,
    file           VARCHAR(256),
    created_at     TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at     TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE watchers (
    id             BIGSERIAL PRIMARY KEY,
    watchable_type VARCHAR(128) NOT NULL,
    watchable_id   BIGINT NOT NULL,
    user_id        BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE
);

CREATE TABLE queries (
    id                  BIGSERIAL PRIMARY KEY,
    project_id          BIGINT REFERENCES projects(id) ON DELETE CASCADE,
    name                VARCHAR(256) NOT NULL,
    filters             TEXT,
    user_id             BIGINT NOT NULL REFERENCES users(id),
    public              BOOLEAN NOT NULL DEFAULT FALSE,
    column_names        TEXT,
    sort_criteria       TEXT,
    group_by            VARCHAR(256),
    display_sums        BOOLEAN NOT NULL DEFAULT FALSE,
    timeline_visible    BOOLEAN NOT NULL DEFAULT FALSE,
    show_hierarchies    BOOLEAN NOT NULL DEFAULT TRUE,
    include_subprojects BOOLEAN NOT NULL DEFAULT TRUE,
    starred             BOOLEAN NOT NULL DEFAULT FALSE,
    timeline_zoom_level INTEGER NOT NULL DEFAULT 0,
    hidden              BOOLEAN NOT NULL DEFAULT FALSE,
    created_at          TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE views (
    id         BIGSERIAL PRIMARY KEY,
    query_id   BIGINT NOT NULL REFERENCES queries(id) ON DELETE CASCADE,
    type       VARCHAR(128) NOT NULL DEFAULT 'work_packages_table',
    options    JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

-- 9. Out-of-Scope Legacy Tables (MUST be explicitly counted & skipped by openhelm-migrate)
CREATE TABLE meetings (
    id         BIGSERIAL PRIMARY KEY,
    title      VARCHAR(256) NOT NULL,
    project_id BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    author_id  BIGINT NOT NULL REFERENCES users(id),
    start_time TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    duration   DOUBLE PRECISION DEFAULT 1.0,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE meeting_participants (
    id         BIGSERIAL PRIMARY KEY,
    meeting_id BIGINT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    user_id    BIGINT NOT NULL REFERENCES users(id),
    invited    BOOLEAN NOT NULL DEFAULT TRUE,
    attended   BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE TABLE news (
    id          BIGSERIAL PRIMARY KEY,
    project_id  BIGINT REFERENCES projects(id) ON DELETE CASCADE,
    title       VARCHAR(256) NOT NULL,
    summary     VARCHAR(256),
    description TEXT,
    author_id   BIGINT NOT NULL REFERENCES users(id),
    created_at  TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE forums (
    id          BIGSERIAL PRIMARY KEY,
    project_id  BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name        VARCHAR(256) NOT NULL,
    description VARCHAR(256),
    position    INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE messages (
    id         BIGSERIAL PRIMARY KEY,
    forum_id   BIGINT NOT NULL REFERENCES forums(id) ON DELETE CASCADE,
    subject    VARCHAR(256) NOT NULL,
    content    TEXT,
    author_id  BIGINT NOT NULL REFERENCES users(id),
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE documents (
    id          BIGSERIAL PRIMARY KEY,
    project_id  BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    title       VARCHAR(256) NOT NULL,
    description TEXT,
    created_at  TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE budgets (
    id          BIGSERIAL PRIMARY KEY,
    project_id  BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    author_id   BIGINT NOT NULL REFERENCES users(id),
    subject     VARCHAR(256) NOT NULL,
    description TEXT,
    fixed_date  DATE NOT NULL DEFAULT CURRENT_DATE,
    created_at  TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE labor_budget_items (
    id        BIGSERIAL PRIMARY KEY,
    budget_id BIGINT NOT NULL REFERENCES budgets(id) ON DELETE CASCADE,
    user_id   BIGINT NOT NULL REFERENCES users(id),
    hours     DOUBLE PRECISION NOT NULL DEFAULT 0,
    comments  VARCHAR(256)
);

CREATE TABLE material_budget_items (
    id        BIGSERIAL PRIMARY KEY,
    budget_id BIGINT NOT NULL REFERENCES budgets(id) ON DELETE CASCADE,
    units     DOUBLE PRECISION NOT NULL DEFAULT 0,
    comments  VARCHAR(256)
);

-- =============================================================================
-- M3.2 Migrator v2 Legacy Agile & Calendar Tables
-- =============================================================================

CREATE TABLE settings (
    id         BIGSERIAL PRIMARY KEY,
    name       VARCHAR(255) NOT NULL,
    value      TEXT,
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE non_working_days (
    id         BIGSERIAL PRIMARY KEY,
    name       VARCHAR(255) NOT NULL,
    date       DATE NOT NULL,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE sprints (
    id           BIGSERIAL PRIMARY KEY,
    project_id   BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name         VARCHAR(255) NOT NULL,
    status       VARCHAR(32) NOT NULL DEFAULT 'in_planning',
    start_date   DATE NOT NULL,
    finish_date  DATE NOT NULL,
    sharing      VARCHAR(32) NOT NULL DEFAULT 'none',
    started_at   TIMESTAMP WITHOUT TIME ZONE,
    completed_at TIMESTAMP WITHOUT TIME ZONE,
    created_at   TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at   TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE sprint_goals (
    id         BIGSERIAL PRIMARY KEY,
    sprint_id  BIGINT NOT NULL REFERENCES sprints(id) ON DELETE CASCADE,
    text       TEXT NOT NULL
);

CREATE TABLE version_settings (
    id         BIGSERIAL PRIMARY KEY,
    project_id BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    version_id BIGINT NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
    display    INTEGER NOT NULL DEFAULT 1
);

ALTER TABLE work_packages
    ADD CONSTRAINT fk_legacy_work_packages_sprint
    FOREIGN KEY (sprint_id) REFERENCES sprints(id) ON DELETE SET NULL;

CREATE TABLE grids (
    id           BIGSERIAL PRIMARY KEY,
    type         VARCHAR(255) NOT NULL,
    project_id   BIGINT REFERENCES projects(id) ON DELETE CASCADE,
    user_id      BIGINT REFERENCES users(id) ON DELETE SET NULL,
    name         VARCHAR(255),
    options      TEXT,
    linked_type  VARCHAR(128),
    linked_id    BIGINT,
    column_count INTEGER NOT NULL DEFAULT 0,
    row_count    INTEGER NOT NULL DEFAULT 0,
    created_at   TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at   TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE grid_widgets (
    id           BIGSERIAL PRIMARY KEY,
    grid_id      BIGINT NOT NULL REFERENCES grids(id) ON DELETE CASCADE,
    start_row    INTEGER NOT NULL DEFAULT 1,
    end_row      INTEGER NOT NULL DEFAULT 2,
    start_column INTEGER NOT NULL DEFAULT 1,
    end_column   INTEGER NOT NULL DEFAULT 2,
    identifier   VARCHAR(255) NOT NULL,
    options      TEXT
);

CREATE TABLE ordered_work_packages (
    id              BIGSERIAL PRIMARY KEY,
    query_id        BIGINT NOT NULL REFERENCES queries(id) ON DELETE CASCADE,
    work_package_id BIGINT NOT NULL REFERENCES work_packages(id) ON DELETE CASCADE,
    position        INTEGER NOT NULL DEFAULT 0
);

-- =============================================================================
-- M4.2 Migrator v3 Legacy Wiki, Time & Costs Tables
-- =============================================================================

CREATE TABLE wikis (
    id         BIGSERIAL PRIMARY KEY,
    project_id BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    start_page VARCHAR(255) NOT NULL DEFAULT 'Wiki',
    status     INTEGER NOT NULL DEFAULT 1,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE wiki_pages (
    id           BIGSERIAL PRIMARY KEY,
    wiki_id      BIGINT NOT NULL REFERENCES wikis(id) ON DELETE CASCADE,
    title        VARCHAR(255) NOT NULL,
    slug         VARCHAR(255) NOT NULL,
    parent_id    BIGINT REFERENCES wiki_pages(id) ON DELETE SET NULL,
    protected    BOOLEAN NOT NULL DEFAULT FALSE,
    author_id    BIGINT NOT NULL REFERENCES users(id),
    lock_version INTEGER NOT NULL DEFAULT 0,
    text         TEXT,
    created_at   TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at   TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE wiki_page_journals (
    id        BIGSERIAL PRIMARY KEY,
    author_id BIGINT NOT NULL REFERENCES users(id),
    text      TEXT
);

CREATE TABLE wiki_redirects (
    id           BIGSERIAL PRIMARY KEY,
    wiki_id      BIGINT NOT NULL REFERENCES wikis(id) ON DELETE CASCADE,
    title        VARCHAR(255) NOT NULL,
    redirects_to VARCHAR(255) NOT NULL,
    created_at   TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE time_entry_activities_projects (
    id          BIGSERIAL PRIMARY KEY,
    activity_id BIGINT NOT NULL REFERENCES enumerations(id) ON DELETE CASCADE,
    project_id  BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    active      BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE TABLE cost_types (
    id          BIGSERIAL PRIMARY KEY,
    name        VARCHAR(255) NOT NULL,
    unit        VARCHAR(255) NOT NULL,
    unit_plural VARCHAR(255) NOT NULL,
    "default"   BOOLEAN NOT NULL DEFAULT FALSE,
    deleted_at  TIMESTAMP WITHOUT TIME ZONE
);

CREATE TABLE rates (
    id           BIGSERIAL PRIMARY KEY,
    valid_from   DATE NOT NULL,
    rate         NUMERIC(15, 4) NOT NULL,
    type         VARCHAR(64) NOT NULL,
    project_id   BIGINT REFERENCES projects(id) ON DELETE CASCADE,
    user_id      BIGINT REFERENCES users(id) ON DELETE CASCADE,
    cost_type_id BIGINT REFERENCES cost_types(id) ON DELETE CASCADE
);

CREATE TABLE time_entries (
    id               BIGSERIAL PRIMARY KEY,
    project_id       BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    user_id          BIGINT NOT NULL REFERENCES users(id),
    logged_by_id     BIGINT REFERENCES users(id),
    work_package_id  BIGINT REFERENCES work_packages(id) ON DELETE SET NULL,
    entity_type      VARCHAR(64),
    entity_id        BIGINT,
    activity_id      BIGINT REFERENCES enumerations(id),
    hours            DOUBLE PRECISION,
    comments         VARCHAR(1024),
    spent_on         DATE NOT NULL,
    start_time       INTEGER,
    time_zone        VARCHAR(128),
    ongoing          BOOLEAN NOT NULL DEFAULT FALSE,
    overridden_costs NUMERIC(15, 4),
    created_at       TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at       TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);

CREATE TABLE cost_entries (
    id               BIGSERIAL PRIMARY KEY,
    project_id       BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    user_id          BIGINT NOT NULL REFERENCES users(id),
    logged_by_id     BIGINT REFERENCES users(id),
    work_package_id  BIGINT REFERENCES work_packages(id) ON DELETE SET NULL,
    entity_type      VARCHAR(64),
    entity_id        BIGINT,
    cost_type_id     BIGINT NOT NULL REFERENCES cost_types(id),
    units            DOUBLE PRECISION NOT NULL,
    spent_on         DATE NOT NULL,
    comments         VARCHAR(1024) NOT NULL DEFAULT '',
    overridden_costs NUMERIC(15, 4),
    created_at       TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at       TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
);
