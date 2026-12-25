import { spawn } from 'node:child_process';
import * as fs from 'node:fs';
import * as fsp from 'node:fs/promises';
import * as net from 'node:net';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { BrowserContext } from '@playwright/test';
import {
  type AuthProviderDto,
  type IdParam,
  type JsonObject,
  OpenHelmApiClient,
} from '../../helpers/api';
import {
  loginViaApi,
  loginViaLdapUi,
  loginViaUi,
  uniqueIdentifier,
} from '../../helpers/auth';
import {
  inspectPdfBuffer,
  parseCsvBuffer,
  parseXlsxBuffer,
  pdfContainsText,
} from '../../helpers/exports';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';
import {
  PgHelper,
  runOpenHelmMigrate,
  sha256Buffer,
  sha256File,
} from '../../helpers/migrator';
import { createScimClient } from '../../helpers/scim';

const THIS_DIR = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT =
  process.env.OPENHELM_WORKSPACE_ROOT || path.resolve(THIS_DIR, '../../../..');

function getDatabaseUrl(): string {
  return (
    process.env.OPENHELM_DATABASE_URL ||
    process.env.DATABASE_URL ||
    'postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm'
  );
}

function getLegacyPgUrl(): string {
  return (
    process.env.LEGACY_DATABASE_URL ||
    'postgres://openproject:openproject_dev_pw@localhost:5433/openproject_legacy'
  );
}

function getLegacyFilesDir(): string {
  return (
    process.env.LEGACY_FILES_DIR ||
    path.join(WORKSPACE_ROOT, 'fixtures/legacy_openproject/files')
  );
}

function getMockOidcIssuerUrl(): string {
  return (process.env.MOCK_OIDC_URL || 'http://localhost:8081/default').replace(/\/+$/, '');
}

function getMockSamlUrl(): string {
  return (process.env.MOCK_SAML_URL || 'http://localhost:8082').replace(/\/+$/, '');
}

function getMockLdapHostPort(): { host: string; port: number } {
  const raw = process.env.MOCK_LDAP_URL || 'ldap://localhost:3890';
  try {
    const parsed = new URL(raw);
    return {
      host: parsed.hostname || 'localhost',
      port: parsed.port ? Number(parsed.port) : 3890,
    };
  } catch {
    return { host: 'localhost', port: 3890 };
  }
}

function replacePgDatabase(connStr: string, dbName: string): string {
  const url = new URL(connStr);
  url.pathname = `/${dbName}`;
  return url.toString();
}

function resolveExecutable(candidates: Array<string | undefined>): string | undefined {
  for (const candidate of candidates) {
    const trimmed = candidate?.trim();
    if (!trimmed) continue;
    try {
      const st = fs.statSync(trimmed);
      if (st.isFile()) {
        fs.accessSync(trimmed, fs.constants.X_OK);
        return trimmed;
      }
    } catch {
      // try next
    }
  }
  return undefined;
}

async function getFreePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      if (!addr || typeof addr === 'string') {
        srv.close(() => reject(new Error('Failed to bind ephemeral port')));
        return;
      }
      const { port } = addr;
      srv.close((err) => (err ? reject(err) : resolve(port)));
    });
  });
}

async function withWorkingDaysLock<T>(fn: () => Promise<T>): Promise<T> {
  const lockDir = path.join(os.tmpdir(), 'openhelm_e2e_working_days.lock');
  const deadline = Date.now() + 60_000;
  let acquired = false;
  while (!acquired) {
    try {
      fs.mkdirSync(lockDir);
      acquired = true;
    } catch (err) {
      const code = (err as NodeJS.ErrnoException).code;
      if (code !== 'EEXIST') throw err;
      try {
        const stat = fs.statSync(lockDir);
        if (Date.now() - stat.mtimeMs > 120_000) {
          fs.rmSync(lockDir, { recursive: true, force: true });
          continue;
        }
      } catch {
        continue;
      }
      if (Date.now() >= deadline) {
        throw new Error(`Timed out waiting for working_days lock: ${lockDir}`);
      }
      await new Promise((r) => setTimeout(r, 50));
    }
  }
  try {
    return await fn();
  } finally {
    fs.rmSync(lockDir, { recursive: true, force: true });
  }
}

async function createTempOidcProvider(
  adminApi: OpenHelmApiClient,
  slug: string,
): Promise<AuthProviderDto> {
  const issuer = getMockOidcIssuerUrl();
  return adminApi.createAuthProvider({
    display_name: `OIDC ${slug}`,
    slug,
    provider_type: 'oidc',
    enabled: true,
    options: {
      issuer_url: issuer,
      client_id: `openhelm-${slug}`,
      client_secret: 'mock-oidc-secret',
      authorization_endpoint: `${issuer}/authorize`,
      token_endpoint: `${issuer}/token`,
      userinfo_endpoint: `${issuer}/userinfo`,
      jwks_uri: `${issuer}/jwks`,
      scopes: ['openid', 'profile', 'email'],
      pkce: true,
    },
  });
}

async function createTempLdapProvider(
  adminApi: OpenHelmApiClient,
  slug: string,
): Promise<AuthProviderDto> {
  const { host, port } = getMockLdapHostPort();
  return adminApi.createAuthProvider({
    display_name: `LDAP ${slug}`,
    slug,
    provider_type: 'ldap',
    enabled: true,
    options: {
      host,
      port,
      tls_mode: 'plain',
      base_dn: 'dc=openhelm,dc=local',
      bind_dn: 'uid=admin,ou=people,dc=openhelm,dc=local',
      bind_password: 'openhelm_ldap_admin',
      user_filter: '(uid={login})',
      attr_login: 'uid',
      attr_mail: 'mail',
      attr_firstname: 'givenName',
      attr_lastname: 'sn',
    },
  });
}

