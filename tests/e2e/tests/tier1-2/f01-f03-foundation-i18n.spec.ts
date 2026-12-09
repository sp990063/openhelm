import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  type JsonObject,
  OpenHelmApiClient,
  type RawResponse,
  unwrapList,
} from '../../helpers/api';
import { uniqueIdentifier } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import {
  assertBilingualSwitch,
  assertNoMissingI18nKeys,
  bilingualLabel,
  getCurrentLocale,
  switchLanguage,
  toggleLanguage,
} from '../../helpers/i18n';
import { PgHelper } from '../../helpers/migrator';

const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SPEC_DIR, '../../../..');

const VERIFIED_ORG2_BCRYPT_HASH =
  '$2b$10$6FOrsQhmiZnGswf8L01vKO6.DbCnFO.85CPAFCVZLW8yGTjrDV01u';

function getDatabaseUrl(): string {
  return (
    process.env.OPENHELM_DATABASE_URL ||
    process.env.DATABASE_URL ||
    'postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm'
  );
}

async function fetchOpenApiSpec(api: OpenHelmApiClient): Promise<RawResponse> {
  const candidates = [
    '/api-docs/openapi.json',
    '/api/v1/openapi.json',
    '/openapi.json',
  ];
  for (const endpoint of candidates) {
    const res = await api.rawRequest('GET', endpoint, { skipAuth: true });
    if (res.status === 200 && res.json !== null) {
      return res;
    }
  }
  return api.rawRequest('GET', '/api-docs/openapi.json', { skipAuth: true });
}

