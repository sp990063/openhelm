import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { BrowserContext, Page } from '@playwright/test';
import {
  type AdminUserDto,
  type AuthProviderDto,
  type IdParam,
  type JsonObject,
  type NotificationWsSession,
  OpenHelmApiClient,
  type RoleDto,
  type WorkflowApprovalGateDto,
  type WorkflowApprovalStepInput,
  type WorkflowDto,
  type WpStatusDto,
  type WpTypeDto,
  unwrapList,
} from '../../helpers/api';
import {
  createPatViaApi,
  generateTotpCode,
  loginViaApi,
  loginViaLdapApi,
  loginViaLdapUi,
  loginViaUi,
  patAuthHeaders,
  uniqueIdentifier,
} from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';
import { PgHelper, sha256Buffer } from '../../helpers/migrator';
import { ScimClient } from '../../helpers/scim';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT = process.env.OPENHELM_WORKSPACE_ROOT ?? path.resolve(HERE, '../../../..');
const BCRYPT_HASH_LEGACY_PW = '$2b$10$6FOrsQhmiZnGswf8L01vKO6.DbCnFO.85CPAFCVZLW8yGTjrDV01u';

function getDatabaseUrl(): string {
  return (
    process.env.OPENHELM_DATABASE_URL ||
    process.env.DATABASE_URL ||
    'postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm'
  );
}

function getBaseUrl(): string {
  return (process.env.OPENHELM_BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');
}

function getMockOidcIssuerUrl(): string {
  return (process.env.MOCK_OIDC_URL || 'http://localhost:8081/default').replace(/\/+$/, '');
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

function getMockSamlUrl(): string {
  return (process.env.MOCK_SAML_URL || 'http://localhost:8082').replace(/\/+$/, '');
}

function readMockSamlIdpCert(): string {
  return fs.readFileSync(path.join(WORKSPACE_ROOT, 'fixtures/mock-saml/idp.crt'), 'utf8');
}

interface ScopedAccount {
  user: AdminUserDto;
  password: string;
  client: OpenHelmApiClient;
  roleId?: IdParam;
  membershipId?: IdParam;
}

interface GateFixture {
  type: WpTypeDto;
  sOpen: WpStatusDto;
  sApproved: WpStatusDto;
  sRejected: WpStatusDto;
  submitterRole: RoleDto;
  workflows: WorkflowDto[];
  gate: WorkflowApprovalGateDto;
}

async function createLocalAccount(
  adminApi: OpenHelmApiClient,
  prefix: string,
  opts?: { admin?: boolean; language?: 'en' | 'zh-HK' },
): Promise<ScopedAccount> {
  const suffix = `${prefix}_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`;
  const password = 'PairwisePass123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: prefix,
    last_name: 'User',
    display_name: `${prefix} ${suffix}`,
    admin: opts?.admin ?? false,
    active: true,
    language: opts?.language ?? 'en',
  });
  const client = new OpenHelmApiClient();
  await loginViaApi(client, { login: user.login, password });
  return { user, password, client };
}

async function setupStatusGate(
  adminApi: OpenHelmApiClient,
  tag: string,
  steps: WorkflowApprovalStepInput[],
): Promise<GateFixture> {
  let typeId: IdParam | null = null;
  let sOpenId: IdParam | null = null;
  let sApprovedId: IdParam | null = null;
  let sRejectedId: IdParam | null = null;
  let submitterRoleId: IdParam | null = null;
  const workflowIds: IdParam[] = [];
  let gateId: IdParam | null = null;

  try {
    const type = await adminApi.createType({ name: `PwType_${tag}` });
    typeId = type.id;

    const sOpen = await adminApi.createStatus({ name: `PwOpen_${tag}`, is_closed: false });
    sOpenId = sOpen.id;

    const sApproved = await adminApi.createStatus({ name: `PwApproved_${tag}`, is_closed: true });
    sApprovedId = sApproved.id;

    const sRejected = await adminApi.createStatus({ name: `PwRejected_${tag}`, is_closed: false });
    sRejectedId = sRejected.id;

    const submitterRole = await adminApi.createRole({
      name: `PwSubRole_${tag}`,
      permissions: [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
        'add_work_package_notes',
      ],
    });
    submitterRoleId = submitterRole.id;

    const wf1 = await adminApi.createWorkflow({
      type_id: type.id,
      role_id: submitterRole.id,
      old_status_id: sOpen.id,
      new_status_id: sApproved.id,
    });
    workflowIds.push(wf1.id);

    const wf2 = await adminApi.createWorkflow({
      type_id: type.id,
      role_id: submitterRole.id,
      old_status_id: sOpen.id,
      new_status_id: sRejected.id,
    });
    workflowIds.push(wf2.id);

    const gate = await adminApi.createWorkflowApprovalGate({
      type_id: type.id,
      from_status_id: sOpen.id,
      to_status_id: sApproved.id,
      reject_to_status_id: sRejected.id,
      steps,
    });
    gateId = gate.id;

    return {
      type,
      sOpen,
      sApproved,
      sRejected,
      submitterRole,
      workflows: [wf1, wf2],
      gate,
    };
  } catch (err) {
    if (gateId !== null) await adminApi.deleteWorkflowApprovalGate(gateId).catch(() => undefined);
    for (let i = workflowIds.length - 1; i >= 0; i -= 1) {
      const id = workflowIds[i];
      if (id !== undefined) await adminApi.deleteWorkflow(id).catch(() => undefined);
    }
    if (submitterRoleId !== null) await adminApi.deleteRole(submitterRoleId).catch(() => undefined);
    if (sRejectedId !== null) await adminApi.deleteStatus(sRejectedId).catch(() => undefined);
    if (sApprovedId !== null) await adminApi.deleteStatus(sApprovedId).catch(() => undefined);
    if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
    if (typeId !== null) await adminApi.deleteType(typeId).catch(() => undefined);
    throw err;
  }
}

async function teardownStatusGate(
  adminApi: OpenHelmApiClient,
  fix: GateFixture | null,
): Promise<void> {
  if (!fix) return;
  await adminApi.deleteWorkflowApprovalGate(fix.gate.id).catch(() => undefined);
  for (const wf of fix.workflows) {
    await adminApi.deleteWorkflow(wf.id).catch(() => undefined);
  }
  await adminApi.deleteRole(fix.submitterRole.id).catch(() => undefined);
  await adminApi.deleteStatus(fix.sRejected.id).catch(() => undefined);
  await adminApi.deleteStatus(fix.sApproved.id).catch(() => undefined);
  await adminApi.deleteStatus(fix.sOpen.id).catch(() => undefined);
  await adminApi.deleteType(fix.type.id).catch(() => undefined);
}

async function findRoleId(adminApi: OpenHelmApiClient, name: string): Promise<IdParam> {
  const roles = await adminApi.listRoles();
  const matched = roles.find((r) => r.name.toLowerCase() === name.toLowerCase()) ?? roles[0];
  if (!matched) throw new Error(`Missing role '${name}'`);
  return matched.id;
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
  const mockSamlUrl = getMockSamlUrl();
  return adminApi.createAuthProvider({
    display_name: `SAML ${slug}`,
    slug,
    provider_type: 'saml',
    enabled: true,
    options: {
      idp_entity_id: `${mockSamlUrl}/entityid`,
      idp_sso_service_url: `${mockSamlUrl}/api/saml/sso`,
      idp_cert: readMockSamlIdpCert(),
      want_assertions_signed: true,
      allowed_clock_drift_secs: 60,
    },
  });
}

async function driveOidcUiLogin(
  page: Page,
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
    .locator('input#username, input[name="username"], input[name="user"], input[type="text"]')
    .first();
  await userInput.waitFor({ state: 'visible', timeout: 10_000 });
  await userInput.fill(username);
  await page.locator('button[type="submit"], input[type="submit"]').first().click();

  await page.waitForURL(/\/(my\/page|projects|work-packages)/, { timeout: 20_000 });
}