async function createTempSamlProvider(
  adminApi: OpenHelmApiClient,
  slug: string,
): Promise<AuthProviderDto> {
  const idpCert = fs.readFileSync(
    path.join(WORKSPACE_ROOT, 'fixtures/mock-saml/idp.crt'),
    'utf8',
  );
  const mockSaml = getMockSamlUrl();
  return adminApi.createAuthProvider({
    display_name: `SAML ${slug}`,
    slug,
    provider_type: 'saml',
    enabled: true,
    options: {
      idp_entity_id: `${mockSaml}/entityid`,
      idp_sso_service_url: `${mockSaml}/api/saml/sso`,
      idp_cert: idpCert,
      want_assertions_signed: true,
    },
  });
}

async function driveOidcUiLogin(
  page: import('@playwright/test').Page,
  providerSlug: string,
  username: string,
): Promise<void> {
  await page.goto('/login', { waitUntil: 'domcontentloaded' });
  const trigger = page
    .locator(
      `[data-testid="oidc-login-${providerSlug}"], a[href*="/oidc/${providerSlug}"], button[data-provider="${providerSlug}"]`,
    )
    .first();
  await expect(trigger).toBeVisible({ timeout: 10_000 });
  await trigger.click();

  await page.waitForURL(/:8081|\/authorize/, { timeout: 15_000 });
  const userInput = page
    .locator('input[name="username"], input[name="user"], input[type="text"]')
    .first();
  await userInput.waitFor({ state: 'visible', timeout: 10_000 });
  await userInput.fill(username);
  await page.locator('button[type="submit"], input[type="submit"]').first().click();

  await page.waitForURL(/\/(my\/page|projects|work-packages)/, { timeout: 20_000 });
}