test.describe('F01–F03: Foundation, PostgreSQL 17+ Multi-Tenant/Spatial & Bilingual i18n', () => {
  // =========================================================================
  // F01 — Monorepo, AGPLv3 & Health/Bootstrap (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('GET /healthz returns 200 OK JSON { status: "ok", db: "ok" } @tier1 @F01', async ({
    api,
  }) => {
    const raw = await api.rawRequest('GET', '/healthz', { skipAuth: true });
    expect(raw.status).toBe(200);
    expect(raw.headers.get('content-type')).toMatch(/application\/json/i);

    const health = await api.healthz();
    expect(health.status).toBe('ok');
    expect(health.db).toBe('ok');
  });

  test('OpenAPI docs and Swagger UI serve valid OpenAPI JSON metadata @tier1 @F01', async ({
    api,
  }) => {
    const swaggerRes = await api.rawRequest('GET', '/swagger-ui', { skipAuth: true });
    expect([200, 301, 302, 308]).toContain(swaggerRes.status);

    const specRes = await fetchOpenApiSpec(api);
    expect(specRes.status).toBe(200);
    expect(specRes.headers.get('content-type')).toMatch(/application\/json/i);
    expect(specRes.json).not.toBeNull();

    const doc = specRes.json as JsonObject;
    expect(typeof doc.openapi).toBe('string');
    expect(String(doc.openapi)).toMatch(/^3\./);
    expect(doc.paths).toBeDefined();

    const pathsObj = doc.paths as JsonObject;
    const pathKeys = Object.keys(pathsObj);
    expect(pathKeys.length).toBeGreaterThan(0);
    expect(
      pathKeys.some((p) => p.includes('/api/v1/auth/login') || p.includes('/healthz')),
    ).toBe(true);
  });

  test('Landing /login route renders OpenHelm title, AGPLv3 license reference, and zero page errors @tier1 @F01', async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    page.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    const licensePath = path.join(REPO_ROOT, 'LICENSE');
    const licenseText = await fs.readFile(licensePath, 'utf8');
    expect(licenseText).toContain('GNU AFFERO GENERAL PUBLIC LICENSE');
    expect(licenseText).toContain('Version 3');

    await page.goto('/login', { waitUntil: 'domcontentloaded' });
    await expect(page).toHaveTitle(/OpenHelm/i);
    await expect(page.locator('body')).toContainText(/OpenHelm/i);
    expect(pageErrors).toEqual([]);
  });

  test('Isolated test bootstrap createTestProject and createTestWp clean up deterministically @tier1 @F01', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const project = await createTestProject({
      name: `Bootstrap ${uniqueId('f01')}`,
    });
    expect(Number(project.id)).toBeGreaterThan(0);

    const wp = await createTestWp({
      project_id: project.id,
      subject: `WP ${uniqueId('f01')}`,
    });
    expect(Number(wp.id)).toBeGreaterThan(0);

    const fetchedProj = await adminApi.getProject(project.id);
    expect(String(fetchedProj.id)).toBe(String(project.id));

    const fetchedWp = await adminApi.getWorkPackage(wp.id);
    expect(String(fetchedWp.id)).toBe(String(wp.id));

    let manualProjId: number | string | null = null;
    let manualWpId: number | string | null = null;
    try {
      const manualProj = await adminApi.createProject({
        identifier: uniqueIdentifier('f01del'),
        name: `DeleteVerify ${uniqueId('f01')}`,
      });
      manualProjId = manualProj.id;
      const manualWp = await adminApi.createWorkPackage({
        project_id: manualProj.id,
        subject: `DeleteVerifyWP ${uniqueId('f01')}`,
      });
      manualWpId = manualWp.id;

      await adminApi.deleteWorkPackage(manualWp.id);
      manualWpId = null;
      const afterDeleteWp = await adminApi.rawRequest('GET', `/api/v1/work-packages/${manualWp.id}`);
      expect(afterDeleteWp.status).toBe(404);

      await adminApi.deleteProject(manualProj.id);
      manualProjId = null;
      const afterDeleteProj = await adminApi.rawRequest('GET', `/api/v1/projects/${manualProj.id}`);
      expect(afterDeleteProj.status).toBe(404);
    } finally {
      if (manualWpId !== null) {
        await adminApi.deleteWorkPackage(manualWpId).catch(() => undefined);
      }
      if (manualProjId !== null) {
        await adminApi.deleteProject(manualProjId).catch(() => undefined);
      }
    }
  });

  test('Core REST API endpoints return application/json envelopes with valid JSON payloads @tier1 @F01', async ({
    adminApi,
    createTestProject,
  }) => {
    const project = await createTestProject();

    const endpoints = [
      '/api/v1/projects',
      '/api/v1/admin/types',
      '/api/v1/admin/statuses',
      '/api/v1/admin/priorities',
    ];

    for (const ep of endpoints) {
      const res = await adminApi.rawRequest('GET', ep);
      expect(res.status).toBe(200);
      expect(res.headers.get('content-type')).toMatch(/application\/json/i);
      expect(res.json).not.toBeNull();
    }

    const projects = await adminApi.listProjects();
    expect(projects.some((p) => String(p.id) === String(project.id))).toBe(true);
    expect((await adminApi.listTypes()).length).toBeGreaterThan(0);
    expect((await adminApi.listStatuses()).length).toBeGreaterThan(0);
    expect((await adminApi.listPriorities()).length).toBeGreaterThan(0);
  });

  test('Authenticated /my/page shell loads cleanly with zero runtime pageerrors or 5xx responses @tier1 @F01', async ({
    authPage,
  }) => {
    const pageErrors: string[] = [];
    const serverErrors: Array<{ url: string; status: number }> = [];

    authPage.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });
    authPage.on('response', (res) => {
      if (res.status() >= 500) {
        serverErrors.push({ url: res.url(), status: res.status() });
      }
    });

    await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
    await expect(authPage.getByTestId('user-menu')).toBeVisible();

    await authPage.goto('/projects', { waitUntil: 'domcontentloaded' });
    await expect(authPage.getByTestId('user-menu')).toBeVisible();

    expect(pageErrors).toEqual([]);
    expect(serverErrors).toEqual([]);
  });

  test('Unauthenticated requests to protected API routes return 401 JSON error @tier2 @F01', async () => {
    const unauth = new OpenHelmApiClient();
    const routes = [
      '/api/v1/auth/me',
      '/api/v1/projects',
      '/api/v1/work-packages',
      '/api/v1/admin/users',
    ];

    for (const route of routes) {
      const res = await unauth.rawRequest('GET', route, { skipAuth: true });
      expect(res.status).toBe(401);
      expect(res.json).not.toBeNull();
      expect(res.bodyText).not.toMatch(/postgres:\/\/|password|stacktrace|panic at/i);
    }
  });

  test('Unknown API endpoint returns 404 JSON without HTML fallback or server error @tier2 @F01', async ({
    adminApi,
    uniqueId,
  }) => {
    const res = await adminApi.rawRequest('GET', `/api/v1/nonexistent-${uniqueId('f01')}`);
    expect(res.status).toBe(404);
    expect(res.bodyText).not.toMatch(/<!DOCTYPE html>/i);
  });

  test('Unsupported HTTP methods on /healthz and /api/v1/auth/login are rejected cleanly @tier2 @F01', async ({
    api,
  }) => {
    const delHealth = await api.rawRequest('DELETE', '/healthz', { skipAuth: true });
    expect([404, 405]).toContain(delHealth.status);

    const postHealth = await api.rawRequest('POST', '/healthz', {
      skipAuth: true,
      body: {},
    });
    expect([404, 405]).toContain(postHealth.status);

    const putLogin = await api.rawRequest('PUT', '/api/v1/auth/login', {
      skipAuth: true,
      body: { login: 'admin', password: 'x' },
    });
    expect([404, 405]).toContain(putLogin.status);

    const health = await api.healthz();
    expect(health.status).toBe('ok');
    expect(health.db).toBe('ok');
  });

  test('Malformed JSON body to POST /api/v1/projects returns 400 or 422 without 500 @tier2 @F01', async ({
    adminApi,
  }) => {
    const res = await adminApi.rawRequest('POST', '/api/v1/projects', {
      rawBody: '{"identifier": "broken",',
      contentType: 'application/json',
    });
    expect([400, 422]).toContain(res.status);
    expect(res.status).not.toBe(500);
  });

  test('Unsupported Content-Type text/plain on JSON POST endpoint returns 400/415/422 @tier2 @F01', async ({
    adminApi,
  }) => {
    const res = await adminApi.rawRequest('POST', '/api/v1/projects', {
      rawBody: 'identifier=abc&name=def',
      contentType: 'text/plain',
    });
    expect([400, 415, 422]).toContain(res.status);
  });

  test('Oversized project payload boundary is rejected cleanly without crashing server @tier2 @F01', async ({
    adminApi,
  }) => {
    const res = await adminApi.rawRequest('POST', '/api/v1/projects', {
      body: {
        identifier: 'x'.repeat(2000),
        name: 'n'.repeat(20000),
      },
    });
    expect([400, 413, 422]).toContain(res.status);

    const health = await adminApi.healthz();
    expect(health.status).toBe('ok');
    expect(health.db).toBe('ok');
  });

  // =========================================================================
  // F02 — PG 17+ Multi-Tenant (org_id), ltree, JSONB, pg_trgm (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('Default Org 1 bootstrap scopes admin user, projects, and work packages to org_id 1 @tier1 @F02', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const me = await adminApi.me();
    expect(Number(me.org_id ?? 1)).toBe(1);

    const project = await createTestProject();
    const wp = await createTestWp({ project_id: project.id });

    const pg = new PgHelper(getDatabaseUrl());
    try {
      await pg.connect();
      const projRes = await pg.query<{ org_id: string }>(
        'SELECT org_id::text AS org_id FROM projects WHERE id = $1',
        [Number(project.id)],
      );
      const wpRes = await pg.query<{ org_id: string }>(
        'SELECT org_id::text AS org_id FROM work_packages WHERE id = $1',
        [Number(wp.id)],
      );
      expect(Number(projRes.rows[0]?.org_id)).toBe(1);
      expect(Number(wpRes.rows[0]?.org_id)).toBe(1);
    } finally {
      await pg.close().catch(() => undefined);
    }
  });

  test('ltree deep nested subproject hierarchy (5 levels) persists path and ancestor/descendant queries @tier1 @F02', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const l1 = await createTestProject({ name: `L1 ${uniqueId('ltree')}` });
    const l2 = await createTestProject({ name: `L2 ${uniqueId('ltree')}`, parent_id: l1.id });
    const l3 = await createTestProject({ name: `L3 ${uniqueId('ltree')}`, parent_id: l2.id });
    const l4 = await createTestProject({ name: `L4 ${uniqueId('ltree')}`, parent_id: l3.id });
    const l5 = await createTestProject({ name: `L5 ${uniqueId('ltree')}`, parent_id: l4.id });

    const fetchedL5 = await adminApi.getProject(l5.id);
    expect(String(fetchedL5.parent_id)).toBe(String(l4.id));

    const allProjects = await adminApi.listProjects();
    for (const lvl of [l1, l2, l3, l4, l5]) {
      expect(allProjects.some((p) => String(p.id) === String(lvl.id))).toBe(true);
    }

    const pg = new PgHelper(getDatabaseUrl());
    try {
      await pg.connect();
      const l1PathRes = await pg.query<{ path: string }>(
        'SELECT path::text AS path FROM projects WHERE id = $1',
        [Number(l1.id)],
      );
      const l5PathRes = await pg.query<{ path: string }>(
        'SELECT path::text AS path FROM projects WHERE id = $1',
        [Number(l5.id)],
      );
      const l1Path = l1PathRes.rows[0]?.path ?? '';
      const l5Path = l5PathRes.rows[0]?.path ?? '';
      expect(l5Path.split('.').length).toBe(5);

      const descRes = await pg.query<{ id: string }>(
        'SELECT id::text AS id FROM projects WHERE path <@ $1::ltree ORDER BY path ASC',
        [l1Path],
      );
      const descIds = descRes.rows.map((r) => r.id);
      expect(descIds).toContain(String(l1.id));
      expect(descIds).toContain(String(l5.id));
      expect(descIds.length).toBeGreaterThanOrEqual(5);
    } finally {
      await pg.close().catch(() => undefined);
    }
  });

  test('ltree nested work package subtasks (4 levels) render in hierarchical tree order @tier1 @F02', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const project = await createTestProject();
    const wp1 = await createTestWp({ project_id: project.id, subject: `Root ${uniqueId('wp')}` });
    const wp2 = await createTestWp({
      project_id: project.id,
      parent_id: wp1.id,
      subject: `Child1 ${uniqueId('wp')}`,
    });
    const wp3 = await createTestWp({
      project_id: project.id,
      parent_id: wp2.id,
      subject: `Child2 ${uniqueId('wp')}`,
    });
    const wp4 = await createTestWp({
      project_id: project.id,
      parent_id: wp3.id,
      subject: `Child3 ${uniqueId('wp')}`,
    });

    const tree = await adminApi.listWorkPackages({
      project_id: project.id,
      show_hierarchies: true,
    });
    const ids = tree.map((w) => String(w.id));
    expect(ids).toContain(String(wp1.id));
    expect(ids).toContain(String(wp2.id));
    expect(ids).toContain(String(wp3.id));
    expect(ids).toContain(String(wp4.id));

    const fetched4 = tree.find((w) => String(w.id) === String(wp4.id));
    expect(fetched4).toBeDefined();
    expect(String(fetched4?.parent_id)).toBe(String(wp3.id));

    const idx1 = ids.indexOf(String(wp1.id));
    const idx2 = ids.indexOf(String(wp2.id));
    const idx3 = ids.indexOf(String(wp3.id));
    const idx4 = ids.indexOf(String(wp4.id));
    expect(idx1).toBeLessThan(idx2);
    expect(idx2).toBeLessThan(idx3);
    expect(idx3).toBeLessThan(idx4);
  });

  test('JSONB custom_data stores dynamic custom field values and filters work packages via API @tier1 @F02', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const project = await createTestProject();
    const tag = uniqueId('cf');
    let cfTextId: number | string | null = null;
    let cfIntId: number | string | null = null;

    try {
      const cfText = await adminApi.createCustomField({
        name: `Region_${tag}`,
        field_format: 'string',
        is_for_all: true,
      });
      cfTextId = cfText.id;
      const cfInt = await adminApi.createCustomField({
        name: `Rank_${tag}`,
        field_format: 'int',
        is_for_all: true,
      });
      cfIntId = cfInt.id;

      const keyText = `cf_${cfText.id}`;
      const keyInt = `cf_${cfInt.id}`;

      const wpMatch = await createTestWp({
        project_id: project.id,
        subject: `Match ${tag}`,
        custom_data: { [keyText]: 'HK-Core', [keyInt]: 7 },
      });
      const wpOther = await createTestWp({
        project_id: project.id,
        subject: `Other ${tag}`,
        custom_data: { [keyText]: 'SG-Edge', [keyInt]: 2 },
      });

      const fetched = await adminApi.getWorkPackage(wpMatch.id);
      expect(fetched.custom_data).toBeDefined();
      expect(fetched.custom_data?.[keyText]).toBe('HK-Core');
      expect(Number(fetched.custom_data?.[keyInt])).toBe(7);

      const filtered = await adminApi.listWorkPackages({
        project_id: project.id,
        filters: [{ field: keyText, operator: '=', values: ['HK-Core'] }],
      });
      const filteredIds = filtered.map((w) => String(w.id));
      expect(filteredIds).toContain(String(wpMatch.id));
      expect(filteredIds).not.toContain(String(wpOther.id));
    } finally {
      if (cfIntId !== null) {
        await adminApi.deleteCustomField(cfIntId).catch(() => undefined);
      }
      if (cfTextId !== null) {
        await adminApi.deleteCustomField(cfTextId).catch(() => undefined);
      }
    }
  });

  test('pg_trgm substring and fuzzy search matches mid-word WP subject and description @tier1 @F02', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const project = await createTestProject();
    const token = uniqueId('trgm').replace(/_/g, '');

    const wp1 = await createTestWp({
      project_id: project.id,
      subject: `Alpha-${token}-Telemetry`,
      description: `Subsystem-${token}-Beacon`,
    });
    const wp2 = await createTestWp({
      project_id: project.id,
      subject: `Unrelated-${uniqueId('other')}`,
      description: 'Nothing matching here',
    });

    const bySubject = await adminApi.listWorkPackages({
      project_id: project.id,
      filters: [{ field: 'subject', operator: '~', values: [token] }],
    });
    const subjectIds = bySubject.map((w) => String(w.id));
    expect(subjectIds).toContain(String(wp1.id));
    expect(subjectIds).not.toContain(String(wp2.id));

    const byDescription = await adminApi.listWorkPackages({
      project_id: project.id,
      filters: [{ field: 'description', operator: '~', values: [token] }],
    });
    const descIds = byDescription.map((w) => String(w.id));
    expect(descIds).toContain(String(wp1.id));
    expect(descIds).not.toContain(String(wp2.id));
  });

  test('Direct #id lookup resolves exact Work Package by numeric ID @tier1 @F02', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const project = await createTestProject();
    const wp1 = await createTestWp({
      project_id: project.id,
      subject: `ExactId One ${uniqueId('id')}`,
    });
    const wp2 = await createTestWp({
      project_id: project.id,
      subject: `ExactId Two ${uniqueId('id')}`,
    });

    const direct = await adminApi.getWorkPackage(wp1.id);
    expect(String(direct.id)).toBe(String(wp1.id));
    expect(direct.subject).toBe(wp1.subject);

    const byFilter = await adminApi.listWorkPackages({
      project_id: project.id,
      filters: [{ field: 'id', operator: '=', values: [String(wp1.id)] }],
    });
    expect(byFilter.map((w) => String(w.id))).toEqual([String(wp1.id)]);
    expect(byFilter.some((w) => String(w.id) === String(wp2.id))).toBe(false);
  });

  test('Cross-org tenant isolation: Org 2 user cannot list or fetch Org 1 projects or work packages @tier2 @F02', async ({
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const org1Proj = await createTestProject({ name: `Org1Proj ${uniqueId('iso')}` });
    const org1Wp = await createTestWp({
      project_id: org1Proj.id,
      subject: `Org1WP ${uniqueId('iso')}`,
    });

    const suffix = uniqueIdentifier('org2');
    const org2Login = `org2u_${suffix}`.replace(/-/g, '_');

    const pg = new PgHelper(getDatabaseUrl());
    let org2Id: number | null = null;
    try {
      await pg.connect();
      const orgRes = await pg.query<{ id: string }>(
        `INSERT INTO organizations (slug, name, is_default) VALUES ($1, $2, FALSE) RETURNING id::text AS id`,
        [suffix, `Org 2 ${suffix}`],
      );
      const insertedOrgId = Number(orgRes.rows[0]?.id);
      expect(insertedOrgId).toBeGreaterThan(1);
      org2Id = insertedOrgId;

      const userRes = await pg.query<{ id: string }>(
        `INSERT INTO users (org_id, login, firstname, lastname, mail, admin, status, language)
         VALUES ($1, $2, 'Org2', 'User', $3, TRUE, 'active', 'en') RETURNING id::text AS id`,
        [org2Id, org2Login, `${org2Login}@example.test`],
      );
      const org2UserId = Number(userRes.rows[0]?.id);
      expect(org2UserId).toBeGreaterThan(0);

      await pg.query(
        `INSERT INTO user_credentials (org_id, user_id, algorithm, password_hash)
         VALUES ($1, $2, 'bcrypt', $3)`,
        [org2Id, org2UserId, VERIFIED_ORG2_BCRYPT_HASH],
      );

      // Verify DB-level org_id partitioning
      const crossWpRes = await pg.query<{ cnt: string }>(
        `SELECT COUNT(*)::text AS cnt FROM work_packages WHERE org_id = $1 AND id = $2`,
        [org2Id, Number(org1Wp.id)],
      );
      expect(Number(crossWpRes.rows[0]?.cnt ?? -1)).toBe(0);

      // Attempt API authentication scoped to Org 2 and verify Org 1 resources are never visible
      const org2Client = new OpenHelmApiClient();
      const loginRes = await org2Client.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: {
          login: org2Login,
          password: 'LegacyBcrypt123!',
          org_slug: suffix,
        },
      });
      if (loginRes.status === 200 && loginRes.json) {
        const body = loginRes.json as JsonObject;
        const tok =
          (typeof body.token === 'string' && body.token) ||
          (typeof body.access_token === 'string' && body.access_token) ||
          null;
        if (tok) {
          org2Client.setBearerToken(tok);
        }
        const projList = await org2Client.listProjects();
        expect(projList.some((p) => String(p.id) === String(org1Proj.id))).toBe(false);

        const wpList = await org2Client.listWorkPackages();
        expect(wpList.some((w) => String(w.id) === String(org1Wp.id))).toBe(false);

        const getProjRes = await org2Client.rawRequest(
          'GET',
          `/api/v1/projects/${org1Proj.id}`,
        );
        expect([403, 404]).toContain(getProjRes.status);

        const getWpRes = await org2Client.rawRequest(
          'GET',
          `/api/v1/work-packages/${org1Wp.id}`,
        );
        expect([403, 404]).toContain(getWpRes.status);

        const patchWpRes = await org2Client.rawRequest(
          'PATCH',
          `/api/v1/work-packages/${org1Wp.id}`,
          { body: { subject: 'CrossTenantTamper' } },
        );
        expect([403, 404]).toContain(patchWpRes.status);
      } else {
        // Single-org login endpoint ignores or rejects non-default org login
        expect([400, 401, 403, 404]).toContain(loginRes.status);
      }
    } finally {
      if (org2Id !== null) {
        await pg.query('DELETE FROM organizations WHERE id = $1', [org2Id]).catch(() => undefined);
      }
      await pg.close().catch(() => undefined);
    }
  });

  test('Spoofed or invalid X-Org-Id / X-Organization-Id headers cannot bypass Org 1 tenant scope @tier2 @F02', async ({
    adminApi,
    createTestProject,
  }) => {
    const org1Proj = await createTestProject();
    const spoofValues = ['999999', 'invalid-abc', '-1', '2'];

    for (const spoof of spoofValues) {
      const res = await adminApi.rawRequest('GET', '/api/v1/projects', {
        headers: {
          'X-Org-Id': spoof,
          'X-Organization-Id': spoof,
        },
      });
      expect(res.status).toBeLessThan(500);
      if (res.status === 200 && res.json !== null) {
        const items = unwrapList(res.json as { items?: Array<{ id: number | string; org_id?: number }> });
        // Must only contain Org 1 projects, never phantom foreign org data
        for (const item of items) {
          if (item.org_id !== undefined) {
            expect(Number(item.org_id)).toBe(1);
          }
        }
        expect(items.some((p) => String(p.id) === String(org1Proj.id))).toBe(true);
      } else {
        expect([400, 403, 404]).toContain(res.status);
      }
    }
  });

  test('ltree cycle prevention and 10-level depth boundary on projects and work packages @tier2 @F02', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    let parentId: number | string | null = null;
    const chain: Array<number | string> = [];
    for (let depth = 1; depth <= 10; depth += 1) {
      const p = await createTestProject({
        name: `D${depth} ${uniqueId('d10')}`,
        parent_id: parentId,
      });
      chain.push(p.id);
      parentId = p.id;
    }
    expect(chain.length).toBe(10);

    const rootProjId = chain[0];
    const childProjId = chain[1];
    expect(rootProjId).toBeDefined();
    expect(childProjId).toBeDefined();
    if (rootProjId === undefined || childProjId === undefined) return;

    const projSelfCycle = await adminApi.rawRequest('PATCH', `/api/v1/projects/${rootProjId}`, {
      body: { parent_id: rootProjId },
    });
    expect([400, 409, 422]).toContain(projSelfCycle.status);

    const projCycle = await adminApi.rawRequest('PATCH', `/api/v1/projects/${rootProjId}`, {
      body: { parent_id: childProjId },
    });
    expect([400, 409, 422]).toContain(projCycle.status);

    const wpParent = await createTestWp({
      project_id: rootProjId,
      subject: `WPParent ${uniqueId('cyc')}`,
    });
    const wpChild = await createTestWp({
      project_id: rootProjId,
      parent_id: wpParent.id,
      subject: `WPChild ${uniqueId('cyc')}`,
    });

    const wpSelfCycle = await adminApi.rawRequest(
      'PATCH',
      `/api/v1/work-packages/${wpParent.id}`,
      { body: { parent_id: wpParent.id } },
    );
    expect([400, 409, 422]).toContain(wpSelfCycle.status);

    const wpCycle = await adminApi.rawRequest('PATCH', `/api/v1/work-packages/${wpParent.id}`, {
      body: { parent_id: wpChild.id },
    });
    expect([400, 409, 422]).toContain(wpCycle.status);
  });

  test('Special SQL/regex/HTML characters in subject and pg_trgm search never trigger 500 error @tier2 @F02', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const project = await createTestProject();
    const specialSubject = `Special_${uniqueId('sq')}_%'";--\\<script>alert(1)</script>`;

    const wp = await createTestWp({
      project_id: project.id,
      subject: specialSubject,
    });
    expect(wp.subject).toBe(specialSubject);

    const searchRes = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: {
        project_id: project.id,
        filters: [{ field: 'subject', operator: '~', values: [`%'";--\\<script>`] }],
      },
    });
    expect(searchRes.status).toBe(200);

    const pg = new PgHelper(getDatabaseUrl());
    try {
      await pg.connect();
      expect(await pg.tableExists('projects')).toBe(true);
      expect(await pg.tableExists('work_packages')).toBe(true);
    } finally {
      await pg.close().catch(() => undefined);
    }
  });

  test('Empty, single-char, and non-matching pg_trgm / #999999999 lookups fail safely @tier2 @F02', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const project = await createTestProject();

    const noMatch = await adminApi.listWorkPackages({
      project_id: project.id,
      filters: [{ field: 'subject', operator: '~', values: [`nomatch_${uniqueId('f02')}`] }],
    });
    expect(noMatch).toEqual([]);

    const singleCharRes = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: {
        project_id: project.id,
        filters: [{ field: 'subject', operator: '~', values: ['a'] }],
      },
    });
    expect([200, 400, 422]).toContain(singleCharRes.status);

    const missingWp = await adminApi.rawRequest('GET', '/api/v1/work-packages/999999999');
    expect(missingWp.status).toBe(404);
  });

  test('JSONB custom_data rejects invalid typed values and returns empty for unknown JSONB filter keys @tier2 @F02', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const project = await createTestProject();
    let cfIntId: number | string | null = null;

    try {
      const cfInt = await adminApi.createCustomField({
        name: `StrictInt_${uniqueId('cf')}`,
        field_format: 'int',
        is_for_all: true,
      });
      cfIntId = cfInt.id;

      const wp = await createTestWp({ project_id: project.id });
      const badCreate = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
        body: {
          project_id: project.id,
          subject: `BadInt ${uniqueId('cf')}`,
          custom_data: { [`cf_${cfInt.id}`]: 'not-an-integer' },
        },
      });
      expect(badCreate.status).toBeLessThan(500);
      expect([400, 422]).toContain(badCreate.status);

      const badPatch = await adminApi.rawRequest('PATCH', `/api/v1/work-packages/${wp.id}`, {
        body: { custom_data: { [`cf_${cfInt.id}`]: 'still-bad' } },
      });
      expect([400, 422]).toContain(badPatch.status);

      const unknownFilter = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
        query: {
          project_id: project.id,
          filters: [{ field: 'cf_does_not_exist_999', operator: '=', values: ['x'] }],
        },
      });
      expect(unknownFilter.status).toBeLessThan(500);
      if (unknownFilter.status === 200 && unknownFilter.json !== null) {
        const list = unwrapList(unknownFilter.json as Array<unknown>);
        expect(list).toEqual([]);
      } else {
        expect([400, 422]).toContain(unknownFilter.status);
      }
    } finally {
      if (cfIntId !== null) {
        await adminApi.deleteCustomField(cfIntId).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // F03 — Bilingual i18n (zh-HK / en) (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('Instant runtime toggle via [data-testid="lang-toggle"] switches /login between en and zh-HK with zero leaked keys @tier1 @F03', async ({
    page,
  }) => {
    await page.goto('/login', { waitUntil: 'domcontentloaded' });

    await switchLanguage(page, 'zh-HK');
    expect(await getCurrentLocale(page)).toBe('zh-HK');
    await assertNoMissingI18nKeys(page);
    await expect(page.locator('body')).toContainText(/[\u4e00-\u9fff]/);

    await switchLanguage(page, 'en');
    expect(await getCurrentLocale(page)).toBe('en');
    await assertNoMissingI18nKeys(page);
    await expect(page.locator('body')).toContainText(/\b(?:Sign\s*in|Log\s*in|Login|Password)\b/i);
  });

  test('Authenticated shell top bar and sidebar translate dynamically between zh-HK and en @tier1 @F03', async ({
    authPage,
  }) => {
    await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
    const chrome = authPage.locator('nav, aside, header').first();
    await expect(chrome).toBeVisible();

    await assertBilingualSwitch(
      authPage,
      authPage.locator('body'),
      bilingualLabel(/專案|工作包|我的主頁|待我審批/, /Projects|Work Packages|My Page|Pending/i),
      { restoreLocale: true },
    );

    await switchLanguage(authPage, 'zh-HK');
    await assertNoMissingI18nKeys(authPage);
    await switchLanguage(authPage, 'en');
    await assertNoMissingI18nKeys(authPage);
  });

  test('Selected language (zh-HK and en) persists across full page.reload() @tier1 @F03', async ({
    authPage,
  }) => {
    await authPage.goto('/projects', { waitUntil: 'domcontentloaded' });

    await switchLanguage(authPage, 'zh-HK');
    await authPage.reload({ waitUntil: 'domcontentloaded' });
    expect(await getCurrentLocale(authPage)).toBe('zh-HK');
    await assertNoMissingI18nKeys(authPage);

    await switchLanguage(authPage, 'en');
    await authPage.reload({ waitUntil: 'domcontentloaded' });
    expect(await getCurrentLocale(authPage)).toBe('en');
    await assertNoMissingI18nKeys(authPage);
  });

  test('Work Packages list and Admin governance pages render cleanly in both zh-HK and en @tier1 @F03', async ({
    authPage,
    createTestProject,
  }) => {
    const pageErrors: string[] = [];
    const serverErrors: Array<{ url: string; status: number }> = [];
    authPage.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });
    authPage.on('response', (res) => {
      if (res.status() >= 500) {
        serverErrors.push({ url: res.url(), status: res.status() });
      }
    });

    const project = await createTestProject();
    const routes = [
      `/projects/${project.identifier}/work-packages`,
      '/admin/users',
      '/admin/groups',
      '/admin/org-memberships',
    ];

    for (const locale of ['zh-HK', 'en'] as const) {
      await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await switchLanguage(authPage, locale);
      for (const route of routes) {
        await authPage.goto(route, { waitUntil: 'domcontentloaded' });
        await expect(authPage.locator('body')).toBeVisible();
        expect(authPage.url()).toContain(route);
        if (locale === 'zh-HK') {
          await expect(authPage.locator('body')).toContainText(/[\u4e00-\u9fff]/);
        } else {
          await expect(authPage.locator('body')).toContainText(/[A-Za-z]{2,}/);
        }
        await assertNoMissingI18nKeys(authPage);
      }
    }

    expect(pageErrors).toEqual([]);
    expect(serverErrors).toEqual([]);
  });

  test('zh-HK locale renders Traditional Chinese terminology and sets <html lang> appropriately @tier1 @F03', async ({
    authPage,
  }) => {
    await authPage.goto('/projects', { waitUntil: 'domcontentloaded' });
    await switchLanguage(authPage, 'zh-HK');

    const htmlLang = await authPage.locator('html').getAttribute('lang');
    expect(htmlLang ?? '').toMatch(/^zh[-_]?hk$/i);
    await expect(authPage.locator('body')).toContainText(/專案|工作包|建立|設定|我的主頁/);
    await assertNoMissingI18nKeys(authPage);
  });

  test('Client-side form validation messages display localized text in active zh-HK and en locales @tier1 @F03', async ({
    page,
  }) => {
    await page.goto('/login', { waitUntil: 'domcontentloaded' });

    const loginInput = page
      .locator(
        'input[name="login"], input[name="username"], input[formcontrolname="login"], input[data-testid="login-input"], input[type="text"]',
      )
      .first();
    const passwordInput = page
      .locator(
        'input[name="password"], input[formcontrolname="password"], input[data-testid="password-input"], input[type="password"]',
      )
      .first();
    const submitBtn = page
      .locator('button[type="submit"], button[data-testid="login-submit"]')
      .first();

    for (const locale of ['zh-HK', 'en'] as const) {
      await switchLanguage(page, locale);

      // Trigger touched + dirty required validation without assuming submit button is enabled
      await loginInput.focus();
      await loginInput.fill('x');
      await loginInput.fill('');
      await passwordInput.focus();
      await passwordInput.fill('x');
      await passwordInput.fill('');
      await loginInput.focus();

      if (await submitBtn.isEnabled().catch(() => false)) {
        await submitBtn.click();
      }

      expect(page.url()).toContain('/login');

      const errorLocator = page.locator(
        '.p-error, [role="alert"], [data-testid="login-error"], .invalid-feedback, .p-message-error',
      );
      const invalidLocator = page.locator('input[aria-invalid="true"], input:invalid');

      const errorCount = await errorLocator.count();
      const invalidCount = await invalidLocator.count();
      expect(errorCount + invalidCount).toBeGreaterThan(0);

      if (errorCount > 0) {
        const firstErr = errorLocator.first();
        await expect(firstErr).toBeVisible();
        const errText = (await firstErr.innerText()).trim();
        expect(errText.length).toBeGreaterThan(0);
        if (locale === 'zh-HK') {
          expect(errText).toMatch(/[\u4e00-\u9fff]/);
        } else {
          expect(errText).toMatch(/[A-Za-z]{2,}/);
        }
      } else {
        const nativeMsg = await loginInput.evaluate(
          (el) => (el as HTMLInputElement).validationMessage ?? '',
        );
        expect(nativeMsg.trim().length).toBeGreaterThan(0);
      }

      await assertNoMissingI18nKeys(page);
    }
  });

  test('Failed login API/UI error feedback renders cleanly in zh-HK and en without leaking AUTH.* keys @tier2 @F03', async ({
    page,
    uniqueId,
  }) => {
    await page.goto('/login', { waitUntil: 'domcontentloaded' });

    const loginInput = page
      .locator(
        'input[name="login"], input[name="username"], input[formcontrolname="login"], input[data-testid="login-input"], input[type="text"]',
      )
      .first();
    const passwordInput = page
      .locator(
        'input[name="password"], input[formcontrolname="password"], input[data-testid="password-input"], input[type="password"]',
      )
      .first();
    const submitBtn = page.locator('button[type="submit"], button[data-testid="login-submit"]').first();

    for (const locale of ['zh-HK', 'en'] as const) {
      await switchLanguage(page, locale);
      await loginInput.fill(`ghost_${uniqueId('f03')}`);
      await passwordInput.fill('WrongPassword999!');
      await submitBtn.click();

      const errorAlert = page
        .locator('[role="alert"], .p-message-error, [data-testid="login-error"], .error')
        .first();
      await expect(errorAlert).toBeVisible();
      const errText = await errorAlert.innerText();
      expect(errText.trim().length).toBeGreaterThan(0);
      expect(page.url()).toContain('/login');
      await assertNoMissingI18nKeys(page);
    }
  });

  test('Unsupported or corrupted locale storage / ?lang=xx-INVALID falls back safely to en or zh-HK @tier2 @F03', async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    page.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    await page.addInitScript(() => {
      window.localStorage.setItem('lang', 'xx-INVALID');
      window.localStorage.setItem('locale', 'xx-INVALID');
      window.localStorage.setItem('openhelm_lang', 'xx-INVALID');
      window.localStorage.setItem('transloco_lang', 'xx-INVALID');
    });

    await page.goto('/login?lang=zz-NOPE', { waitUntil: 'domcontentloaded' });
    const locale = await getCurrentLocale(page);
    expect(['en', 'zh-HK']).toContain(locale);
    await assertNoMissingI18nKeys(page);
    expect(pageErrors).toEqual([]);
  });

  test('Rapid consecutive language toggles (en -> zh-HK -> en -> zh-HK) leave zero mixed-locale artifacts @tier2 @F03', async ({
    authPage,
  }) => {
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    await authPage.goto('/projects', { waitUntil: 'domcontentloaded' });
    await switchLanguage(authPage, 'en');

    await toggleLanguage(authPage);
    await toggleLanguage(authPage);
    const finalLocale = await toggleLanguage(authPage);

    expect(finalLocale).toBe('zh-HK');
    expect(await getCurrentLocale(authPage)).toBe('zh-HK');
    await expect(authPage.locator('body')).toContainText(/[\u4e00-\u9fff]/);
    await assertNoMissingI18nKeys(authPage);
    expect(pageErrors).toEqual([]);
  });

  test('Long Traditional Chinese (zh-HK) and emoji content in Project/WP names renders alongside bilingual chrome @tier2 @F03', async ({
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const projName = `香港企業專案測試_${uniqueId('zh')}`;
    const wpSubject = `審批流程測試 🚀 ${uniqueId('zh')}`;

    const project = await createTestProject({ name: projName });
    await createTestWp({ project_id: project.id, subject: wpSubject });

    await authPage.goto(`/projects/${project.identifier}/work-packages`, {
      waitUntil: 'domcontentloaded',
    });

    for (const locale of ['zh-HK', 'en'] as const) {
      await switchLanguage(authPage, locale);
      await expect(authPage.locator('body')).toContainText(wpSubject);
      await assertNoMissingI18nKeys(authPage);
    }
  });

  test('API requests with Accept-Language: zh-HK, en, and unsupported xx-YY return valid JSON responses without 500 @tier2 @F03', async ({
    adminApi,
  }) => {
    for (const lang of ['zh-HK', 'en', 'xx-YY']) {
      const res = await adminApi.rawRequest('GET', '/api/v1/work-packages/999999999', {
        headers: { 'Accept-Language': lang },
      });
      expect(res.status).toBe(404);
      expect(res.status).not.toBe(500);
      expect(res.json).not.toBeNull();
    }
  });

  test('Deep-linked split-screen WP route preserves active zh-HK locale across navigation @tier2 @F03', async ({
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const project = await createTestProject();
    const wp = await createTestWp({ project_id: project.id });

    await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
    await switchLanguage(authPage, 'zh-HK');

    await authPage.goto(
      `/projects/${project.identifier}/work-packages/details/${wp.id}/overview`,
      { waitUntil: 'domcontentloaded' },
    );
    expect(await getCurrentLocale(authPage)).toBe('zh-HK');
    await expect(authPage.getByTestId('wp-split-pane')).toContainText(wp.subject);
    await assertNoMissingI18nKeys(authPage);

    await authPage.goto(
      `/projects/${project.identifier}/work-packages/details/${wp.id}/activity`,
      { waitUntil: 'domcontentloaded' },
    );
    expect(await getCurrentLocale(authPage)).toBe('zh-HK');
    await assertNoMissingI18nKeys(authPage);
  });
});