async function driveSamlUiLogin(
  page: Page,
  providerSlug: string,
  username: string,
): Promise<string> {
  await page.goto('/login', { waitUntil: 'domcontentloaded' });
  const samlTrigger = page
    .locator(
      `[data-testid="saml-login-${providerSlug}"], a[href*="/saml/${providerSlug}"], button[data-provider="${providerSlug}"]`,
    )
    .first();
  await expect(samlTrigger).toBeVisible();
  await samlTrigger.click();

  // Handle boxyhq/mock-saml UI form (#username local part + #domain + #password)
  const samlUserInput = page.locator('input#username[name="username"]').first();
  await samlUserInput.waitFor({ state: 'visible', timeout: 10_000 });
  await samlUserInput.fill(username);
  const domainInput = page.locator('input#domain[name="domain"]').first();
  if (await domainInput.isVisible().catch(() => false)) {
    await domainInput.fill('openhelm.local');
  }
  const passInput = page.locator('input#password[type="password"]').first();
  if (await passInput.isVisible().catch(() => false)) {
    await passInput.fill('samlstrongpassword');
  }
  await page.locator('button[type="submit"]').first().click();
  await page.waitForURL(/\/(my\/page|projects|work-packages)/, { timeout: 25_000 });

  const samlToken = await page.evaluate(() => localStorage.getItem('openhelm_token'));
  expect(samlToken).toBeTruthy();
  return samlToken!;
}