test.describe('Tier 4: Enterprise Auth, Migration, Scheduling & Scale Workflows', () => {
  test('Scenario 4: OIDC + LDAP Login Preserving Local Groups, Depts & Supervisors -> Status Gate @tier4 @F07 @F09 @F11 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    test.setTimeout(90_000);
    const tag = uniqueId('t4s4');
    const oidcSlug = uniqueIdentifier('s4oidc');
    const ldapSlug = uniqueIdentifier('s4ldap');
    const proj = await createTestProject({
      name: `S4 OidcLdapGate ${tag}`,
      modules: ['work_package_tracking'],
    });

    let oidcId: IdParam | null = null;
    let ldapId: IdParam | null = null;
    let groupId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let typeId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sApprovedId: IdParam | null = null;
    let sRejectedId: IdParam | null = null;
    const wfIds: IdParam[] = [];
    let gateId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let aliceId: IdParam | null = null;
    let ctx1: BrowserContext | null = null;
    let ctx2: BrowserContext | null = null;
    let ctx3: BrowserContext | null = null;

    try {
      const oidcProv = await createTempOidcProvider(adminApi, oidcSlug);
      oidcId = oidcProv.id;
      const ldapProv = await createTempLdapProvider(adminApi, ldapSlug);
      ldapId = ldapProv.id;

      // Authenticate oidc_alice & ldap_bob via UI so both identities exist
      ctx1 = await browser.newContext();
      const pAlice = await ctx1.newPage();
      await driveOidcUiLogin(pAlice, oidcProv.slug, 'oidc_alice');
      const aliceInitialToken = await pAlice.evaluate(
        () => localStorage.getItem('openhelm_token') || '',
      );
      expect(aliceInitialToken.length).toBeGreaterThan(10);
      const alice = await new OpenHelmApiClient({ bearerToken: aliceInitialToken }).me();
      await ctx1.close();
      ctx1 = null;

      ctx2 = await browser.newContext();
      const pBob = await ctx2.newPage();
      await loginViaLdapUi(pBob, {
        login: 'ldap_bob',
        password: 'Password123!',
        providerSlug: ldapProv.slug,
      });
      const bobToken = await pBob.evaluate(() => localStorage.getItem('openhelm_token') || '');
      expect(bobToken.length).toBeGreaterThan(10);
      const bob = await new OpenHelmApiClient({ bearerToken: bobToken }).me();
      aliceId = alice.id;

      // Configure local group, org_membership (alice -> supervisor bob), project RBAC, and Status Gate
      const localGroup = await adminApi.createGroup({ name: `local-s4-grp-${tag}` });
      groupId = localGroup.id;
      await adminApi.addGroupMember(localGroup.id, alice.id);
      await adminApi.upsertOrgMemberships([
        {
          user_id: alice.id,
          department: 'Platform',
          job_title: 'Principal Dev',
          supervisor_user_id: bob.id,
        },
      ]);

      const role = await adminApi.createRole({
        name: `S4GateRole_${tag}`,
        permissions: [
          'view_project',
          'view_work_packages',
          'add_work_packages',
          'edit_work_packages',
          'approve_work_packages',
        ],
      });
      roleId = role.id;
      await adminApi.createProjectMembership(proj.id, {
        user_id: alice.id,
        role_ids: [role.id],
      });
      await adminApi.createProjectMembership(proj.id, {
        user_id: bob.id,
        role_ids: [role.id],
      });

      const wpType = await adminApi.createType({ name: `S4Type_${tag}` });
      typeId = wpType.id;
      const sOpen = await adminApi.createStatus({ name: `S4Open_${tag}`, is_closed: false });
      sOpenId = sOpen.id;
      const sApproved = await adminApi.createStatus({ name: `S4Approved_${tag}`, is_closed: true });
      sApprovedId = sApproved.id;
      const sRejected = await adminApi.createStatus({ name: `S4Rejected_${tag}`, is_closed: false });
      sRejectedId = sRejected.id;

      const wf1 = await adminApi.createWorkflow({
        type_id: wpType.id,
        role_id: role.id,
        old_status_id: sOpen.id,
        new_status_id: sApproved.id,
      });
      wfIds.push(wf1.id);
      const wf2 = await adminApi.createWorkflow({
        type_id: wpType.id,
        role_id: role.id,
        old_status_id: sOpen.id,
        new_status_id: sRejected.id,
      });
      wfIds.push(wf2.id);

      const gate = await adminApi.createWorkflowApprovalGate({
        type_id: wpType.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: [{ step_order: 1, approver_type: 'submitter_supervisor' }],
      });
      gateId = gate.id;

      // Re-login oidc_alice (with mock-oidc groups claim) and verify local governance preserved
      ctx3 = await browser.newContext();
      const pAlice2 = await ctx3.newPage();
      await driveOidcUiLogin(pAlice2, oidcProv.slug, 'oidc_alice');

      const aliceToken = await pAlice2.evaluate(() => localStorage.getItem('openhelm_token') || '');
      expect(aliceToken.length).toBeGreaterThan(10);

      const grpMembers = await adminApi.listGroupMembers(localGroup.id);
      expect(grpMembers.some((m) => String(m.id) === String(alice.id))).toBe(true);
      const allGroups = await adminApi.listGroups();
      expect(allGroups.some((g) => g.name === 'ext_oidc_should_be_ignored')).toBe(false);

      const orgRow = (await adminApi.listOrgMemberships()).find(
        (o) => String(o.user_id) === String(alice.id),
      );
      expect(orgRow?.department).toBe('Platform');
      expect(String(orgRow?.supervisor_user_id)).toBe(String(bob.id));

      // Alice creates WP and triggers Status Gate via API using her OIDC session token
      const aliceClient = new OpenHelmApiClient({ bearerToken: aliceToken });
      const wp = await aliceClient.createWorkPackage({
        project_id: proj.id,
        type_id: wpType.id,
        status_id: sOpen.id,
        subject: `S4 Gate Task ${tag}`,
      });
      wpId = wp.id;
      await aliceClient.updateWorkPackage(wp.id, { status_id: sApproved.id });

      const lockedWp = await adminApi.getWorkPackage(wp.id);
      expect(String(lockedWp.status_id)).not.toBe(String(sApproved.id));

      // Supervisor Bob sees pending approval on My Page UI and approves via Approvals tab
      await pBob.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await expect(pBob.locator('body')).toContainText(wp.subject);

      await pBob.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`,
        { waitUntil: 'domcontentloaded' },
      );
      await pBob.getByTestId('approval-approve-btn').click();

      await expect
        .poll(async () => String((await adminApi.getWorkPackage(wp.id)).status_id), {
          timeout: 10_000,
        })
        .toBe(String(sApproved.id));
    } finally {
      if (ctx3) await ctx3.close().catch(() => undefined);
      if (ctx2) await ctx2.close().catch(() => undefined);
      if (ctx1) await ctx1.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (gateId !== null) await adminApi.deleteWorkflowApprovalGate(gateId).catch(() => undefined);
      for (const id of wfIds) await adminApi.deleteWorkflow(id).catch(() => undefined);
      if (sRejectedId !== null) await adminApi.deleteStatus(sRejectedId).catch(() => undefined);
      if (sApprovedId !== null) await adminApi.deleteStatus(sApprovedId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
      if (typeId !== null) await adminApi.deleteType(typeId).catch(() => undefined);
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (aliceId !== null) {
        await adminApi
          .upsertOrgMemberships([
            { user_id: aliceId, department: null, job_title: null, supervisor_user_id: null },
          ])
          .catch(() => undefined);
      }
      if (groupId !== null) await adminApi.deleteGroup(groupId).catch(() => undefined);
      if (ldapId !== null) await adminApi.deleteAuthProvider(ldapId).catch(() => undefined);
      if (oidcId !== null) await adminApi.deleteAuthProvider(oidcId).catch(() => undefined);
    }
  });

  test('Scenario 5: SAML 2.0 SSO + SCIM 2.0 Deprovisioning Preserving Local Org & Roles @tier4 @F08 @F09 @F11 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    test.setTimeout(90_000);
    const tag = uniqueId('t4s5');
    const samlSlug = uniqueIdentifier('s5saml');
    const samlLocal = `s5u${samlSlug.slice(-8)}`.replace(/[^a-z0-9-]/g, '');
    const userEmail = `${samlLocal}@openhelm.local`;
    const proj = await createTestProject({
      name: `S5 SamlScim ${tag}`,
      modules: ['work_package_tracking'],
    });
    const scim = createScimClient();

    let samlProviderId: IdParam | null = null;
    let scimClientId: IdParam | null = null;
    let scimUserId: string | null = null;
    let groupId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let typeId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sApprovedId: IdParam | null = null;
    let sRejectedId: IdParam | null = null;
    const wfIds: IdParam[] = [];
    let gateId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const samlProv = await createTempSamlProvider(adminApi, samlSlug);
      samlProviderId = samlProv.id;

      const scimRes = await adminApi.rawRequest('POST', '/api/v1/admin/scim-clients', {
        body: { name: `S5 SCIM ${tag}`, enabled: true },
      });
      expect(scimRes.status).toBe(201);
      const scimObj = scimRes.json as { client: { id: IdParam }; token: string };
      scimClientId = scimObj.client.id;
      scim.setBearerToken(scimObj.token);

      // Provision user via SCIM with hostile groups/roles/enterprise attributes
      const scimUser = await scim.createUser({
        schemas: [
          'urn:ietf:params:scim:schemas:core:2.0:User',
          'urn:ietf:params:scim:schemas:extension:enterprise:2.0:User',
        ],
        userName: samlLocal,
        externalId: `ext-s5-${tag}`,
        name: { givenName: 'SamlScim', familyName: 'Operator' },
        emails: [{ value: userEmail, primary: true }],
        active: true,
        groups: [{ value: 'ext-scim-superadmins', display: 'Ext SCIM Superadmins' }],
        roles: [{ value: 'admin' }],
        'urn:ietf:params:scim:schemas:extension:enterprise:2.0:User': {
          department: 'ExternalIgnoreDept',
          manager: { value: '99999' },
        },
      });
      scimUserId = scimUser.id;

      const scimNumericId = Number(scimUser.id);
      const adminMe = await adminApi.me();
      const localGroup = await adminApi.createGroup({ name: `local-s5-grp-${tag}` });
      groupId = localGroup.id;
      await adminApi.addGroupMember(localGroup.id, scimNumericId);
      await adminApi.upsertOrgMemberships([
        {
          user_id: scimNumericId,
          department: 'Operations',
          job_title: 'SRE',
          supervisor_user_id: Number(adminMe.id),
        },
      ]);

      const role = await adminApi.createRole({
        name: `S5Role_${tag}`,
        permissions: [
          'view_project',
          'view_work_packages',
          'add_work_packages',
          'edit_work_packages',
        ],
      });
      roleId = role.id;
      await adminApi.createProjectMembership(proj.id, {
        user_id: scimNumericId,
        role_ids: [Number(role.id)],
      });

      const wpType = await adminApi.createType({ name: `S5Type_${tag}` });
      typeId = wpType.id;
      const sOpen = await adminApi.createStatus({ name: `S5Open_${tag}`, is_closed: false });
      sOpenId = sOpen.id;
      const sApproved = await adminApi.createStatus({ name: `S5Appr_${tag}`, is_closed: true });
      sApprovedId = sApproved.id;
      const sRejected = await adminApi.createStatus({ name: `S5Rej_${tag}`, is_closed: false });
      sRejectedId = sRejected.id;

      const wf1 = await adminApi.createWorkflow({
        type_id: wpType.id,
        role_id: role.id,
        old_status_id: sOpen.id,
        new_status_id: sApproved.id,
      });
      wfIds.push(wf1.id);
      const wf2 = await adminApi.createWorkflow({
        type_id: wpType.id,
        role_id: role.id,
        old_status_id: sOpen.id,
        new_status_id: sRejected.id,
      });
      wfIds.push(wf2.id);

      const gate = await adminApi.createWorkflowApprovalGate({
        type_id: wpType.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: [{ step_order: 1, approver_type: 'submitter_supervisor' }],
      });
      gateId = gate.id;

      // SAML UI login (#username + #domain -> /auth/saml/callback -> /my/page)
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await page.goto('/login', { waitUntil: 'domcontentloaded' });
      await page
        .locator(
          `[data-testid="saml-login-${samlSlug}"], a[href*="/saml/${samlSlug}"], button[data-provider="${samlSlug}"]`,
        )
        .first()
        .click();

      await page.locator('#username').waitFor({ state: 'visible', timeout: 15_000 });
      await page.locator('#username').fill(samlLocal);
      await page.locator('#domain').fill('openhelm.local');
      await page.locator('button[type="submit"]').first().click();
      await page.waitForURL(/\/(my\/page|projects|work-packages)/, { timeout: 20_000 });

      const samlToken = await page.evaluate(() => localStorage.getItem('openhelm_token') || '');
      expect(samlToken.length).toBeGreaterThan(10);

      // User submits WP to gated status
      const userClient = new OpenHelmApiClient({ bearerToken: samlToken });
      const wp = await userClient.createWorkPackage({
        project_id: proj.id,
        type_id: wpType.id,
        status_id: sOpen.id,
        subject: `S5 SamlGate ${tag}`,
      });
      wpId = wp.id;
      await userClient.updateWorkPackage(wp.id, { status_id: sApproved.id });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(String(sApproved.id));

      // SCIM deprovisioning (active: false) immediately locks user & preserves local org/groups/roles
      await scim.patchUser(scimUser.id, {
        Operations: [
          { op: 'replace', path: 'active', value: false },
          { op: 'replace', path: 'groups', value: [] },
        ],
      });

      const lockedMe = await userClient.rawRequest('GET', '/api/v1/auth/me');
      expect(lockedMe.status).toBe(403);
      expect((lockedMe.json as JsonObject | null)?.['code']).toBe('ACCOUNT_NOT_ACTIVE');

      const grpMembers = await adminApi.listGroupMembers(localGroup.id);
      expect(grpMembers.some((m) => String(m.id) === String(scimUser.id))).toBe(true);
      const orgRow = (await adminApi.listOrgMemberships()).find(
        (o) => String(o.user_id) === String(scimUser.id),
      );
      expect(orgRow?.department).toBe('Operations');
      expect(String(orgRow?.supervisor_user_id)).toBe(String(adminMe.id));

      // SCIM reactivation (active: true) + admin supervisor approval completes workflow
      await scim.patchUser(scimUser.id, {
        Operations: [{ op: 'replace', path: 'active', value: true }],
      });
      expect((await userClient.rawRequest('GET', '/api/v1/auth/me')).status).toBe(200);
      expect((await userClient.me()).is_admin).toBe(false);
      const projMembers = await adminApi.listProjectMemberships(proj.id);
      const scimProjMem = projMembers.find((m) => String(m.user_id) === String(scimUser.id));
      expect(scimProjMem).toBeDefined();
      expect(scimProjMem?.role_ids.map(String)).toContain(String(role.id));

      await adminApi.approveWorkPackage(wp.id, { comment: 'S5 supervisor approved' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(String(sApproved.id));
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (gateId !== null) await adminApi.deleteWorkflowApprovalGate(gateId).catch(() => undefined);
      for (const id of wfIds) await adminApi.deleteWorkflow(id).catch(() => undefined);
      if (sRejectedId !== null) await adminApi.deleteStatus(sRejectedId).catch(() => undefined);
      if (sApprovedId !== null) await adminApi.deleteStatus(sApprovedId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
      if (typeId !== null) await adminApi.deleteType(typeId).catch(() => undefined);
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (scimUserId !== null) {
        await adminApi
          .upsertOrgMemberships([
            { user_id: Number(scimUserId), department: null, job_title: null, supervisor_user_id: null },
          ])
          .catch(() => undefined);
        await scim.deleteUser(scimUserId).catch(() => undefined);
      }
      if (groupId !== null) await adminApi.deleteGroup(groupId).catch(() => undefined);
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
      if (samlProviderId !== null) {
        await adminApi.deleteAuthProvider(samlProviderId).catch(() => undefined);
      }
    }
  });

  test('Scenario 6: Full Legacy OpenProject Migration -> Old Bcrypt Login -> #id Continuity & Export @tier4 @F05 @F12 @F13 @F24 @F25', async ({
    browser,
  }) => {
    test.setTimeout(120_000);
    const targetDbName = `openhelm_e2e_${uniqueIdentifier('s6mig').replace(/-/g, '_')}`;
    const adminPgUrl = replacePgDatabase(getDatabaseUrl(), 'postgres');
    const targetPgUrl = replacePgDatabase(getDatabaseUrl(), targetDbName);
    const tmpDir = await fsp.mkdtemp(path.join(os.tmpdir(), 'openhelm-s6-'));
    const targetFilesDir = path.join(tmpDir, 'target-files');
    const dryReportPath = path.join(tmpDir, 'dry.json');
    const liveReportPath = path.join(tmpDir, 'live.json');
    await fsp.mkdir(targetFilesDir, { recursive: true });

    const migrateBin = resolveExecutable([
      process.env.OPENHELM_MIGRATE_BIN,
      path.join(WORKSPACE_ROOT, 'target/debug/openhelm-migrate'),
      path.join(WORKSPACE_ROOT, 'target/release/openhelm-migrate'),
    ]);
    const serverBin = resolveExecutable([
      process.env.OPENHELM_SERVER_BIN,
      path.join(WORKSPACE_ROOT, 'target/debug/openhelm-server'),
      path.join(WORKSPACE_ROOT, 'target/release/openhelm-server'),
    ]);
    if (!serverBin) {
      throw new Error('openhelm-server binary not found for Scenario 6');
    }

    const adminPg = new PgHelper(adminPgUrl);
    await adminPg.connect();
    let serverProc: ReturnType<typeof spawn> | null = null;
    let ctx: BrowserContext | null = null;

    try {
      await adminPg.query(`CREATE DATABASE "${targetDbName}"`);

      // 1. Dry-run preflight
      const dryRes = await runOpenHelmMigrate(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          dryRun: true,
          reportJsonPath: dryReportPath,
        },
        { binPath: migrateBin },
      );
      expect(dryRes.exitCode).toBe(0);
      const dryReport = dryRes.report as {
        status?: string;
        out_of_scope_skipped_tables?: Array<{ table: string; row_count: number }>;
        attachments_audit?: { sha256_mismatches?: number };
      } | null;
      expect(dryReport?.status).toBe('dry_run_ok');
      const dryOosMap = new Map(
        (dryReport?.out_of_scope_skipped_tables ?? []).map((t) => [t.table, t.row_count]),
      );
      expect(dryOosMap.get('meetings')).toBe(2);
      expect(dryOosMap.get('news')).toBe(2);
      expect(dryOosMap.get('forums')).toBe(1);
      expect(dryOosMap.get('documents')).toBe(2);
      expect(dryOosMap.get('budgets')).toBe(1);

      // 2. Live migration
      const liveRes = await runOpenHelmMigrate(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: liveReportPath,
        },
        { binPath: migrateBin },
      );
      expect(liveRes.exitCode).toBe(0);
      const liveReport = liveRes.report as {
        status?: string;
        out_of_scope_skipped_tables?: Array<{ table: string; row_count: number }>;
        attachments_audit?: { sha256_mismatches?: number };
      } | null;
      expect(liveReport?.status).toBe('live_ok');
      expect(liveReport?.attachments_audit?.sha256_mismatches).toBe(0);
      const liveOosMap = new Map(
        (liveReport?.out_of_scope_skipped_tables ?? []).map((t) => [t.table, t.row_count]),
      );
      expect(liveOosMap.get('meetings')).toBe(2);
      expect(liveOosMap.get('news')).toBe(2);
      expect(liveOosMap.get('forums')).toBe(1);
      expect(liveOosMap.get('documents')).toBe(2);
      expect(liveOosMap.get('budgets')).toBe(1);

      // 3. Boot ephemeral openhelm-server against migrated DB + files
      const port = await getFreePort();
      const baseUrl = `http://127.0.0.1:${port}`;
      serverProc = spawn(serverBin, [], {
        cwd: WORKSPACE_ROOT,
        env: {
          ...process.env,
          DATABASE_URL: targetPgUrl,
          OPENHELM_LISTEN_ADDR: `127.0.0.1:${port}`,
          OPENHELM_BASE_URL: baseUrl,
          OPENHELM_FILES_DIR: targetFilesDir,
          OPENHELM_JWT_SECRET: 'e2e_s6_ephemeral_migrator_jwt_secret_32_bytes',
          RUST_LOG: 'warn',
        },
        stdio: ['ignore', 'pipe', 'pipe'],
      });

      let serverStderr = '';
      serverProc.stderr?.on('data', (chunk: Buffer) => {
        serverStderr += chunk.toString('utf8');
      });

      let healthy = false;
      const deadline = Date.now() + 25_000;
      while (Date.now() < deadline) {
        if (serverProc.exitCode !== null) {
          throw new Error(
            `Ephemeral openhelm-server exited early (${serverProc.exitCode}): ${serverStderr}`,
          );
        }
        try {
          const h = await fetch(`${baseUrl}/healthz`, { signal: AbortSignal.timeout(1_500) });
          if (h.ok) {
            healthy = true;
            break;
          }
        } catch {
          // retry
        }
        await new Promise((r) => setTimeout(r, 200));
      }
      expect(healthy, `Ephemeral openhelm-server failed healthz: ${serverStderr}`).toBe(true);

      // 4. Browser UI login as migrated bcrypt user legacy_alice
      ctx = await browser.newContext({ baseURL: baseUrl });
      const page = await ctx.newPage();
      await loginViaUi(page, {
        login: 'legacy_alice',
        password: 'LegacyPass123!',
      });

      await page.goto('/projects/legacy-alpha/work-packages/details/1234/activity', {
        waitUntil: 'domcontentloaded',
      });
      await expect(page.getByTestId('wp-split-pane')).toContainText('Critical Core Migration Task');
      await expect(page.getByTestId('wp-split-pane')).toContainText('Internal security review passed');

      // 5. API continuity (#1251), SHA-256 attachment check, and CSV/XLSX exports
      const aliceClient = new OpenHelmApiClient({ baseUrl });
      await loginViaApi(aliceClient, { login: 'legacy_alice', password: 'LegacyPass123!' });
      const wp1234 = await aliceClient.getWorkPackage(1234);
      expect(Number(wp1234.id)).toBe(1234);

      const atts = await aliceClient.listAttachments(1234);
      expect(atts.length).toBe(1);
      if (atts[0]) {
        const dl = await aliceClient.downloadAttachment(atts[0].id);
        const expectedSha = await sha256File(
          path.join(getLegacyFilesDir(), 'attachment/file/2/release-checklist.md'),
        );
        expect(sha256Buffer(dl.buffer)).toBe(expectedSha);
      }

      const wp1251 = await aliceClient.createWorkPackage({
        project_id: wp1234.project_id,
        type_id: wp1234.type_id,
        subject: 'S6 Continuity #1251',
      });
      expect(Number(wp1251.id)).toBe(1251);

      const [csvBin, xlsxBin] = await Promise.all([
        aliceClient.exportWorkPackages({ format: 'csv', project_id: wp1234.project_id }),
        aliceClient.exportWorkPackages({ format: 'xlsx', project_id: wp1234.project_id }),
      ]);
      const csv = parseCsvBuffer(csvBin.buffer);
      const xlsx = parseXlsxBuffer(xlsxBin.buffer);
      expect(xlsx.firstSheet.rowCount).toBe(csv.rowCount);
      expect(JSON.stringify(xlsx.firstSheet.rows)).toContain('Critical Core Migration Task');
      expect(JSON.stringify(xlsx.firstSheet.rows)).toContain('S6 Continuity #1251');
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (serverProc && serverProc.exitCode === null) {
        serverProc.kill('SIGTERM');
        await new Promise<void>((resolve) => {
          const timer = setTimeout(() => {
            if (serverProc && serverProc.exitCode === null) {
              serverProc.kill('SIGKILL');
            }
            resolve();
          }, 2_500);
          serverProc?.once('close', () => {
            clearTimeout(timer);
            resolve();
          });
        });
      }
      await adminPg
        .query(`DROP DATABASE IF EXISTS "${targetDbName}" WITH (FORCE)`)
        .catch(() => undefined);
      await adminPg.close().catch(() => undefined);
      await fsp.rm(tmpDir, { recursive: true, force: true }).catch(() => undefined);
    }
  });

  test('Scenario 7: Gantt Auto-Scheduling (precedes + Lag + Holidays) + Historical Baseline + CJK Gantt PDF Export @tier4 @F12 @F13 @F17 @F20 @F24', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('t4s7');
    const proj = await createTestProject({
      name: `S7 GanttBaseline ${tag}`,
      modules: ['work_package_tracking', 'gantt', 'calendar'],
    });

    await withWorkingDaysLock(async () => {
      const origWorkingDays = await adminApi.getWorkingDays();
      const baselineDays = [1, 2, 3, 4, 5];
      const changedDays =
        origWorkingDays.working_days.length !== baselineDays.length ||
        baselineDays.some((d, idx) => origWorkingDays.working_days[idx] !== d);
      let holidayId: IdParam | null = null;

      try {
        if (changedDays) {
          await adminApi.updateWorkingDays({ working_days: baselineDays });
        }

        // 2026-07-10 is a Friday -> adding holiday forces auto-schedule past Fri + Sat/Sun
        const holiday = await adminApi.createNonWorkingDay({
          name: `S7 Holiday ${tag}`,
          date: '2026-07-10',
        });
        holidayId = holiday.id;

        const pred = await createTestWp({
          project_id: proj.id,
          subject: `S7_Pred_${tag}`,
          start_date: '2026-07-06',
          due_date: '2026-07-07',
          schedule_manually: true,
        });
        const succ = await createTestWp({
          project_id: proj.id,
          subject: `系統排程里程碑_${tag}`,
          start_date: '2026-07-08',
          due_date: '2026-07-09',
          schedule_manually: false,
        });

        await adminApi.createRelation(pred.id, {
          to_id: succ.id,
          relation_type: 'precedes',
          lag: 1,
        });

        // Wait >1s to separate journal baseline timestamps cleanly
        await new Promise((r) => setTimeout(r, 1_100));
        const succAtBaseline = await adminApi.getWorkPackage(succ.id);
        expect(succAtBaseline.start_date).toBe('2026-07-09');
        expect(succAtBaseline.due_date).toBe('2026-07-13');
        const journalsBefore = await adminApi.listJournals(succ.id);
        const lastBefore = journalsBefore[journalsBefore.length - 1]?.created_at;
        const tBaseline =
          typeof lastBefore === 'string' && !Number.isNaN(Date.parse(lastBefore))
            ? new Date(Date.parse(lastBefore) + 250).toISOString()
            : new Date().toISOString();
        await new Promise((r) => setTimeout(r, 1_100));

        // Push predecessor to Thu 2026-07-09; Fri 2026-07-10 is holiday, Sat/Sun non-working,
        // lag=1 shifts successor past Mon 2026-07-13 to 2026-07-14
        await adminApi.updateWorkPackage(pred.id, {
          start_date: '2026-07-08',
          due_date: '2026-07-09',
        });

        const updatedSucc = await adminApi.getWorkPackage(succ.id);
        expect(updatedSucc.start_date).toBe('2026-07-14');
        expect(updatedSucc.due_date).toBe('2026-07-15');

        // Verify historical baseline API reports both pred and succ pre-push dates
        const rawBaseline = await adminApi.listWorkPackagesRaw({
          project_id: proj.id,
          timestamps: `oneWeekAgo@00:00,${tBaseline}`,
        });
        const baselinesByWp = rawBaseline['baselines_by_wp'] as
          | Record<
              string,
              Array<{ existed?: boolean; start_date?: string | null; due_date?: string | null }>
            >
          | undefined;
        const predBaselines = baselinesByWp?.[String(pred.id)];
        expect(Array.isArray(predBaselines)).toBe(true);
        expect(predBaselines?.[0]?.existed).toBe(false);
        expect(predBaselines?.[1]?.existed).toBe(true);
        expect(predBaselines?.[1]?.start_date).toBe('2026-07-06');
        expect(predBaselines?.[1]?.due_date).toBe('2026-07-07');

        const succBaselines = baselinesByWp?.[String(succ.id)];
        expect(Array.isArray(succBaselines)).toBe(true);
        expect(succBaselines?.[0]?.existed).toBe(false);
        expect(succBaselines?.[1]?.existed).toBe(true);
        expect(succBaselines?.[1]?.start_date).toBe('2026-07-09');
        expect(succBaselines?.[1]?.due_date).toBe('2026-07-13');

        // Verify Gantt UI + Baseline toggle in en & zh-HK
        await authPage.goto(`/projects/${proj.identifier}/gantt`, {
          waitUntil: 'domcontentloaded',
        });
        const gantt = authPage.getByTestId('gantt-chart');
        await expect(gantt).toBeVisible();
        await expect(gantt).toContainText(succ.subject);

        await switchLanguage(authPage, 'zh-HK');
        await authPage.getByTestId('gantt-baseline-toggle').click();
        await assertNoMissingI18nKeys(authPage);
        await switchLanguage(authPage, 'en');

        // Export Gantt PDF with CJK subject and validate via inspectPdfBuffer
        const pdfBin = await adminApi.exportGanttPdf({
          format: 'pdf',
          project_id: proj.id,
          mode: 'week',
        });
        expect(pdfBin.status).toBe(200);
        const pdf = inspectPdfBuffer(pdfBin.buffer, { expectedTexts: [succ.subject] });
        expect(pdf.isValidPdf).toBe(true);
        expect(pdf.hasCjkFont).toBe(true);
        expect(pdf.hasToUnicodeCmap).toBe(true);
        expect(pdfContainsText(pdf, succ.subject)).toBe(true);
      } finally {
        if (holidayId !== null) {
          await adminApi.deleteNonWorkingDay(holidayId).catch(() => undefined);
        }
        if (changedDays) {
          await adminApi
            .updateWorkingDays({ working_days: origWorkingDays.working_days })
            .catch(() => undefined);
        }
      }
    });
  });

  test('Scenario 11: Power-User Automation: Saved Queries + Custom Actions + Bulk Edit + XLSX Export @tier4 @F13 @F14 @F15 @F24', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    test.setTimeout(90_000);
    const tag = uniqueId('t4s11');
    const proj = await createTestProject({
      name: `S11 PowerUser ${tag}`,
      modules: ['work_package_tracking'],
    });

    let cfId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sTriagedId: IdParam | null = null;
    let actionId: IdParam | null = null;
    let queryId: IdParam | null = null;

    try {
      const cf = await adminApi.createCustomField({
        name: `S11Batch_${tag}`,
        field_format: 'string',
        is_for_all: true,
        is_filter: true,
      });
      cfId = cf.id;
      const cfKey = `cf_${cf.id}`;

      const sOpen = await adminApi.createStatus({ name: `S11Open_${tag}`, is_closed: false });
      sOpenId = sOpen.id;
      const sTriaged = await adminApi.createStatus({ name: `S11Triaged_${tag}`, is_closed: false });
      sTriagedId = sTriaged.id;

      const ca = await adminApi.createCustomAction({
        name: `TriageNow_${tag}`,
        description: 'Automated one-click triage',
        conditions: { project_ids: [Number(proj.id)] },
        actions: {
          status_id: Number(sTriaged.id),
          comment: `CustomAction triage ${tag}`,
        },
      });
      actionId = ca.id;

      const w1 = await createTestWp({
        project_id: proj.id,
        status_id: sOpen.id,
        subject: `S11_One_${tag}`,
        custom_data: { [cfKey]: `Batch_${tag}` },
      });
      const w2 = await createTestWp({
        project_id: proj.id,
        status_id: sOpen.id,
        subject: `S11_Two_${tag}`,
        custom_data: { [cfKey]: `Batch_${tag}` },
      });
      const w3 = await createTestWp({
        project_id: proj.id,
        status_id: sOpen.id,
        subject: `S11_Three_${tag}`,
        custom_data: { [cfKey]: `Batch_${tag}` },
      });

      const savedQuery = await adminApi.createQuery({
        name: `S11 Query ${tag}`,
        project_id: proj.id,
        is_public: true,
        filters: [{ field: `custom_field_${cf.id}`, operator: '=', values: [`Batch_${tag}`] }],
        sort_by: 'id:asc',
      });
      queryId = savedQuery.id;

      // 1. Execute Custom Action on w1 via split-pane UI
      await authPage.goto(
        `/projects/${proj.identifier}/work-packages/details/${w1.id}/overview`,
        { waitUntil: 'domcontentloaded' },
      );
      const caBtn = authPage.getByTestId(`custom-action-${ca.id}`);
      await expect(caBtn).toBeVisible({ timeout: 10_000 });
      await Promise.all([
        authPage.waitForResponse(
          (r) =>
            r.request().method() === 'POST' &&
            r.url().includes(`/custom-actions/${ca.id}/execute`),
        ),
        caBtn.click(),
      ]);
      expect(String((await adminApi.getWorkPackage(w1.id)).status_id)).toBe(String(sTriaged.id));

      // 2. Open Saved Query table & Bulk Edit w2 + w3 via UI
      await authPage.goto(
        `/projects/${proj.identifier}/work-packages?query_id=${savedQuery.id}`,
        { waitUntil: 'domcontentloaded' },
      );
      const table = authPage.getByTestId('wp-tree-table');
      await expect(table).toContainText(w2.subject);
      await expect(table).toContainText(w3.subject);

      const cb2 = table
        .locator(
          `[data-testid="wp-row-checkbox-${w2.id}"], tr:has-text("${w2.subject}") input[type="checkbox"], [role="row"]:has-text("${w2.subject}") input[type="checkbox"]`,
        )
        .first();
      const cb3 = table
        .locator(
          `[data-testid="wp-row-checkbox-${w3.id}"], tr:has-text("${w3.subject}") input[type="checkbox"], [role="row"]:has-text("${w3.subject}") input[type="checkbox"]`,
        )
        .first();
      await cb2.click();
      await cb3.click();

      await authPage.getByTestId('bulk-edit-btn').click();
      const statusSelect = authPage.getByTestId('bulk-status-select');
      await expect(statusSelect).toBeVisible();
      await statusSelect.selectOption({ label: sTriaged.name });

      await Promise.all([
        authPage.waitForResponse(
          (r) => r.request().method() === 'POST' && r.url().includes('/api/v1/work-packages/bulk'),
        ),
        authPage.getByTestId('bulk-apply-btn').click(),
      ]);

      await expect
        .poll(async () => {
          const [a, b] = await Promise.all([
            adminApi.getWorkPackage(w2.id),
            adminApi.getWorkPackage(w3.id),
          ]);
          return (
            String(a.status_id) === String(sTriaged.id) &&
            String(b.status_id) === String(sTriaged.id)
          );
        })
        .toBe(true);

      // 3. Export Work Packages XLSX and verify all 3 WPs carry updated status
      const xlsxBin = await adminApi.exportWorkPackages({
        format: 'xlsx',
        project_id: proj.id,
      });
      const xlsx = parseXlsxBuffer(xlsxBin.buffer);
      expect(xlsx.firstSheet.rowCount).toBe(3);
      const serialized = JSON.stringify(xlsx.firstSheet.rows);
      expect(serialized).toContain(w1.subject);
      expect(serialized).toContain(w2.subject);
      expect(serialized).toContain(w3.subject);
      expect(serialized).toContain(sTriaged.name);
    } finally {
      if (queryId !== null) await adminApi.deleteQuery(queryId).catch(() => undefined);
      if (actionId !== null) await adminApi.deleteCustomAction(actionId).catch(() => undefined);
      if (sTriagedId !== null) await adminApi.deleteStatus(sTriagedId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
      if (cfId !== null) await adminApi.deleteCustomField(cfId).catch(() => undefined);
    }
  });

  test('Scenario 13: Clean-Room Out-of-Scope Surface Audit + Embedded SPA/OpenAPI Health & Scale Pagination Check @tier4 @F01 @F04 @F10 @F26 @OOS', async ({
    adminApi,
    api,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('t4s13');
    const proj = await createTestProject({
      name: `S13 CleanScale ${tag}`,
      modules: ['work_package_tracking', 'gantt', 'boards', 'wiki', 'time_and_costs'],
    });

    // 1. Health, OpenAPI, LICENSE, SPA HTML/HEAD
    const health = await api.healthz();
    expect(health.status).toBe('ok');
    expect(health.db).toBe('ok');

    const licenseText = fs.readFileSync(path.join(WORKSPACE_ROOT, 'LICENSE'), 'utf8');
    expect(licenseText).toContain('GNU AFFERO GENERAL PUBLIC LICENSE');

    const spaGet = await api.rawRequest('GET', '/', { skipAuth: true });
    expect(spaGet.status).toBe(200);
    expect(spaGet.headers.get('cache-control') ?? '').toContain('no-cache');
    const spaHead = await api.rawRequest('HEAD', '/', { skipAuth: true });
    expect(spaHead.status).toBe(200);
    expect(spaHead.bodyText).toBe('');

    const openApiRes = await api.rawRequest('GET', '/api-docs/openapi.json', { skipAuth: true });
    expect(openApiRes.status).toBe(200);
    const openApiDoc = openApiRes.json as { paths?: Record<string, unknown>; components?: { schemas?: Record<string, unknown> } };
    const pathKeys = Object.keys(openApiDoc.paths ?? {});
    expect(pathKeys.length).toBeGreaterThanOrEqual(155);
    const oosRegex = /\/(meetings|news|forums|documents|budgets|storages|file_links|repositories|changesets|bcf|bim|github|gitlab)\b/i;
    for (const k of pathKeys) {
      expect(k).not.toMatch(oosRegex);
    }

    // 2. Bilingual Clean-Room UI Sidebar & Quick-Add Audit
    const oosEn = /\b(Meetings|News|Forums|Documents|Budgets|Cloud\s*Storages?|Repositories|GitHub|GitLab|BIM|SVN)\b/i;
    const oosZh = /(會議|新聞|論壇|文件模組|預算|雲端儲存|版本庫)/;

    for (const locale of ['en', 'zh-HK'] as const) {
      await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await switchLanguage(authPage, locale);
      await assertNoMissingI18nKeys(authPage);

      await authPage.goto(`/projects/${proj.identifier}/overview`, {
        waitUntil: 'domcontentloaded',
      });
      const navText = (await authPage.locator('nav, aside').allInnerTexts()).join(' ');
      expect(navText).not.toMatch(oosEn);
      expect(navText).not.toMatch(oosZh);
    }
    await switchLanguage(authPage, 'en');

    // 3. Scale pagination, ltree hierarchy, pg_trgm search, and validation error bounds
    const root = await createTestWp({ project_id: proj.id, subject: `S13_GatewayRoot_${tag}` });
    for (let i = 1; i <= 5; i += 1) {
      await createTestWp({
        project_id: proj.id,
        parent_id: root.id,
        subject: `S13_GatewayChild_${i}_${tag}`,
      });
    }

    const collected: string[] = [];
    let cursor: string | undefined;
    for (let i = 0; i < 6; i += 1) {
      const pageRes = await adminApi.listWorkPackagesRaw({
        project_id: proj.id,
        show_hierarchies: true,
        limit: 2,
        ...(cursor ? { cursor } : {}),
      });
      const items = pageRes['items'] as Array<{ id: IdParam }>;
      for (const item of items) collected.push(String(item.id));
      if (pageRes['has_more'] === true && typeof pageRes['next_cursor'] === 'string') {
        cursor = pageRes['next_cursor'];
      } else {
        break;
      }
    }
    expect(collected.length).toBe(6);
    expect(new Set(collected).size).toBe(6);
    expect(collected[0]).toBe(String(root.id));

    const trgm = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      filters: [{ field: 'search', operator: '~', values: [`S13_GatewayRoot_${tag}`] }],
    });
    expect(trgm['total']).toBe(1);

    const invalidCursor = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, cursor: 'bad-cursor-xyz' },
    });
    expect(invalidCursor.status).toBe(422);
  });
});