test.describe('Tier 3 Pairwise: Core Platform, Enterprise Auth & Status Gate', () => {
  // =========================================================================
  // 1. Bilingual zh-HK/en + Local Auth + 2FA TOTP challenge
  // =========================================================================
  test('1. Bilingual zh-HK/en shell switching + Local Auth + 2FA TOTP enrollment, challenge, and disable @tier3 @F03 @F05 @F06', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    test.setTimeout(90_000);
    let acc: ScopedAccount | null = null;
    let ctx: BrowserContext | null = null;

    try {
      acc = await createLocalAccount(adminApi, `pw1_${uniqueId('u')}`, { language: 'zh-HK' });

      const setup = await acc.client.setupTotp();
      const secret = setup.secret_base32 || setup.secret;
      expect(secret.length).toBeGreaterThanOrEqual(16);

      await acc.client.verifyTotp({ code: generateTotpCode(secret) });
      expect((await acc.client.me()).totp_enabled).toBe(true);

      // Password-only API login must challenge TOTP without granting a session
      const probe = new OpenHelmApiClient();
      const missingTotpRes = await probe.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login: acc.user.login, password: acc.password },
      });
      if (missingTotpRes.status === 200 && missingTotpRes.json) {
        expect((missingTotpRes.json as JsonObject).totp_required).toBe(true);
        expect((await probe.rawRequest('GET', '/api/v1/auth/me')).status).toBe(401);
      } else {
        expect([401, 403]).toContain(missingTotpRes.status);
      }

      // Advance to next TOTP window to avoid same-step replay rejection
      const stepWaitMs = 30_000 - (Date.now() % 30_000) + 500;
      await new Promise((resolve) => setTimeout(resolve, Math.min(stepWaitMs, 31_000)));

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, {
        login: acc.user.login,
        password: acc.password,
        totpSecret: secret,
      });
      await expect(page.getByTestId('user-menu')).toBeVisible();

      await page.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await switchLanguage(page, 'zh-HK');
      await expect(page.locator('body')).toContainText(/我的頁面|待我審批|我的任務/);
      await assertNoMissingI18nKeys(page);

      await switchLanguage(page, 'en');
      await expect(page.locator('body')).toContainText(/My Page|Pending My Approval|My Work Packages/i);
      await assertNoMissingI18nKeys(page);

      await page.goto('/my/account', { waitUntil: 'domcontentloaded' });
      await expect(page.locator('body')).toContainText(acc.user.login);
      await assertNoMissingI18nKeys(page);

      // Disable TOTP and verify password-only login works again
      await acc.client.disableTotp({ current_password: acc.password });
      expect((await acc.client.me()).totp_enabled).toBe(false);

      const postDisableClient = new OpenHelmApiClient();
      await loginViaApi(postDisableClient, { login: acc.user.login, password: acc.password });
      expect((await postDisableClient.me()).login).toBe(acc.user.login);
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (acc) await adminApi.deleteUser(acc.user.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 2. PAT Bearer Auth + Multi-Tenant org_id isolation + Private Project RBAC
  // =========================================================================
  test('2. PAT Bearer Auth (read vs api scope) + Multi-Tenant org_id isolation + Private Project RBAC @tier3 @F02 @F06 @F11', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw2');
    const org2Slug = uniqueIdentifier('org2pw');
    const org2Login = `org2_${tag}`;
    const pg = new PgHelper(getDatabaseUrl());

    let org2Id: number | null = null;
    let member: ScopedAccount | null = null;
    let outsider: ScopedAccount | null = null;
    let roleId: IdParam | null = null;
    let membershipId: IdParam | null = null;
    let createdByPatId: IdParam | null = null;

    try {
      const privProj = await createTestProject({
        name: `PrivOrg1_${tag}`,
        public: false,
        modules: ['work_package_tracking'],
      });
      const org1Wp = await createTestWp({
        project_id: privProj.id,
        subject: `Org1PrivWP_${tag}`,
      });

      member = await createLocalAccount(adminApi, `m_${tag}`);
      outsider = await createLocalAccount(adminApi, `out_${tag}`);

      const role = await adminApi.createRole({
        name: `Pw2Member_${tag}`,
        permissions: ['view_project', 'view_work_packages', 'add_work_packages'],
      });
      roleId = role.id;

      const mem = await adminApi.createProjectMembership(privProj.id, {
        user_id: member.user.id,
        role_ids: [role.id],
      });
      membershipId = mem.id;

      const readPat = await createPatViaApi(member.client, {
        name: `read-${tag}`,
        scopes: ['read'],
      });
      const writePat = await createPatViaApi(member.client, {
        name: `api-${tag}`,
        scopes: ['api'],
      });

      // Read-only PAT reads member private project but cannot create WP
      const readClient = new OpenHelmApiClient({
        defaultHeaders: patAuthHeaders(readPat.token),
      });
      const readProjRes = await readClient.rawRequest('GET', `/api/v1/projects/${privProj.id}`);
      expect(readProjRes.status).toBe(200);
      const deniedWrite = await readClient.rawRequest('POST', '/api/v1/work-packages', {
        body: { project_id: privProj.id, subject: `DeniedReadPat_${tag}` },
      });
      expect(deniedWrite.status).toBe(403);

      // API-scoped PAT creates WP in private project
      const writeClient = new OpenHelmApiClient({
        defaultHeaders: patAuthHeaders(writePat.token),
      });
      const createdWp = await writeClient.createWorkPackage({
        project_id: privProj.id,
        subject: `PatCreatedWP_${tag}`,
      });
      createdByPatId = createdWp.id;
      expect(createdWp.subject).toBe(`PatCreatedWP_${tag}`);

      // Non-member in Org 1 cannot view private project
      const outsiderRes = await outsider.client.rawRequest('GET', `/api/v1/projects/${privProj.id}`);
      expect([403, 404]).toContain(outsiderRes.status);

      // Create Org 2 tenant and verify strict cross-tenant isolation even with spoofed X-Org-Id
      await pg.connect();
      const orgRes = await pg.query<{ id: string }>(
        `INSERT INTO organizations (slug, name, is_default) VALUES ($1, $2, FALSE) RETURNING id::text AS id`,
        [org2Slug, `Org2 ${tag}`],
      );
      org2Id = Number(orgRes.rows[0]?.id);
      expect(org2Id).toBeGreaterThan(1);

      const userRes = await pg.query<{ id: string }>(
        `INSERT INTO users (org_id, login, firstname, lastname, mail, admin, status, language)
         VALUES ($1, $2, 'Org2', 'Admin', $3, TRUE, 'active', 'en') RETURNING id::text AS id`,
        [org2Id, org2Login, `${org2Login}@openhelm.local`],
      );
      const org2UserId = Number(userRes.rows[0]?.id);
      await pg.query(
        `INSERT INTO user_credentials (org_id, user_id, algorithm, password_hash)
         VALUES ($1, $2, 'bcrypt', $3)`,
        [org2Id, org2UserId, BCRYPT_HASH_LEGACY_PW],
      );

      const org2Client = new OpenHelmApiClient();
      const org2LoginRes = await org2Client.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login: org2Login, password: 'LegacyBcrypt123!', org_slug: org2Slug },
      });
      expect(org2LoginRes.status, org2LoginRes.bodyText).toBe(200);
      const body = org2LoginRes.json as JsonObject | null;
      const tok =
        (typeof body?.access_token === 'string' && body.access_token) ||
        (typeof body?.token === 'string' && body.token) ||
        null;
      expect(tok).toBeTruthy();
      if (tok) org2Client.setBearerToken(tok);

      const crossProj = await org2Client.rawRequest('GET', `/api/v1/projects/${privProj.id}`, {
        headers: { 'X-Org-Id': '1', 'X-Organization-Id': '1' },
      });
      expect([403, 404]).toContain(crossProj.status);

      const crossWp = await org2Client.rawRequest('GET', `/api/v1/work-packages/${org1Wp.id}`, {
        headers: { 'X-Org-Id': '1' },
      });
      expect([403, 404]).toContain(crossWp.status);
    } finally {
      if (createdByPatId !== null) await adminApi.deleteWorkPackage(createdByPatId).catch(() => undefined);
      if (org2Id !== null) {
        await pg.query('DELETE FROM organizations WHERE id = $1', [org2Id]).catch(() => undefined);
      }
      await pg.close().catch(() => undefined);
      if (membershipId !== null && roleId !== null) {
        // Project fixture cleans up project memberships when project deletes; still clean role/users cleanly
      }
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (outsider) await adminApi.deleteUser(outsider.user.id).catch(() => undefined);
      if (member) await adminApi.deleteUser(member.user.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 3. OIDC Login + External Group Claims + Local Group/Supervisor Immutability + Status Gate
  // =========================================================================
  test('3. OIDC UI login preserves local Groups/Supervisors/Roles against external group claims and triggers Status Gate @tier3 @F07 @F09 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw3');
    const slug = uniqueIdentifier('oidc');
    const proj = await createTestProject({ name: `OidcGate_${tag}` });

    let providerId: IdParam | null = null;
    let groupId: IdParam | null = null;
    let sup: ScopedAccount | null = null;
    let gateFix: GateFixture | null = null;
    let aliceId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const provider = await createTempOidcProvider(adminApi, slug);
      providerId = provider.id;

      sup = await createLocalAccount(adminApi, `oidcsup_${tag}`);
      const localGroup = await adminApi.createGroup({ name: `local-oidc-grp-${tag}` });
      groupId = localGroup.id;
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      // First OIDC UI login (oidc_alice in mock-oidc carries external group claims)
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await driveOidcUiLogin(page, provider.slug, 'oidc_alice');
      await expect(page.getByTestId('user-menu')).toBeVisible();

      const aliceInitialToken = await page.evaluate(
        () => localStorage.getItem('openhelm_token') || '',
      );
      expect(aliceInitialToken.length).toBeGreaterThan(10);
      const alice = await new OpenHelmApiClient({ bearerToken: aliceInitialToken }).me();
      expect(alice.id).toBeTruthy();
      aliceId = alice.id;

      await adminApi.addGroupMember(localGroup.id, alice.id);
      await adminApi.upsertOrgMemberships([
        { user_id: alice.id, department: 'Platform', supervisor_user_id: sup.user.id },
      ]);
      await adminApi.createProjectMembership(proj.id, {
        user_id: alice.id,
        role_ids: [gateFix.submitterRole.id],
      });
      await adminApi.createProjectMembership(proj.id, {
        user_id: sup.user.id,
        role_ids: [gateFix.submitterRole.id],
      });

      // Second OIDC UI login in fresh context -> local group/dept/supervisor/roles MUST remain immutable
      await ctx.close();
      ctx = await browser.newContext();
      const page2 = await ctx.newPage();
      await driveOidcUiLogin(page2, provider.slug, 'oidc_alice');
      const token = await page2.evaluate(() => localStorage.getItem('openhelm_token'));
      expect(token).toBeTruthy();

      const grpMembers = await adminApi.listGroupMembers(localGroup.id);
      expect(grpMembers.some((m) => String(m.id) === String(alice.id))).toBe(true);
      const allGroups = await adminApi.listGroups();
      expect(allGroups.some((g) => g.name.includes('oidc_admin') || g.name.includes('ext_'))).toBe(false);
      const orgMem = (await adminApi.listOrgMemberships()).find((m) => String(m.user_id) === String(alice.id));
      expect(orgMem?.department).toBe('Platform');
      expect(String(orgMem?.supervisor_user_id)).toBe(String(sup.user.id));

      // Trigger Status Gate using alice's OIDC session JWT and approve via local supervisor
      const aliceClient = new OpenHelmApiClient({ bearerToken: token ?? undefined });
      const wp = await aliceClient.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `OidcGateWP_${tag}`,
      });
      wpId = wp.id;

      await aliceClient.updateWorkPackage(wp.id, { status_id: gateFix.sApproved.id });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(
        String(gateFix.sApproved.id),
      );
      expect(
        (await sup.client.listPendingApprovals()).some((p) => String(p.work_package_id) === String(wp.id)),
      ).toBe(true);

      await sup.client.approveWorkPackage(wp.id, { comment: 'OIDC local sup approved' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(
        String(gateFix.sApproved.id),
      );
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (aliceId !== null) {
        await adminApi
          .upsertOrgMemberships([{ user_id: aliceId, department: null, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (groupId !== null) await adminApi.deleteGroup(groupId).catch(() => undefined);
      if (sup) await adminApi.deleteUser(sup.user.id).catch(() => undefined);
      if (providerId !== null) await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
    }
  });

  // =========================================================================
  // 4. LDAP Bind + Local Dept Tags CSV Import + Project Supervisor Override
  // =========================================================================
  test('4. LDAP Bind + Local Dept Tags CSV Import + Project Supervisor Override precedence on Status Gate @tier3 @F07 @F09 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw4');
    const slug = uniqueIdentifier('ldap');
    const proj = await createTestProject({ name: `LdapGate_${tag}` });

    let providerId: IdParam | null = null;
    let orgSup: ScopedAccount | null = null;
    let projSup: ScopedAccount | null = null;
    let gateFix: GateFixture | null = null;
    let ldapAliceId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const provider = await createTempLdapProvider(adminApi, slug);
      providerId = provider.id;
      orgSup = await createLocalAccount(adminApi, `lorgsup_${tag}`);
      projSup = await createLocalAccount(adminApi, `lprojsup_${tag}`);
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      const ldapClient = new OpenHelmApiClient();
      await loginViaLdapApi(ldapClient, {
        login: 'ldap_alice',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      const aliceMe = await ldapClient.me();
      ldapAliceId = aliceMe.id;

      // Import local dept tag + org supervisor via CSV
      const csv = [
        'login,department,job_title,supervisor_login',
        `${aliceMe.login},FinOps,Staff,${orgSup.user.login}`,
      ].join('\n');
      await adminApi.importOrgMembershipsCsv(csv);

      // Add Project Supervisor Override -> MUST override org_memberships supervisor on this project
      await adminApi.createSupervisorOverride(proj.id, {
        user_id: aliceMe.id,
        supervisor_user_id: projSup.user.id,
      });

      for (const uid of [aliceMe.id, orgSup.user.id, projSup.user.id]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: uid,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      // Re-login via LDAP UI -> local dept & override must stay intact
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaLdapUi(page, {
        login: 'ldap_alice',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      await expect(page.getByTestId('user-menu')).toBeVisible();

      const orgMem = (await adminApi.listOrgMemberships()).find((m) => String(m.user_id) === String(aliceMe.id));
      expect(orgMem?.department).toBe('FinOps');
      expect(String(orgMem?.supervisor_user_id)).toBe(String(orgSup.user.id));

      const wp = await ldapClient.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `LdapOverrideWP_${tag}`,
      });
      wpId = wp.id;

      await ldapClient.updateWorkPackage(wp.id, { status_id: gateFix.sApproved.id });

      expect(
        (await projSup.client.listPendingApprovals()).some((p) => String(p.work_package_id) === String(wp.id)),
      ).toBe(true);
      expect(
        (await orgSup.client.listPendingApprovals()).some((p) => String(p.work_package_id) === String(wp.id)),
      ).toBe(false);

      await projSup.client.approveWorkPackage(wp.id, { comment: 'Project override approved' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(
        String(gateFix.sApproved.id),
      );
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (ldapAliceId !== null) {
        await adminApi
          .upsertOrgMemberships([{ user_id: ldapAliceId, department: null, job_title: null, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (projSup) await adminApi.deleteUser(projSup.user.id).catch(() => undefined);
      if (orgSup) await adminApi.deleteUser(orgSup.user.id).catch(() => undefined);
      if (providerId !== null) await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
    }
  });

  // =========================================================================
  // 5. SCIM active: false Lockout + Pending Status Gate Approval + Re-enable Continuity
  // =========================================================================
  test('5. SCIM active:false locks user without wiping local org/roles and preserves pending Status Gate continuity upon re-enable @tier3 @F08 @F16', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw5');
    const proj = await createTestProject({ name: `ScimGate_${tag}` });

    let scimClientId: IdParam | null = null;
    let scimUserId: string | null = null;
    let sup: ScopedAccount | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;
    let scim: ScimClient | null = null;

    try {
      const scimCreateRes = await adminApi.rawRequest('POST', '/api/v1/admin/scim-clients', {
        body: { name: `Pw5Scim_${tag}` },
      });
      expect([200, 201]).toContain(scimCreateRes.status);
      const scimBody = scimCreateRes.json as { client: { id: IdParam }; token: string };
      scimClientId = scimBody.client.id;
      scim = new ScimClient({ baseUrl: getBaseUrl(), bearerToken: scimBody.token });

      sup = await createLocalAccount(adminApi, `scimsup_${tag}`);
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      const scimLogin = `scim_u_${tag}`;
      const createdScim = await scim.createUser({
        userName: scimLogin,
        externalId: `ext-${tag}`,
        name: { givenName: 'Scim', familyName: 'Continuity' },
        emails: [{ value: `${scimLogin}@openhelm.local`, primary: true }],
        active: true,
        groups: ['hostile-external-group'],
        roles: ['hostile-admin-role'],
      });
      scimUserId = createdScim.id;
      const scimNumericUserId = Number(createdScim.id);
      expect(Number.isInteger(scimNumericUserId) && scimNumericUserId > 0).toBe(true);

      // Set local password so the SCIM-provisioned user can obtain a JWT session
      const scimUserPw = 'ScimPass123!';
      await adminApi.updateUser(scimNumericUserId, { password: scimUserPw });
      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login: scimLogin, password: scimUserPw });

      await adminApi.upsertOrgMemberships([
        { user_id: scimNumericUserId, department: 'Compliance', supervisor_user_id: sup.user.id },
      ]);
      for (const uid of [scimNumericUserId, sup.user.id]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: uid,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await userClient.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `ScimGateWP_${tag}`,
      });
      wpId = wp.id;

      await userClient.updateWorkPackage(wp.id, { status_id: gateFix.sApproved.id });
      expect(
        (await sup.client.listPendingApprovals()).some((p) => String(p.work_package_id) === String(wp.id)),
      ).toBe(true);

      // SCIM deactivates user -> active: false
      const lockedRes = await scim.patchUser(createdScim.id, {
        Operations: [
          { op: 'replace', path: 'active', value: false },
          { op: 'replace', path: 'groups', value: [] },
        ],
      });
      expect(lockedRes.active).toBe(false);

      const lockedMeRes = await userClient.rawRequest('GET', '/api/v1/auth/me');
      expect(lockedMeRes.status).toBe(403);
      expect((lockedMeRes.json as JsonObject | null)?.code).toBe('ACCOUNT_NOT_ACTIVE');

      // Local org_memberships and project_memberships remain intact while locked
      const orgWhileLocked = (await adminApi.listOrgMemberships()).find(
        (m) => String(m.user_id) === String(scimNumericUserId),
      );
      expect(orgWhileLocked?.department).toBe('Compliance');
      expect(String(orgWhileLocked?.supervisor_user_id)).toBe(String(sup.user.id));

      // SCIM re-enables user -> active: true
      const reenabled = await scim.patchUser(createdScim.id, {
        Operations: [{ op: 'replace', path: 'active', value: true }],
      });
      expect(reenabled.active).toBe(true);
      expect((await userClient.me()).login).toBe(scimLogin);

      // Pending Status Gate request survived lockout/re-enable and completes cleanly
      await sup.client.approveWorkPackage(wp.id, { comment: 'Approved after SCIM re-enable' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(
        String(gateFix.sApproved.id),
      );
    } finally {
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (scimUserId !== null && scim !== null) {
        await scim.deleteUser(scimUserId).catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (sup) await adminApi.deleteUser(sup.user.id).catch(() => undefined);
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // 6. Status Gate Multi-Step + Active Delegation + My Page + WS Notification
  // =========================================================================
  test('6. Status Gate Multi-Step + Active Delegation ("由 X 代 Y 批核" / "Approved by X on behalf of Y") + My Page + WS Notification @tier3 @F13 @F16 @F23', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw6');
    const proj = await createTestProject({ name: `GateDelMulti_${tag}` });

    let sub: ScopedAccount | null = null;
    let supY: ScopedAccount | null = null;
    let delX: ScopedAccount | null = null;
    let step2Approver: ScopedAccount | null = null;
    let gateFix: GateFixture | null = null;
    let delegationId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let wsDel: NotificationWsSession | null = null;
    let ctx: BrowserContext | null = null;

    try {
      sub = await createLocalAccount(adminApi, `p6sub_${tag}`);
      supY = await createLocalAccount(adminApi, `p6supY_${tag}`);
      delX = await createLocalAccount(adminApi, `p6delX_${tag}`);
      step2Approver = await createLocalAccount(adminApi, `p6s2_${tag}`);

      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
        { step_order: 2, approver_type: 'specific_user', specific_user_id: step2Approver.user.id },
      ]);

      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: supY.user.id },
      ]);

      const now = Date.now();
      const delegation = await adminApi.createApprovalDelegation({
        delegator_id: supY.user.id,
        delegate_id: delX.user.id,
        valid_from: new Date(now - 3_600_000).toISOString(),
        valid_until: new Date(now + 86_400_000).toISOString(),
        reason: 'Conference travel',
      });
      delegationId = delegation.id;

      for (const acc of [sub, supY, delX, step2Approver]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      wsDel = await delX.client.connectNotificationsWs({
        token: delX.client.getBearerToken() ?? undefined,
        queryTokenParam: 'token',
      });

      const wp = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `MultiDelWP_${tag}`,
      });
      wpId = wp.id;

      await sub.client.updateWorkPackage(wp.id, { status_id: gateFix.sApproved.id });

      const wsMsg = await wsDel.waitForMessage((m) => JSON.stringify(m).includes(String(wp.id)), 10_000);
      expect(JSON.stringify(wsMsg)).toContain(String(wp.id));

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: delX.user.login, password: delX.password });
      await page.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await expect(page.locator('body')).toContainText(/Pending My Approval|待我審批/i);
      await expect(page.locator('body')).toContainText(wp.subject);
      await expect(page.getByTestId('notification-bell')).toBeVisible();

      await page.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`, {
        waitUntil: 'domcontentloaded',
      });
      await page.getByTestId('approval-approve-btn').click();

      // Step 2 is now pending for step2Approver; status remains locked until step 2 approves
      await expect
        .poll(
          async () =>
            (await step2Approver!.client.listPendingApprovals()).some(
              (p) => String(p.work_package_id) === String(wp.id),
            ),
          { timeout: 10_000 },
        )
        .toBe(true);
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(
        String(gateFix.sApproved.id),
      );

      await step2Approver.client.approveWorkPackage(wp.id, { comment: 'Final step approved' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(
        String(gateFix.sApproved.id),
      );

      const journalsText = JSON.stringify(await adminApi.listJournals(wp.id));
      expect(/Approved by .+ on behalf of .+/i.test(journalsText)).toBe(true);
      await switchLanguage(page, 'en');
      await page.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(page.getByTestId('wp-split-pane')).toContainText(
        /Approved by .+ on behalf of .+/i,
      );

      await switchLanguage(page, 'zh-HK');
      await expect(page.getByTestId('wp-split-pane')).toContainText(/由 .+ 代 .+ 批核/);
      await assertNoMissingI18nKeys(page);

      await page.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(page.getByTestId('wp-split-pane')).toBeVisible();
      await assertNoMissingI18nKeys(page);
    } finally {
      if (wsDel) await wsDel.close().catch(() => undefined);
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (delegationId !== null) await adminApi.deleteApprovalDelegation(delegationId).catch(() => undefined);
      if (sub) {
        await adminApi
          .upsertOrgMemberships([{ user_id: sub.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      for (const acc of [step2Approver, delX, supY, sub]) {
        if (acc) await adminApi.deleteUser(acc.user.id).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // 7. Status Gate Reject (Mandatory Reason) + Audit Journal + reject_to_status_id + Resubmit
  // =========================================================================
  test('7. Status Gate Reject requires mandatory reason, reverts to reject_to_status_id, writes audit journal, and supports resubmit to approval @tier3 @F13 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw7');
    const proj = await createTestProject({ name: `GateRejResub_${tag}` });

    let sub: ScopedAccount | null = null;
    let sup: ScopedAccount | null = null;
    let gateFix: GateFixture | null = null;
    let resubmitWfId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      sub = await createLocalAccount(adminApi, `p7sub_${tag}`);
      sup = await createLocalAccount(adminApi, `p7sup_${tag}`);
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      // Allow submitter to resubmit from Rejected back to Open (or Approved via Open)
      const wfResubmit = await adminApi.createWorkflow({
        type_id: gateFix.type.id,
        role_id: gateFix.submitterRole.id,
        old_status_id: gateFix.sRejected.id,
        new_status_id: gateFix.sOpen.id,
      });
      resubmitWfId = wfResubmit.id;

      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: sup.user.id },
      ]);
      for (const acc of [sub, sup]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `RejResubWP_${tag}`,
      });
      wpId = wp.id;

      await sub.client.updateWorkPackage(wp.id, { status_id: gateFix.sApproved.id });

      // API reject with empty reason must fail 422
      const emptyRej = await sup.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/reject`,
        { body: { reason: '   ' } },
      );
      expect([400, 422]).toContain(emptyRej.status);

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: sup.user.login, password: sup.password });
      await page.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`, {
        waitUntil: 'domcontentloaded',
      });

      await expect(page.getByTestId('approval-reject-btn')).toBeDisabled();
      const reasonText = `Missing test evidence ${tag}`;
      await page.getByTestId('approval-reason-input').fill(reasonText);
      await expect(page.getByTestId('approval-reject-btn')).toBeEnabled();
      await page.getByTestId('approval-reject-btn').click();

      const rejectedStatusId = String(gateFix.sRejected.id);
      await expect
        .poll(async () => String((await adminApi.getWorkPackage(wp.id)).status_id), {
          timeout: 10_000,
        })
        .toBe(rejectedStatusId);

      const journalsAfterReject = await adminApi.listJournals(wp.id);
      expect(JSON.stringify(journalsAfterReject)).toContain(reasonText);

      // Submitter updates WP, transitions Rejected -> Open -> Approved (resubmit), Supervisor approves
      await sub.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sOpen.id,
        description: 'Added QA evidence',
      });
      await sub.client.updateWorkPackage(wp.id, { status_id: gateFix.sApproved.id });
      await sup.client.approveWorkPackage(wp.id, { comment: 'Resubmission accepted' });

      const finalWp = await adminApi.getWorkPackage(wp.id);
      expect(String(finalWp.status_id)).toBe(String(gateFix.sApproved.id));
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (resubmitWfId !== null) await adminApi.deleteWorkflow(resubmitWfId).catch(() => undefined);
      if (sub) {
        await adminApi
          .upsertOrgMemberships([{ user_id: sub.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (sup) await adminApi.deleteUser(sup.user.id).catch(() => undefined);
      if (sub) await adminApi.deleteUser(sub.user.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 8. ltree Nested Subprojects + Inherited/Scoped Custom Fields + Saved Query
  // =========================================================================
  test('8. ltree nested subprojects + dynamic JSONB Custom Fields (custom_field_id) + Saved Query filter/sort/sums & pagination @tier3 @F02 @F11 @F13 @F14 @F26', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw8');
    let cfScopedId: IdParam | null = null;
    let cfIntId: IdParam | null = null;
    let qId: IdParam | null = null;

    try {
      const root = await createTestProject({ name: `RootLtree_${tag}` });
      const child = await createTestProject({ name: `ChildLtree_${tag}`, parent_id: root.id });
      const grand = await createTestProject({ name: `GrandLtree_${tag}`, parent_id: child.id });

      const cfScoped = await adminApi.createCustomField({
        name: `Region_${tag}`,
        field_format: 'list',
        is_for_all: true,
        options: [{ value: 'HK', position: 1 }, { value: 'SG', position: 2 }],
      });
      cfScopedId = cfScoped.id;

      const cfInt = await adminApi.createCustomField({
        name: `Weight_${tag}`,
        field_format: 'int',
        is_for_all: true,
      });
      cfIntId = cfInt.id;

      const kReg = String(cfScoped.field_key ?? `cf_${cfScoped.id}`);
      const kW = String(cfInt.field_key ?? `cf_${cfInt.id}`);
      const cfScopedFilterField = `custom_field_${cfScoped.id}`;

      const wpRoot = await createTestWp({
        project_id: root.id,
        subject: `RootHK_${tag}`,
        estimated_hours: 11,
        custom_data: { [kReg]: 'HK', [kW]: 10 },
      });
      const wpGrand = await createTestWp({
        project_id: grand.id,
        subject: `GrandHK_${tag}`,
        estimated_hours: 23,
        custom_data: { [kReg]: 'HK', [kW]: 20 },
      });
      const wpOther = await createTestWp({
        project_id: child.id,
        subject: `ChildSG_${tag}`,
        estimated_hours: 99,
        custom_data: { [kReg]: 'SG', [kW]: 5 },
      });

      const raw = await adminApi.listWorkPackagesRaw({
        project_id: root.id,
        include_subprojects: true,
        filters: [{ field: cfScopedFilterField, operator: '=', values: ['HK'] }],
        sort_by: 'estimated_hours:desc',
        show_sums: true,
      });
      const items = unwrapList<JsonObject>(raw as { items?: JsonObject[] });
      const ids = items.map((w) => String(w.id));
      expect(ids).toEqual([String(wpGrand.id), String(wpRoot.id)]);
      expect(ids).not.toContain(String(wpOther.id));
      expect(JSON.stringify(raw)).toContain('34');

      // Paginated limit=2 + keyset cursor across ltree subprojects (@F26)
      const page1 = await adminApi.listWorkPackagesRaw({
        project_id: root.id,
        include_subprojects: true,
        sort_by: 'id:asc',
        limit: 2,
      });
      const p1Items = unwrapList<JsonObject>(page1 as { items?: JsonObject[] });
      expect(p1Items.length).toBe(2);
      expect(page1['has_more']).toBe(true);
      expect(typeof page1['next_cursor']).toBe('string');

      const page2 = await adminApi.listWorkPackagesRaw({
        project_id: root.id,
        include_subprojects: true,
        sort_by: 'id:asc',
        limit: 2,
        cursor: String(page1['next_cursor']),
      });
      const p2Items = unwrapList<JsonObject>(page2 as { items?: JsonObject[] });
      expect(p2Items.length).toBe(1);
      const pagedIds = [...p1Items, ...p2Items].map((w) => String(w.id));
      expect(new Set(pagedIds).size).toBe(3);
      expect(pagedIds).toContain(String(wpRoot.id));
      expect(pagedIds).toContain(String(wpGrand.id));
      expect(pagedIds).toContain(String(wpOther.id));

      const saved = await adminApi.createQuery({
        name: `LtreeCFQuery_${tag}`,
        project_id: root.id,
        is_public: true,
        filters: [{ field: cfScopedFilterField, operator: '=', values: ['HK'] }],
        sort_by: 'estimated_hours:desc',
        display_sums: true,
      });
      qId = saved.id;

      await authPage.goto(`/projects/${root.identifier}/work-packages?query_id=${saved.id}`, {
        waitUntil: 'domcontentloaded',
      });
      const table = authPage.getByTestId('wp-tree-table');
      await expect(table).toBeVisible();
      await expect(table).toContainText(wpRoot.subject);
      await expect(table).toContainText(wpGrand.subject);
      await expect(table).not.toContainText(wpOther.subject);
    } finally {
      if (qId !== null) await adminApi.deleteQuery(qId).catch(() => undefined);
      if (cfIntId !== null) await adminApi.deleteCustomField(cfIntId).catch(() => undefined);
      if (cfScopedId !== null) await adminApi.deleteCustomField(cfScopedId).catch(() => undefined);
    }
  });

  // =========================================================================
  // 9. WP Parent-Child + Internal Comments Visibility + Watchers + Attachments SHA-256
  // =========================================================================
  test('9. WP parent-child + Internal Comments visibility + Watchers WS + Attachments SHA-256 @tier3 @F12 @F13', async ({
    adminApi,
    browser,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw9');
    const proj = await createTestProject({ name: `WpEnt_${tag}` });

    let privWatcher: ScopedAccount | null = null;
    let pubWatcher: ScopedAccount | null = null;
    let privRoleId: IdParam | null = null;
    let pubRoleId: IdParam | null = null;
    let wsPriv: NotificationWsSession | null = null;
    let attId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const parent = await createTestWp({ project_id: proj.id, subject: `ParentEnt_${tag}` });
      const child = await createTestWp({
        project_id: proj.id,
        parent_id: parent.id,
        subject: `ChildEnt_${tag}`,
      });

      privWatcher = await createLocalAccount(adminApi, `p9priv_${tag}`);
      pubWatcher = await createLocalAccount(adminApi, `p9pub_${tag}`);

      const privRole = await adminApi.createRole({
        name: `PrivWatch_${tag}`,
        permissions: [
          'view_project',
          'view_work_packages',
          'view_internal_comments',
          'add_internal_comments',
        ],
      });
      privRoleId = privRole.id;

      const pubRole = await adminApi.createRole({
        name: `PubWatch_${tag}`,
        permissions: ['view_project', 'view_work_packages', 'add_work_package_notes'],
      });
      pubRoleId = pubRole.id;

      await adminApi.createProjectMembership(proj.id, {
        user_id: privWatcher.user.id,
        role_ids: [privRole.id],
      });
      await adminApi.createProjectMembership(proj.id, {
        user_id: pubWatcher.user.id,
        role_ids: [pubRole.id],
      });

      await adminApi.addWatcher(child.id, privWatcher.user.id);
      await adminApi.addWatcher(child.id, pubWatcher.user.id);

      wsPriv = await privWatcher.client.connectNotificationsWs({
        token: privWatcher.client.getBearerToken() ?? undefined,
        queryTokenParam: 'token',
      });

      const payload = Buffer.from(`OpenHelm Binary Payload ${tag} 香港\n`, 'utf8');
      const expectedSha = sha256Buffer(payload);
      const att = await adminApi.uploadAttachment(child.id, {
        filename: `artifact-${tag}.txt`,
        content: payload,
        contentType: 'text/plain',
      });
      attId = att.id;

      const dl = await adminApi.downloadAttachment(att.id);
      expect(dl.status).toBe(200);
      expect(sha256Buffer(dl.buffer)).toBe(expectedSha);

      await privWatcher.client.createJournal(child.id, {
        notes: `InternalOnly_${tag}`,
        is_internal: true,
      });
      await adminApi.createJournal(child.id, {
        notes: `PublicVisible_${tag}`,
        is_internal: false,
      });

      const wsMsg = await wsPriv.waitForMessage((m) => JSON.stringify(m).includes(String(child.id)), 10_000);
      expect(JSON.stringify(wsMsg)).toContain(String(child.id));

      // Unprivileged watcher cannot read internal comments or post them
      const pubJournals = await pubWatcher.client.listJournals(child.id);
      expect(pubJournals.some((j) => j.notes === `PublicVisible_${tag}`)).toBe(true);
      expect(pubJournals.some((j) => j.notes === `InternalOnly_${tag}`)).toBe(false);

      const postDenied = await pubWatcher.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${child.id}/journals`,
        { body: { notes: 'Forbidden internal', is_internal: true } },
      );
      expect(postDenied.status).toBe(403);

      // UI verification for unprivileged watcher vs attachment presence
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: pubWatcher.user.login, password: pubWatcher.password });
      await page.goto(`/projects/${proj.identifier}/work-packages/details/${child.id}/activity`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(page.getByTestId('wp-split-pane')).toContainText(`PublicVisible_${tag}`);
      await expect(page.getByTestId('wp-split-pane')).not.toContainText(`InternalOnly_${tag}`);

      await page.goto(`/projects/${proj.identifier}/work-packages/details/${child.id}/files`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(page.getByTestId('wp-split-pane')).toContainText(`artifact-${tag}.txt`);
    } finally {
      if (wsPriv) await wsPriv.close().catch(() => undefined);
      if (ctx) await ctx.close().catch(() => undefined);
      if (attId !== null) {
        // Project cleanup will cascade, no separate WP id needed
      }
      if (privRoleId !== null) await adminApi.deleteRole(privRoleId).catch(() => undefined);
      if (pubRoleId !== null) await adminApi.deleteRole(pubRoleId).catch(() => undefined);
      if (pubWatcher) await adminApi.deleteUser(pubWatcher.user.id).catch(() => undefined);
      if (privWatcher) await adminApi.deleteUser(privWatcher.user.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 10. Custom Actions + Status Gate Lock Enforcement + Journal Audit
  // =========================================================================
  test('10. Custom Actions honor Status Gate lock enforcement and record immutable Journal audit @tier3 @F13 @F15 @F16', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw10');
    const proj = await createTestProject({ name: `CaGate_${tag}` });

    let sub: ScopedAccount | null = null;
    let sup: ScopedAccount | null = null;
    let gateFix: GateFixture | null = null;
    let sProgressId: IdParam | null = null;
    let wfProgId: IdParam | null = null;
    let caGateId: IdParam | null = null;
    let caSafeId: IdParam | null = null;
    let wpId: IdParam | null = null;

    try {
      sub = await createLocalAccount(adminApi, `p10sub_${tag}`);
      sup = await createLocalAccount(adminApi, `p10sup_${tag}`);
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);
      const sProgress = await adminApi.createStatus({ name: `PwProg_${tag}`, is_closed: false });
      sProgressId = sProgress.id;

      const wfProg = await adminApi.createWorkflow({
        type_id: gateFix.type.id,
        role_id: gateFix.submitterRole.id,
        old_status_id: gateFix.sOpen.id,
        new_status_id: sProgress.id,
      });
      wfProgId = wfProg.id;

      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: sup.user.id },
      ]);
      for (const acc of [sub, sup]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const caSafe = await adminApi.createCustomAction({
        name: `SafeProg_${tag}`,
        description: 'Move to In Progress with audit comment',
        conditions: { project_ids: [proj.id] },
        actions: { status_id: sProgress.id, comment: `SafeCA_${tag}` },
      });
      caSafeId = caSafe.id;

      const caGated = await adminApi.createCustomAction({
        name: `GatedApprove_${tag}`,
        description: 'Attempt gated transition',
        conditions: { project_ids: [proj.id] },
        actions: { status_id: gateFix.sApproved.id, comment: `GatedCA_${tag}` },
      });
      caGateId = caGated.id;

      const wp = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `CaGateWP_${tag}`,
      });
      wpId = wp.id;

      // Executing gated Custom Action MUST NOT bypass Status Gate lock
      const gateExecRes = await sub.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/custom-actions/${caGated.id}/execute`,
      );
      expect([200, 403, 409, 422]).toContain(gateExecRes.status);
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(
        String(gateFix.sApproved.id),
      );

      // Reset to fresh WP for non-gated Custom Action UI execution + Journal audit
      const wp2 = await adminApi.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `CaSafeWP_${tag}`,
      });
      try {
        await authPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp2.id}/overview`, {
          waitUntil: 'domcontentloaded',
        });
        const btn = authPage
          .getByTestId('wp-split-pane')
          .locator(`[data-testid="custom-action-${caSafe.id}"], button`)
          .filter({ hasText: caSafe.name })
          .first();
        await expect(btn).toBeVisible();
        await Promise.all([
          authPage.waitForResponse(
            (r) => r.request().method() === 'POST' && r.url().includes(`/custom-actions/${caSafe.id}/execute`),
            { timeout: 10_000 },
          ),
          btn.click(),
        ]);

        await expect
          .poll(async () => String((await adminApi.getWorkPackage(wp2.id)).status_id), {
            timeout: 10_000,
          })
          .toBe(String(sProgress.id));

        const journals = await adminApi.listJournals(wp2.id);
        expect(JSON.stringify(journals)).toContain(`SafeCA_${tag}`);
      } finally {
        await adminApi.deleteWorkPackage(wp2.id).catch(() => undefined);
      }
    } finally {
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (caGateId !== null) await adminApi.deleteCustomAction(caGateId).catch(() => undefined);
      if (caSafeId !== null) await adminApi.deleteCustomAction(caSafeId).catch(() => undefined);
      if (wfProgId !== null) await adminApi.deleteWorkflow(wfProgId).catch(() => undefined);
      if (sProgressId !== null) await adminApi.deleteStatus(sProgressId).catch(() => undefined);
      if (sub) {
        await adminApi
          .upsertOrgMemberships([{ user_id: sub.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (sup) await adminApi.deleteUser(sup.user.id).catch(() => undefined);
      if (sub) await adminApi.deleteUser(sub.user.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 11. Bulk Edit (edit/move) + RBAC Permission Boundary + Saved Query Refresh
  // =========================================================================
  test('11. Bulk edit/move respects RBAC project boundary and refreshes Saved Query results @tier3 @F11 @F14 @F15', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw11');
    const srcProj = await createTestProject({ name: `BulkSrc_${tag}`, public: false });
    const dstProj = await createTestProject({ name: `BulkDst_${tag}`, public: false });

    let editor: ScopedAccount | null = null;
    let roleId: IdParam | null = null;
    let targetStatusId: IdParam | null = null;
    let qSrcId: IdParam | null = null;
    let qDstId: IdParam | null = null;
    const wpIds: IdParam[] = [];

    try {
      const targetStatus = await adminApi.createStatus({ name: `BulkDone_${tag}`, is_closed: false });
      targetStatusId = targetStatus.id;

      editor = await createLocalAccount(adminApi, `p11ed_${tag}`);
      const role = await adminApi.createRole({
        name: `BulkEdRole_${tag}`,
        permissions: ['view_project', 'view_work_packages', 'edit_work_packages'],
      });
      roleId = role.id;
      await adminApi.createProjectMembership(srcProj.id, {
        user_id: editor.user.id,
        role_ids: [role.id],
      });

      const w1 = await createTestWp({ project_id: srcProj.id, subject: `BulkOne_${tag}` });
      const w2 = await createTestWp({ project_id: srcProj.id, subject: `BulkTwo_${tag}` });
      wpIds.push(w1.id, w2.id);

      const qSrc = await adminApi.createQuery({
        name: `SrcQuery_${tag}`,
        project_id: srcProj.id,
        is_public: true,
        filters: [{ field: 'status_id', operator: '=', values: [targetStatus.id] }],
      });
      qSrcId = qSrc.id;

      const qDst = await adminApi.createQuery({
        name: `DstQuery_${tag}`,
        project_id: dstProj.id,
        is_public: true,
      });
      qDstId = qDst.id;

      // UI bulk edit in srcProj
      await authPage.goto(`/projects/${srcProj.identifier}/work-packages`, {
        waitUntil: 'domcontentloaded',
      });
      const table = authPage.getByTestId('wp-tree-table');
      await expect(table).toContainText(w1.subject);

      await table
        .locator(`tr:has-text("${w1.subject}") input[type="checkbox"], [role="row"]:has-text("${w1.subject}") input[type="checkbox"]`)
        .first()
        .click();
      await table
        .locator(`tr:has-text("${w2.subject}") input[type="checkbox"], [role="row"]:has-text("${w2.subject}") input[type="checkbox"]`)
        .first()
        .click();

      await authPage.getByTestId('bulk-edit-btn').click();
      await authPage.getByTestId('bulk-status-select').selectOption({ label: targetStatus.name });
      await Promise.all([
        authPage.waitForResponse(
          (r) => r.request().method() === 'POST' && r.url().includes('/api/v1/work-packages/bulk'),
          { timeout: 10_000 },
        ),
        authPage.getByTestId('bulk-apply-btn').click(),
      ]);

      // Saved query on srcProj now lists both edited WPs
      await authPage.goto(`/projects/${srcProj.identifier}/work-packages?query_id=${qSrc.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.getByTestId('wp-tree-table')).toContainText(w1.subject);
      await expect(authPage.getByTestId('wp-tree-table')).toContainText(w2.subject);

      // Editor without dstProj membership CANNOT bulk-move to dstProj
      const deniedMove = await editor.client.rawRequest('POST', '/api/v1/work-packages/bulk', {
        body: {
          action: 'move',
          work_package_ids: [w1.id, w2.id],
          target_project_id: dstProj.id,
        },
      });
      expect([403, 404]).toContain(deniedMove.status);

      // Admin bulk-moves to dstProj -> Saved Query in dstProj refreshes with moved WPs
      await adminApi.bulkWorkPackages({
        action: 'move',
        work_package_ids: [w1.id, w2.id],
        target_project_id: dstProj.id,
      });

      await authPage.goto(`/projects/${dstProj.identifier}/work-packages?query_id=${qDst.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.getByTestId('wp-tree-table')).toContainText(w1.subject);
      await expect(authPage.getByTestId('wp-tree-table')).toContainText(w2.subject);
    } finally {
      for (const id of wpIds) await adminApi.deleteWorkPackage(id).catch(() => undefined);
      if (qDstId !== null) await adminApi.deleteQuery(qDstId).catch(() => undefined);
      if (qSrcId !== null) await adminApi.deleteQuery(qSrcId).catch(() => undefined);
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (editor) await adminApi.deleteUser(editor.user.id).catch(() => undefined);
      if (targetStatusId !== null) await adminApi.deleteStatus(targetStatusId).catch(() => undefined);
    }
  });

  // =========================================================================
  // 12. Out-of-Scope Routes/API + Project Module Toggles + Shell Nav (zh-HK/en)
  // =========================================================================
  test('12. Project module toggles (PUT /modules) + zero out-of-scope routes/API + bilingual shell navigation @tier3 @F03 @F10 @F11 @OOS', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw12');
    const proj = await createTestProject({
      name: `ShellMod_${tag}`,
      modules: ['work_package_tracking', 'wiki', 'gantt'],
    });

    // Disable wiki & gantt via PUT /modules
    await adminApi.updateProjectModules(proj.id, ['work_package_tracking']);
    const modsAfterDisable = await adminApi.getProjectModules(proj.id);
    const enabledAfterDisable = Array.isArray(modsAfterDisable)
      ? modsAfterDisable
      : (modsAfterDisable as { enabled_modules: string[] }).enabled_modules;
    expect(enabledAfterDisable).not.toContain('wiki');
    expect(enabledAfterDisable).not.toContain('gantt');
    expect(enabledAfterDisable).toContain('work_package_tracking');

    await authPage.goto(`/projects/${proj.identifier}/wiki`, { waitUntil: 'domcontentloaded' });
    await expect(authPage.getByTestId('module-disabled-state')).toBeVisible();

    // Re-enable wiki and verify bilingual sidebar contains Wiki & zero OOS items
    await adminApi.updateProjectModules(proj.id, ['work_package_tracking', 'wiki']);

    for (const locale of ['zh-HK', 'en'] as const) {
      await authPage.goto(`/projects/${proj.identifier}/wiki`, { waitUntil: 'domcontentloaded' });
      await switchLanguage(authPage, locale);
      await assertNoMissingI18nKeys(authPage);

      const navText = (await authPage.locator('nav, aside').allInnerTexts()).join(' ');
      expect(navText).not.toMatch(/\b(Meetings|News|Forums|Documents|Budgets|Storages|Repositories|GitHub|GitLab|BIM|SVN)\b/i);
      expect(navText).not.toMatch(/(會議|新聞|論壇|文件模組|預算|雲端儲存|版本庫)/);
      expect(navText).toMatch(locale === 'zh-HK' ? /維基|Wiki/i : /Wiki/i);
    }

    // Verify excluded API endpoints always 404 even with valid project id
    for (const oosSeg of ['meetings', 'news', 'forums', 'documents', 'budgets', 'storages', 'bim']) {
      const res = await adminApi.rawRequest('GET', `/api/v1/projects/${proj.id}/${oosSeg}`);
      expect(res.status).toBe(404);
    }
  });

  // =========================================================================
  // 13. SAML 2.0 SSO + org_memberships + WP Creation & #id Search (pg_trgm)
  // =========================================================================
  test('13. SAML 2.0 SSO roundtrip preserves org_memberships and enables WP creation + #id & pg_trgm search @tier3 @F02 @F08 @F09 @F12', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw13');
    const slug = uniqueIdentifier('saml');
    const proj = await createTestProject({ name: `SamlWp_${tag}` });

    let providerId: IdParam | null = null;
    let sup: ScopedAccount | null = null;
    let roleId: IdParam | null = null;
    let aliceId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;
    let ctx2: BrowserContext | null = null;

    try {
      const provider = await createTempSamlProvider(adminApi, slug);
      providerId = provider.id;

      sup = await createLocalAccount(adminApi, `samlsup_${tag}`);
      const role = await adminApi.createRole({
        name: `SamlWpRole_${tag}`,
        permissions: ['view_project', 'view_work_packages', 'add_work_packages', 'edit_work_packages'],
      });
      roleId = role.id;

      // Authenticate saml_alice via live mock-saml (:8082) in browser
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      const samlToken = await driveSamlUiLogin(page, provider.slug, 'saml_alice');
      await ctx.close();
      ctx = null;

      const aliceClient = new OpenHelmApiClient({ bearerToken: samlToken });
      const aliceMe = await aliceClient.me();
      aliceId = aliceMe.id;
      expect(Boolean(aliceMe.admin ?? aliceMe.is_admin)).toBe(false);

      // Attach local org_memberships + project role; verify re-login never overwrites
      await adminApi.upsertOrgMemberships([
        { user_id: aliceMe.id, department: 'Security', supervisor_user_id: sup.user.id },
      ]);
      await adminApi.createProjectMembership(proj.id, {
        user_id: aliceMe.id,
        role_ids: [role.id],
      });

      // Second SAML SSO roundtrip after local org/role setup -> must not overwrite local org_memberships or project roles
      ctx2 = await browser.newContext();
      const page2 = await ctx2.newPage();
      const samlToken2 = await driveSamlUiLogin(page2, provider.slug, 'saml_alice');
      await ctx2.close();
      ctx2 = null;

      const aliceClient2 = new OpenHelmApiClient({ bearerToken: samlToken2 });
      expect(String((await aliceClient2.me()).id)).toBe(String(aliceMe.id));

      // Create WP as re-authenticated SAML user & verify #id + pg_trgm search (proving project role remained intact)
      const trgmToken = tag.replace(/[^a-zA-Z0-9]/g, '');
      const createdWp = await aliceClient2.createWorkPackage({
        project_id: proj.id,
        subject: `SamlBeacon-${trgmToken}-Target`,
        description: `Telemetry-${trgmToken}-SAML`,
      });
      wpId = createdWp.id;

      const byId = await aliceClient2.listWorkPackages({
        project_id: proj.id,
        filters: [{ field: 'id', operator: '=', values: [String(createdWp.id)] }],
      });
      expect(byId.map((w) => String(w.id))).toEqual([String(createdWp.id)]);

      const byTrgm = await aliceClient2.listWorkPackages({
        project_id: proj.id,
        filters: [{ field: 'subject', operator: '~', values: [trgmToken] }],
      });
      expect(byTrgm.some((w) => String(w.id) === String(createdWp.id))).toBe(true);

      // Re-verify org_memberships and role membership stayed intact
      const orgMem = (await adminApi.listOrgMemberships()).find(
        (m) => String(m.user_id) === String(aliceMe.id),
      );
      expect(orgMem?.department).toBe('Security');
      expect(String(orgMem?.supervisor_user_id)).toBe(String(sup.user.id));

      // Verify non-default role exists cleanly
      expect(await findRoleId(adminApi, role.name)).toBe(role.id);
    } finally {
      if (ctx2) await ctx2.close().catch(() => undefined);
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (aliceId !== null) {
        await adminApi
          .upsertOrgMemberships([{ user_id: aliceId, department: null, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (sup) await adminApi.deleteUser(sup.user.id).catch(() => undefined);
      if (providerId !== null) await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
    }
  });
});
