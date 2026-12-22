import type { BrowserContext } from '@playwright/test';
import {
  type AdminUserDto,
  type AuthProviderDto,
  type IdParam,
  type JsonObject,
  OpenHelmApiClient,
} from '../../helpers/api';
import {
  createPatViaApi,
  generateTotpCode,
  loginViaApi,
  loginViaLdapApi,
  loginViaLdapUi,
  loginViaOidcUi,
  loginViaUi,
  uniqueIdentifier,
} from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys } from '../../helpers/i18n';
import { PgHelper } from '../../helpers/migrator';

const LEGACY_BCRYPT_PASSWORD = 'LegacyBcrypt123!';
// Generated via `htpasswd -nbBC 10 "" "LegacyBcrypt123!"` on host and verified
const VERIFIED_BCRYPT_2B_HASH =
  '$2b$10$6FOrsQhmiZnGswf8L01vKO6.DbCnFO.85CPAFCVZLW8yGTjrDV01u';
const VERIFIED_BCRYPT_2A_HASH =
  '$2a$10$6FOrsQhmiZnGswf8L01vKO6.DbCnFO.85CPAFCVZLW8yGTjrDV01u';

function getDatabaseUrl(): string {
  return (
    process.env.OPENHELM_DATABASE_URL ||
    process.env.DATABASE_URL ||
    'postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm'
  );
}

function getMockOidcIssuerUrl(): string {
  return process.env.MOCK_OIDC_URL || 'http://localhost:8081/default';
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

async function createTempOidcProvider(
  adminApi: OpenHelmApiClient,
  slug: string,
  enabled = true,
): Promise<AuthProviderDto> {
  const issuer = getMockOidcIssuerUrl().replace(/\/+$/, '');
  return adminApi.createAuthProvider({
    display_name: `OIDC ${slug}`,
    slug,
    provider_type: 'oidc',
    enabled,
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
  enabled = true,
): Promise<AuthProviderDto> {
  const { host, port } = getMockLdapHostPort();
  return adminApi.createAuthProvider({
    display_name: `LDAP ${slug}`,
    slug,
    provider_type: 'ldap',
    enabled,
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

async function findRoleByName(
  adminApi: OpenHelmApiClient,
  targetName: string,
): Promise<IdParam> {
  const roles = await adminApi.listRoles();
  const found =
    roles.find((r) => r.name.toLowerCase() === targetName.toLowerCase()) ?? roles[0];
  if (!found) {
    throw new Error(`No roles found in OpenHelm when searching for '${targetName}'`);
  }
  return found.id;
}

test.describe('F05–F07: Local Auth (Bcrypt + Argon2), 2FA/PAT & Enterprise OIDC/LDAP', () => {
  // =========================================================================
  // F05 — Local Auth (bcrypt + Argon2) (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('New local user created via admin API logs in via UI and /api/v1/auth/me matches user @tier1 @F05', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    const login = `f05_u_${uniqueId('u')}`;
    const password = 'ArgonPass123!';
    let userId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        first_name: 'Argon',
        last_name: 'Tester',
        active: true,
      });
      userId = user.id;

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login, password });
      await expect(page.getByTestId('user-menu')).toBeVisible();

      const client = new OpenHelmApiClient();
      const loginRes = await loginViaApi(client, { login, password });
      expect(loginRes.token !== null || Object.keys(loginRes.cookies).length > 0).toBe(true);

      const me = await client.me();
      expect(me.login).toBe(login);
      expect(me.active).not.toBe(false);
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('New local user password is stored as Argon2id ($argon2id$) hash in user_credentials @tier1 @F05', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f05_ag_${uniqueId('u')}`;
    const password = 'ArgonOnlyPass123!';
    let userId: IdParam | null = null;
    const pg = new PgHelper(getDatabaseUrl());

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      await pg.connect();
      const res = await pg.query<{ algorithm: string; password_hash: string }>(
        'SELECT algorithm, password_hash FROM user_credentials WHERE user_id = $1',
        [Number(user.id)],
      );
      const row = res.rows[0];
      expect(row).toBeDefined();
      if (!row) return;

      expect(row.algorithm).toBe('argon2id');
      expect(row.password_hash.startsWith('$argon2id$')).toBe(true);
      expect(row.password_hash).not.toContain(password);
    } finally {
      await pg.close().catch(() => undefined);
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Legacy OpenProject $2b$/$2a$ bcrypt hash user logs in directly via API and UI without password reset @tier1 @F05', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    const login2b = `f05_b2b_${uniqueId('u')}`;
    const login2a = `f05_b2a_${uniqueId('u')}`;
    let user2bId: IdParam | null = null;
    let user2aId: IdParam | null = null;
    const pg = new PgHelper(getDatabaseUrl());
    let ctx: BrowserContext | null = null;

    try {
      const user2b = await adminApi.createUser({
        login: login2b,
        email: `${login2b}@openhelm.local`,
        password: 'TempInitialPassword99!',
        active: true,
      });
      user2bId = user2b.id;

      const user2a = await adminApi.createUser({
        login: login2a,
        email: `${login2a}@openhelm.local`,
        password: 'TempInitialPassword99!',
        active: true,
      });
      user2aId = user2a.id;

      await pg.connect();
      ctx = await browser.newContext();

      await pg.query(
        `UPDATE user_credentials SET algorithm = 'bcrypt', password_hash = $1 WHERE user_id = $2`,
        [VERIFIED_BCRYPT_2B_HASH, Number(user2b.id)],
      );
      await pg.query(
        `UPDATE user_credentials SET algorithm = 'bcrypt', password_hash = $1 WHERE user_id = $2`,
        [VERIFIED_BCRYPT_2A_HASH, Number(user2a.id)],
      );

      const client2b = new OpenHelmApiClient();
      const res2b = await loginViaApi(client2b, {
        login: login2b,
        password: LEGACY_BCRYPT_PASSWORD,
      });
      expect(res2b.token !== null || Object.keys(res2b.cookies).length > 0).toBe(true);
      expect((await client2b.me()).login).toBe(login2b);

      const client2a = new OpenHelmApiClient();
      const res2a = await loginViaApi(client2a, {
        login: login2a,
        password: LEGACY_BCRYPT_PASSWORD,
      });
      expect(res2a.token !== null || Object.keys(res2a.cookies).length > 0).toBe(true);
      expect((await client2a.me()).login).toBe(login2a);

      const page = await ctx.newPage();
      await loginViaUi(page, {
        login: login2b,
        password: LEGACY_BCRYPT_PASSWORD,
      });
      await expect(page.getByTestId('user-menu')).toBeVisible();
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      await pg.close().catch(() => undefined);
      if (user2aId !== null) {
        await adminApi.deleteUser(user2aId).catch(() => undefined);
      }
      if (user2bId !== null) {
        await adminApi.deleteUser(user2bId).catch(() => undefined);
      }
    }
  });

  test('GET /api/v1/auth/me works with both Bearer JWT token and browser/API session cookie @tier1 @F05', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f05_me_${uniqueId('u')}`;
    const password = 'SessionMePass123!';
    let createdId: IdParam | null = null;

    try {
      const created = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      createdId = created.id;

      const client = new OpenHelmApiClient();
      const res = await loginViaApi(client, { login, password });
      const me = await client.me();
      expect(Number(me.id)).toBe(Number(created.id));
      expect(me.login).toBe(login);
      expect(Number(me.org_id ?? 1)).toBe(1);

      if (res.token) {
        const bearerOnly = new OpenHelmApiClient({ bearerToken: res.token });
        const bearerMe = await bearerOnly.me();
        expect(Number(bearerMe.id)).toBe(Number(created.id));
      }
      if (Object.keys(res.cookies).length > 0) {
        const cookieOnly = new OpenHelmApiClient({ cookies: res.cookies });
        const cookieMe = await cookieOnly.me();
        expect(Number(cookieMe.id)).toBe(Number(created.id));
      }
    } finally {
      if (createdId !== null) {
        await adminApi.deleteUser(createdId).catch(() => undefined);
      }
    }
  });

  test('POST /api/v1/auth/logout and UI Sign Out revoke active session token @tier1 @F05', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    const login = `f05_out_${uniqueId('u')}`;
    const password = 'LogoutPass123!';
    let userId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      ctx = await browser.newContext();
      const client = new OpenHelmApiClient();
      const loginRes = await loginViaApi(client, { login, password });
      const probe = new OpenHelmApiClient({
        ...(loginRes.token ? { bearerToken: loginRes.token } : {}),
        ...(Object.keys(loginRes.cookies).length > 0 ? { cookies: loginRes.cookies } : {}),
      });
      expect((await probe.me()).login).toBe(login);

      await client.logout();
      const afterLogout = await probe.rawRequest('GET', '/api/v1/auth/me');
      expect(afterLogout.status).toBe(401);

      // UI sign out verification
      const page = await ctx.newPage();
      await loginViaUi(page, { login, password });
      await page.getByTestId('user-menu').click();
      const logoutAction = page
        .locator(
          '[data-testid="logout-btn"], [role="menuitem"], button, a',
        )
        .filter({ hasText: /Log\s*out|Sign\s*out|登出/i })
        .first();
      await logoutAction.click();
      await page.waitForURL(/\/login/, { timeout: 15_000 });
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Updating user password re-hashes with Argon2id and invalidates old password @tier1 @F05', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f05_rot_${uniqueId('u')}`;
    const oldPass = 'OldPass123!';
    const newPass = 'NewArgonPass456!';
    let userId: IdParam | null = null;
    const pg = new PgHelper(getDatabaseUrl());

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password: oldPass,
        active: true,
      });
      userId = user.id;

      await pg.connect();
      await adminApi.updateUser(user.id, { password: newPass });

      const credRes = await pg.query<{ algorithm: string; password_hash: string }>(
        'SELECT algorithm, password_hash FROM user_credentials WHERE user_id = $1',
        [Number(user.id)],
      );
      expect(credRes.rows[0]?.algorithm).toBe('argon2id');
      expect(credRes.rows[0]?.password_hash.startsWith('$argon2id$')).toBe(true);

      const probeOld = new OpenHelmApiClient();
      const oldAttempt = await probeOld.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login, password: oldPass },
      });
      expect(oldAttempt.status).toBe(401);

      const probeNew = new OpenHelmApiClient();
      await loginViaApi(probeNew, { login, password: newPass });
      expect((await probeNew.me()).login).toBe(login);
    } finally {
      await pg.close().catch(() => undefined);
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Wrong password returns 401 via API and displays error without leaving /login in UI @tier2 @F05', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    const login = `f05_bad_${uniqueId('u')}`;
    let userId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password: 'RightPassword123!',
        active: true,
      });
      userId = user.id;

      ctx = await browser.newContext();
      const probe = new OpenHelmApiClient();
      const apiRes = await probe.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login, password: 'WrongPassword999!' },
      });
      expect(apiRes.status).toBe(401);

      const page = await ctx.newPage();
      await page.goto('/login', { waitUntil: 'domcontentloaded' });
      await page
        .locator(
          'input[name="login"], input[name="username"], input[formcontrolname="login"], input[data-testid="login-input"], input[type="text"]',
        )
        .first()
        .fill(login);
      await page
        .locator(
          'input[name="password"], input[formcontrolname="password"], input[data-testid="password-input"], input[type="password"]',
        )
        .first()
        .fill('WrongPassword999!');
      await page
        .locator('button[type="submit"], button[data-testid="login-submit"]')
        .first()
        .click();

      const alert = page
        .locator('[role="alert"], .p-message-error, [data-testid="login-error"], .error')
        .first();
      await expect(alert).toBeVisible();
      expect(page.url()).toContain('/login');
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Inactive (active: false) and locked (locked: true) users are denied login even with valid password @tier2 @F05', async ({
    adminApi,
    uniqueId,
  }) => {
    const password = 'ValidButBlocked123!';
    let inactiveUserId: IdParam | null = null;
    let lockedUserId: IdParam | null = null;
    const pg = new PgHelper(getDatabaseUrl());

    try {
      const inactiveUser = await adminApi.createUser({
        login: `f05_inact_${uniqueId('u')}`,
        email: `inact_${uniqueId('u')}@openhelm.local`,
        password,
        active: false,
      });
      inactiveUserId = inactiveUser.id;

      const lockedUser = await adminApi.createUser({
        login: `f05_lock_${uniqueId('u')}`,
        email: `lock_${uniqueId('u')}@openhelm.local`,
        password,
        active: true,
      });
      lockedUserId = lockedUser.id;

      await pg.connect();
      await pg.query(`UPDATE users SET status = 'locked' WHERE id = $1`, [Number(lockedUser.id)]);

      const probe = new OpenHelmApiClient();
      const resInactive = await probe.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login: inactiveUser.login, password },
      });
      expect([401, 403]).toContain(resInactive.status);

      const resLocked = await probe.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login: lockedUser.login, password },
      });
      expect([401, 403]).toContain(resLocked.status);
    } finally {
      await pg.close().catch(() => undefined);
      if (lockedUserId !== null) {
        await adminApi.deleteUser(lockedUserId).catch(() => undefined);
      }
      if (inactiveUserId !== null) {
        await adminApi.deleteUser(inactiveUserId).catch(() => undefined);
      }
    }
  });

  test('Nonexistent login returns uniform 401 without user enumeration or 500 @tier2 @F05', async ({
    api,
    uniqueId,
  }) => {
    const res = await api.rawRequest('POST', '/api/v1/auth/login', {
      skipAuth: true,
      body: { login: `ghost_${uniqueId('f05')}`, password: 'SomePassword123!' },
    });
    expect(res.status).toBe(401);
    const json = (res.json ?? {}) as JsonObject;
    expect(json.token).toBeUndefined();
    expect(json.access_token).toBeUndefined();
  });

  test('Empty and malformed login payloads return 400 or 422 @tier2 @F05', async ({ api }) => {
    const emptyRes = await api.rawRequest('POST', '/api/v1/auth/login', {
      skipAuth: true,
      body: { login: '', password: '' },
    });
    expect([400, 401, 422]).toContain(emptyRes.status);

    const missingPassRes = await api.rawRequest('POST', '/api/v1/auth/login', {
      skipAuth: true,
      body: { login: 'admin' },
    });
    expect([400, 422]).toContain(missingPassRes.status);

    const badJsonRes = await api.rawRequest('POST', '/api/v1/auth/login', {
      skipAuth: true,
      rawBody: '{bad',
      contentType: 'application/json',
    });
    expect([400, 422]).toContain(badJsonRes.status);
  });

  test('SQL injection strings in login and password fields are rejected cleanly with 401 @tier2 @F05', async ({
    api,
  }) => {
    const sqli1 = await api.rawRequest('POST', '/api/v1/auth/login', {
      skipAuth: true,
      body: { login: "admin' OR '1'='1", password: "' OR '1'='1" },
    });
    expect([400, 401]).toContain(sqli1.status);

    const sqli2 = await api.rawRequest('POST', '/api/v1/auth/login', {
      skipAuth: true,
      body: { login: "admin'; DROP TABLE users;--", password: 'x' },
    });
    expect([400, 401]).toContain(sqli2.status);

    const pg = new PgHelper(getDatabaseUrl());
    try {
      await pg.connect();
      expect(await pg.tableExists('users')).toBe(true);
    } finally {
      await pg.close().catch(() => undefined);
    }
  });

  test('Oversized credentials (10KB login / 64KB password) and tampered Bearer JWT return 400/401/413/422 @tier2 @F05', async ({
    api,
  }) => {
    const oversized = await api.rawRequest('POST', '/api/v1/auth/login', {
      skipAuth: true,
      body: { login: 'a'.repeat(10_000), password: 'p'.repeat(65_536) },
    });
    expect([400, 401, 413, 422]).toContain(oversized.status);

    const tampered = await api.rawRequest('GET', '/api/v1/auth/me', {
      skipAuth: true,
      headers: {
        Authorization: 'Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.tampered_signature',
      },
    });
    expect(tampered.status).toBe(401);
  });

  // =========================================================================
  // F06 — 2FA (TOTP) & Personal API Tokens (PAT) (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('TOTP setup returns Base32 secret/otpauth_uri and verify activates totp_enabled @tier1 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_totp_${uniqueId('u')}`;
    const password = 'TotpUserPass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login, password });

      const setup = await userClient.setupTotp();
      const totpSecret = setup.secret_base32 || setup.secret;
      expect(totpSecret.length).toBeGreaterThanOrEqual(16);
      const otpauthUrl = setup.otpauth_url ?? setup.otpauth_uri;
      if (otpauthUrl) {
        expect(otpauthUrl).toContain('otpauth://totp/');
      }

      const code = generateTotpCode(totpSecret);
      await userClient.verifyTotp({ code });

      const me = await userClient.me();
      expect(me.totp_enabled).toBe(true);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Enrolled TOTP user completes two-step API login challenge using generateTotpCode @tier1 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_api2fa_${uniqueId('u')}`;
    const password = 'TotpApiPass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      const enrollClient = new OpenHelmApiClient();
      await loginViaApi(enrollClient, { login, password });
      const setup = await enrollClient.setupTotp();
      await enrollClient.verifyTotp({
        code: generateTotpCode(setup.secret, { timestampMs: Date.now() - 30_000 }),
      });

      const freshClient = new OpenHelmApiClient();
      const res = await loginViaApi(freshClient, {
        login,
        password,
        totpSecret: setup.secret,
      });
      expect(res.token !== null || Object.keys(res.cookies).length > 0).toBe(true);
      expect((await freshClient.me()).login).toBe(login);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Enrolled TOTP user completes UI login challenge via TOTP input prompt @tier1 @F06', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    const login = `f06_ui2fa_${uniqueId('u')}`;
    const password = 'TotpUiPass123!';
    let userId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      ctx = await browser.newContext();
      const enrollClient = new OpenHelmApiClient();
      await loginViaApi(enrollClient, { login, password });
      const setup = await enrollClient.setupTotp();
      await enrollClient.verifyTotp({
        code: generateTotpCode(setup.secret, { timestampMs: Date.now() - 30_000 }),
      });

      const page = await ctx.newPage();
      await loginViaUi(page, {
        login,
        password,
        totpSecret: setup.secret,
      });
      await expect(page.getByTestId('user-menu')).toBeVisible();
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('DELETE /api/v1/auth/totp disables 2FA so password-only login succeeds again @tier1 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_dis2fa_${uniqueId('u')}`;
    const password = 'TotpDisablePass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      const client = new OpenHelmApiClient();
      await loginViaApi(client, { login, password });
      const setup = await client.setupTotp();
      await client.verifyTotp({ code: generateTotpCode(setup.secret) });

      await client.disableTotp({ current_password: password });
      expect((await client.me()).totp_enabled).toBe(false);

      const fresh = new OpenHelmApiClient();
      await loginViaApi(fresh, { login, password });
      expect((await fresh.me()).login).toBe(login);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('PAT lifecycle: create returns secret token, list omits raw secret, Bearer token authenticates API @tier1 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_pat_${uniqueId('u')}`;
    const password = 'PatUserPass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login, password });

      const patName = `pat-${uniqueId('tok')}`;
      const pat = await createPatViaApi(userClient, {
        name: patName,
        scopes: ['api'],
      });
      expect(pat.token.length).toBeGreaterThan(10);

      const listed = await userClient.listTokens();
      const entry = listed.find((t) => String(t.id) === String(pat.id));
      expect(entry).toBeDefined();
      expect(entry?.name).toBe(patName);
      expect(entry?.token).not.toBe(pat.token);

      const patClient = new OpenHelmApiClient({ bearerToken: pat.token });
      expect((await patClient.me()).login).toBe(login);
      const projRes = await patClient.rawRequest('GET', '/api/v1/projects');
      expect(projRes.status).toBe(200);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Revoking PAT via DELETE /api/v1/auth/tokens/:id immediately invalidates Bearer auth @tier1 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_rev_${uniqueId('u')}`;
    const password = 'PatRevokePass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login, password });
      const pat = await createPatViaApi(userClient, {
        name: `rev-${uniqueId('tok')}`,
        scopes: ['api'],
      });

      const patClient = new OpenHelmApiClient({ bearerToken: pat.token });
      expect((await patClient.me()).login).toBe(login);

      await userClient.revokeToken(pat.id);
      const afterRevoke = await patClient.rawRequest('GET', '/api/v1/auth/me');
      expect(afterRevoke.status).toBe(401);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Invalid and non-numeric TOTP codes are rejected during setup verify and login @tier2 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_badtotp_${uniqueId('u')}`;
    const password = 'BadTotpPass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      const client = new OpenHelmApiClient();
      await loginViaApi(client, { login, password });
      const setup = await client.setupTotp();

      const currentCode = generateTotpCode(setup.secret);
      const wrongNumeric = currentCode === '000000' ? '999999' : '000000';

      const verifyWrong = await client.rawRequest('POST', '/api/v1/auth/totp/verify', {
        body: { code: wrongNumeric },
      });
      expect([400, 401, 422]).toContain(verifyWrong.status);

      const verifyAlpha = await client.rawRequest('POST', '/api/v1/auth/totp/verify', {
        body: { code: 'abcdef' },
      });
      expect([400, 401, 422]).toContain(verifyAlpha.status);

      await client.verifyTotp({ code: generateTotpCode(setup.secret) });

      const fresh = new OpenHelmApiClient();
      const wrongLoginCode = generateTotpCode(setup.secret) === '111111' ? '222222' : '111111';
      const loginBad = await fresh.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login, password, totp_code: wrongLoginCode },
      });
      expect([400, 401, 422]).toContain(loginBad.status);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Expired TOTP window (-120s) and replayed same-step TOTP code are rejected @tier2 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_replay_${uniqueId('u')}`;
    const password = 'ReplayTotpPass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      const client = new OpenHelmApiClient();
      await loginViaApi(client, { login, password });
      const setup = await client.setupTotp();
      await client.verifyTotp({ code: generateTotpCode(setup.secret) });

      const expiredCode = generateTotpCode(setup.secret, {
        timestampMs: Date.now() - 120_000,
      });
      const expiredRes = await new OpenHelmApiClient().rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login, password, totp_code: expiredCode },
      });
      expect([400, 401, 422]).toContain(expiredRes.status);

      // Avoid 30s step boundary race: if < 3s remaining in current 30s bucket, wait until next step
      const secInStep = Math.floor(Date.now() / 1000) % 30;
      if (secInStep >= 27) {
        await new Promise((resolve) => setTimeout(resolve, (30 - secInStep + 1) * 1000));
      }

      // Advance past setup verify step if still in same step
      const stepWaitMs = 30_000 - (Date.now() % 30_000) + 500;
      await new Promise((resolve) => setTimeout(resolve, Math.min(stepWaitMs, 31_000)));

      const fresh1 = new OpenHelmApiClient();
      const stepCode = generateTotpCode(setup.secret);
      const firstLogin = await fresh1.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login, password, totp_code: stepCode },
      });
      expect(firstLogin.status).toBe(200);

      const fresh2 = new OpenHelmApiClient();
      const replayLogin = await fresh2.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login, password, totp_code: stepCode },
      });
      expect([400, 401, 422]).toContain(replayLogin.status);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Missing totp_code on TOTP-enrolled account never grants authenticated session @tier2 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_miss2fa_${uniqueId('u')}`;
    const password = 'MissingTotpPass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      const client = new OpenHelmApiClient();
      await loginViaApi(client, { login, password });
      const setup = await client.setupTotp();
      await client.verifyTotp({ code: generateTotpCode(setup.secret) });

      const fresh = new OpenHelmApiClient();
      const res = await fresh.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login, password },
      });

      if (res.status === 200 && res.json !== null) {
        const body = res.json as JsonObject;
        expect(body.totp_required).toBe(true);
        const meAfter = await fresh.rawRequest('GET', '/api/v1/auth/me');
        expect(meAfter.status).toBe(401);
      } else {
        expect([401, 403]).toContain(res.status);
      }
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Expired PAT (past expires_at) and already-revoked PAT return 401 @tier2 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_exppat_${uniqueId('u')}`;
    const password = 'ExpiredPatPass123!';
    let userId: IdParam | null = null;
    const pg = new PgHelper(getDatabaseUrl());

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        active: true,
      });
      userId = user.id;

      await pg.connect();
      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login, password });

      const pastIso = new Date(Date.now() - 60_000).toISOString();
      const pastCreate = await userClient.rawRequest('POST', '/api/v1/auth/tokens', {
        body: { name: `past-${uniqueId('pat')}`, scopes: ['api'], expires_at: pastIso },
      });

      if (pastCreate.status === 200 || pastCreate.status === 201) {
        const created = pastCreate.json as {
          id?: IdParam;
          token?: string | { id?: IdParam };
          plaintext_token?: string;
        };
        const rawTok =
          created.plaintext_token ??
          (typeof created.token === 'string' ? created.token : undefined);
        if (rawTok) {
          const pastClient = new OpenHelmApiClient({ bearerToken: rawTok });
          const res = await pastClient.rawRequest('GET', '/api/v1/auth/me');
          expect(res.status).toBe(401);
        }
      } else {
        expect([400, 422]).toContain(pastCreate.status);
      }

      // Create valid PAT, backdate expires_at in PG, confirm 401
      const validPat = await createPatViaApi(userClient, {
        name: `backdate-${uniqueId('pat')}`,
        scopes: ['api'],
      });
      await pg.query(
        `UPDATE personal_access_tokens SET expires_at = NOW() - INTERVAL '5 minutes' WHERE id = $1`,
        [Number(validPat.id)],
      );
      const expiredPatClient = new OpenHelmApiClient({ bearerToken: validPat.token });
      expect((await expiredPatClient.rawRequest('GET', '/api/v1/auth/me')).status).toBe(401);

      // Revoked PAT check
      const revPat = await createPatViaApi(userClient, {
        name: `rev2-${uniqueId('pat')}`,
        scopes: ['api'],
      });
      await userClient.revokeToken(revPat.id);
      const revClient = new OpenHelmApiClient({ bearerToken: revPat.token });
      expect((await revClient.rawRequest('GET', '/api/v1/auth/me')).status).toBe(401);
    } finally {
      await pg.close().catch(() => undefined);
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Insufficient PAT scope (read-only PAT) and non-admin PAT on /api/v1/admin/* return 403 @tier2 @F06', async ({
    adminApi,
    uniqueId,
  }) => {
    const login = `f06_scope_${uniqueId('u')}`;
    const password = 'ScopePatPass123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        admin: false,
        active: true,
      });
      userId = user.id;

      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login, password });
      const readPat = await createPatViaApi(userClient, {
        name: `readonly-${uniqueId('pat')}`,
        scopes: ['read'],
      });

      const readClient = new OpenHelmApiClient({ bearerToken: readPat.token });
      const writeRes = await readClient.rawRequest('POST', '/api/v1/projects', {
        body: { identifier: uniqueIdentifier('blocked'), name: 'Blocked Write' },
      });
      expect(writeRes.status).toBe(403);

      const adminRes = await readClient.rawRequest('GET', '/api/v1/admin/users');
      expect(adminRes.status).toBe(403);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('Malformed Authorization Bearer headers return 401 cleanly @tier2 @F06', async ({ api }) => {
    const cases: Array<Record<string, string>> = [
      { Authorization: 'Bearer ' },
      { Authorization: 'Bearer oh_pat_invalid_000' },
      { Authorization: 'Basic YWRtaW46YWRtaW4=' },
      {},
    ];

    for (const headers of cases) {
      const res = await api.rawRequest('GET', '/api/v1/auth/me', {
        skipAuth: true,
        headers,
      });
      expect(res.status).toBe(401);
    }
  });

  // =========================================================================
  // F07 — OIDC / OAuth 2.0 & LDAP / AD Auth (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('OIDC PKCE initiation GET /api/v1/auth/oidc/:slug/login redirects with code_challenge=S256 and state @tier1 @F07', async ({
    adminApi,
    api,
    uniqueId,
  }) => {
    const slug = uniqueIdentifier('oidc');
    let providerId: IdParam | null = null;

    try {
      const provider = await createTempOidcProvider(adminApi, `${slug}-${uniqueId('p').slice(0, 6)}`);
      providerId = provider.id;

      const res = await api.oidcLogin(provider.slug);
      expect([302, 303, 307]).toContain(res.status);
      const location = res.headers.get('location') ?? '';
      expect(location).toContain('/authorize');
      expect(location).toContain('code_challenge_method=S256');
      expect(location).toContain('code_challenge=');
      expect(location).toContain('state=');
    } finally {
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('OIDC PKCE end-to-end UI login via mock-oidc authenticates oidc_alice and links external_identities @tier1 @F07', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;
    let ctx: BrowserContext | null = null;
    const pg = new PgHelper(getDatabaseUrl());

    try {
      const provider = await createTempOidcProvider(
        adminApi,
        `${uniqueIdentifier('oidc')}-${uniqueId('e').slice(0, 4)}`,
      );
      providerId = provider.id;

      ctx = await browser.newContext();
      await pg.connect();

      const page = await ctx.newPage();
      await loginViaOidcUi(page, {
        providerSlug: provider.slug,
        username: 'oidc_alice',
        password: 'oidc-demo-pw',
      });
      await expect(page.getByTestId('user-menu')).toBeVisible();

      const extRes = await pg.query<{ external_subject: string }>(
        `SELECT external_subject FROM external_identities WHERE auth_provider_id = $1`,
        [Number(provider.id)],
      );
      expect(extRes.rows.some((r) => r.external_subject === 'oidc-user-001')).toBe(true);
    } finally {
      await pg.close().catch(() => undefined);
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('LDAP bind API login (loginViaLdapApi) authenticates ldap_alice against mock-ldap @tier1 @F07', async ({
    adminApi,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;

    try {
      const provider = await createTempLdapProvider(
        adminApi,
        `${uniqueIdentifier('ldap')}-${uniqueId('a').slice(0, 4)}`,
      );
      providerId = provider.id;

      const client = new OpenHelmApiClient();
      const res = await loginViaLdapApi(client, {
        login: 'ldap_alice',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      expect(res.token !== null || Object.keys(res.cookies).length > 0).toBe(true);

      const me = await client.me();
      expect(me.login === 'ldap_alice' || me.email === 'alice@openhelm.local').toBe(true);
    } finally {
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('LDAP UI login (loginViaLdapUi) authenticates ldap_bob into OpenHelm shell @tier1 @F07', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const provider = await createTempLdapProvider(
        adminApi,
        `${uniqueIdentifier('ldap')}-${uniqueId('b').slice(0, 4)}`,
      );
      providerId = provider.id;

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaLdapUi(page, {
        login: 'ldap_bob',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      await expect(page.getByTestId('user-menu')).toBeVisible();
      await assertNoMissingI18nKeys(page);
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('Repeated LDAP logins reuse existing user via external_identities without duplicate accounts @tier1 @F07', async ({
    adminApi,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;

    try {
      const provider = await createTempLdapProvider(
        adminApi,
        `${uniqueIdentifier('ldap')}-${uniqueId('r').slice(0, 4)}`,
      );
      providerId = provider.id;

      const c1 = new OpenHelmApiClient();
      await loginViaLdapApi(c1, {
        login: 'ldap_alice',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      const me1 = await c1.me();

      const c2 = new OpenHelmApiClient();
      await loginViaLdapApi(c2, {
        login: 'ldap_alice',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      const me2 = await c2.me();

      expect(String(me2.id)).toBe(String(me1.id));

      const users = await adminApi.listUsers();
      const matches = users.filter((u) => u.login === 'ldap_alice');
      expect(matches.length).toBe(1);
    } finally {
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('Admin Auth Providers CRUD lists, patches enabled flag, and deletes OIDC/LDAP providers @tier1 @F07', async ({
    adminApi,
    uniqueId,
  }) => {
    const slug = `${uniqueIdentifier('oidc')}-${uniqueId('crud').slice(0, 4)}`;
    let createdId: IdParam | null = null;

    try {
      const created = await createTempOidcProvider(adminApi, slug, true);
      createdId = created.id;

      const listed = await adminApi.listAuthProviders();
      expect(listed.some((p) => String(p.id) === String(created.id))).toBe(true);

      const updated = await adminApi.updateAuthProvider(created.id, { enabled: false });
      expect(updated.enabled).toBe(false);

      await adminApi.deleteAuthProvider(created.id);
      createdId = null;
      const afterDelete = await adminApi.listAuthProviders();
      expect(afterDelete.some((p) => String(p.id) === String(created.id))).toBe(false);
    } finally {
      if (createdId !== null) {
        await adminApi.deleteAuthProvider(createdId).catch(() => undefined);
      }
    }
  });

  test('STRICT GOVERNANCE ISOLATION (OIDC): IdP groups/roles/manager claims NEVER alter local groups, org_memberships, or project roles @tier2 @F07', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;
    let supId: IdParam | null = null;
    let localGroupId: IdParam | null = null;
    let aliceId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const provider = await createTempOidcProvider(
        adminApi,
        `${uniqueIdentifier('oidc')}-${uniqueId('gov').slice(0, 4)}`,
      );
      providerId = provider.id;

      const project = await createTestProject({ name: `OidcGov ${uniqueId('p')}` });
      const sup = await adminApi.createUser({
        login: `sup_oidc_${uniqueId('u')}`,
        email: `sup_oidc_${uniqueId('u')}@openhelm.local`,
        password: 'SupPass123!',
        active: true,
      });
      supId = sup.id;

      const localGroup = await adminApi.createGroup({ name: `local-oidc-grp-${uniqueId('g')}` });
      localGroupId = localGroup.id;

      ctx = await browser.newContext();
      // Ensure oidc_alice exists via initial login
      const page1 = await ctx.newPage();
      await loginViaOidcUi(page1, {
        providerSlug: provider.slug,
        username: 'oidc_alice',
        password: 'oidc-demo-pw',
      });
      await page1.close();

      const users = await adminApi.listUsers();
      const alice: AdminUserDto | undefined = users.find(
        (u) => u.login === 'oidc_alice' || u.email === 'oidc_alice@openhelm.local',
      );
      expect(alice).toBeDefined();
      if (!alice) return;
      aliceId = alice.id;

      await adminApi.addGroupMember(localGroup.id, alice.id);
      await adminApi.upsertOrgMemberships([
        {
          user_id: alice.id,
          department: 'Treasury',
          job_title: 'Analyst',
          supervisor_user_id: sup.id,
        },
      ]);
      const memberRoleId = await findRoleByName(adminApi, 'Member');
      await adminApi.createProjectMembership(project.id, {
        user_id: alice.id,
        role_ids: [memberRoleId],
      });

      // Re-login via mock-oidc (which emits "groups": ["ext_oidc_should_be_ignored"])
      const ctx2 = await browser.newContext();
      try {
        const page2 = await ctx2.newPage();
        await loginViaOidcUi(page2, {
          providerSlug: provider.slug,
          username: 'oidc_alice',
          password: 'oidc-demo-pw',
        });
      } finally {
        await ctx2.close().catch(() => undefined);
      }

      const grpMembers = await adminApi.listGroupMembers(localGroup.id);
      expect(grpMembers.some((m) => String(m.id) === String(alice.id))).toBe(true);

      const allGroups = await adminApi.listGroups();
      expect(allGroups.some((g) => g.name === 'ext_oidc_should_be_ignored')).toBe(false);

      const orgs = await adminApi.listOrgMemberships();
      const aliceOrg = orgs.find((o) => String(o.user_id) === String(alice.id));
      expect(aliceOrg).toBeDefined();
      expect(aliceOrg?.department).toBe('Treasury');
      expect(String(aliceOrg?.supervisor_user_id)).toBe(String(sup.id));

      const projMembers = await adminApi.listProjectMemberships(project.id);
      const alicePm = projMembers.find((pm) => String(pm.user_id) === String(alice.id));
      expect(alicePm).toBeDefined();
      expect(alicePm?.role_ids.map(String)).toContain(String(memberRoleId));
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (aliceId !== null) {
        await adminApi
          .upsertOrgMemberships([
            {
              user_id: aliceId,
              department: null,
              job_title: null,
              supervisor_user_id: null,
            },
          ])
          .catch(() => undefined);
      }
      if (localGroupId !== null) {
        await adminApi.deleteGroup(localGroupId).catch(() => undefined);
      }
      if (supId !== null) {
        await adminApi.deleteUser(supId).catch(() => undefined);
      }
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('STRICT GOVERNANCE ISOLATION (LDAP): LDAP memberOf (ext_ad_admins) NEVER alters local groups, org_memberships, or project roles @tier2 @F07', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;
    let supId: IdParam | null = null;
    let localGroupId: IdParam | null = null;
    let aliceMeId: IdParam | null = null;

    try {
      const provider = await createTempLdapProvider(
        adminApi,
        `${uniqueIdentifier('ldap')}-${uniqueId('gov').slice(0, 4)}`,
      );
      providerId = provider.id;

      const project = await createTestProject({ name: `LdapGov ${uniqueId('p')}` });
      const sup = await adminApi.createUser({
        login: `sup_ldap_${uniqueId('u')}`,
        email: `sup_ldap_${uniqueId('u')}@openhelm.local`,
        password: 'SupPass123!',
        active: true,
      });
      supId = sup.id;

      const localGroup = await adminApi.createGroup({ name: `local-ldap-grp-${uniqueId('g')}` });
      localGroupId = localGroup.id;

      const c1 = new OpenHelmApiClient();
      await loginViaLdapApi(c1, {
        login: 'ldap_alice',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      const aliceMe = await c1.me();
      aliceMeId = aliceMe.id;

      await adminApi.addGroupMember(localGroup.id, aliceMe.id);
      await adminApi.upsertOrgMemberships([
        {
          user_id: aliceMe.id,
          department: 'Security',
          job_title: 'SecOps',
          supervisor_user_id: sup.id,
        },
      ]);
      const readerRoleId = await findRoleByName(adminApi, 'Reader');
      await adminApi.createProjectMembership(project.id, {
        user_id: aliceMe.id,
        role_ids: [readerRoleId],
      });

      // Re-authenticate ldap_alice (member of ext_ad_admins in mock-ldap)
      const c2 = new OpenHelmApiClient();
      await loginViaLdapApi(c2, {
        login: 'ldap_alice',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      const aliceAfter = await c2.me();
      expect(Boolean(aliceAfter.admin ?? aliceAfter.is_admin)).toBe(false);

      const grpMembers = await adminApi.listGroupMembers(localGroup.id);
      expect(grpMembers.some((m) => String(m.id) === String(aliceMe.id))).toBe(true);

      const allGroups = await adminApi.listGroups();
      expect(allGroups.some((g) => g.name === 'ext_ad_admins' || g.name === 'ext_ad_eng')).toBe(
        false,
      );

      const orgs = await adminApi.listOrgMemberships();
      const aliceOrg = orgs.find((o) => String(o.user_id) === String(aliceMe.id));
      expect(aliceOrg).toBeDefined();
      expect(aliceOrg?.department).toBe('Security');
      expect(String(aliceOrg?.supervisor_user_id)).toBe(String(sup.id));

      const projMembers = await adminApi.listProjectMemberships(project.id);
      const alicePm = projMembers.find((pm) => String(pm.user_id) === String(aliceMe.id));
      expect(alicePm).toBeDefined();
      expect(alicePm?.role_ids.map(String)).toContain(String(readerRoleId));
    } finally {
      if (aliceMeId !== null) {
        await adminApi
          .upsertOrgMemberships([
            {
              user_id: aliceMeId,
              department: null,
              job_title: null,
              supervisor_user_id: null,
            },
          ])
          .catch(() => undefined);
      }
      if (localGroupId !== null) {
        await adminApi.deleteGroup(localGroupId).catch(() => undefined);
      }
      if (supId !== null) {
        await adminApi.deleteUser(supId).catch(() => undefined);
      }
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('OIDC callback with invalid state, tampered authorization code, or missing params returns 400/401 @tier2 @F07', async ({
    adminApi,
    api,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;

    try {
      const provider = await createTempOidcProvider(
        adminApi,
        `${uniqueIdentifier('oidc')}-${uniqueId('cb').slice(0, 4)}`,
      );
      providerId = provider.id;

      const forged = await api.oidcCallback(provider.slug, {
        state: 'forged-state',
        code: 'forged-code',
      });
      expect([400, 401, 403]).toContain(forged.status);

      const missingCode = await api.oidcCallback(provider.slug, { state: 'only-state' });
      expect([400, 401, 403]).toContain(missingCode.status);

      const denied = await api.oidcCallback(provider.slug, {
        error: 'access_denied',
        state: 'forged-state',
      });
      expect([400, 401, 403]).toContain(denied.status);
    } finally {
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('LDAP wrong bind password, unknown user, and LDAP filter-injection login fail with 401 @tier2 @F07', async ({
    adminApi,
    api,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;

    try {
      const provider = await createTempLdapProvider(
        adminApi,
        `${uniqueIdentifier('ldap')}-${uniqueId('neg').slice(0, 4)}`,
      );
      providerId = provider.id;

      const wrongPass = await api.rawRequest('POST', '/api/v1/auth/ldap/login', {
        skipAuth: true,
        body: {
          login: 'ldap_alice',
          password: 'WrongPass!',
          provider_slug: provider.slug,
        },
      });
      expect([400, 401]).toContain(wrongPass.status);

      const unknownUser = await api.rawRequest('POST', '/api/v1/auth/ldap/login', {
        skipAuth: true,
        body: {
          login: `nonexistent_${uniqueId('ldap')}`,
          password: 'Password123!',
          provider_slug: provider.slug,
        },
      });
      expect([400, 401]).toContain(unknownUser.status);

      const injection = await api.rawRequest('POST', '/api/v1/auth/ldap/login', {
        skipAuth: true,
        body: {
          login: '*)(uid=*))(|(uid=*',
          password: 'Password123!',
          provider_slug: provider.slug,
        },
      });
      expect([400, 401]).toContain(injection.status);
    } finally {
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('Disabled external user cannot log in via LDAP even with valid external credentials @tier2 @F07', async ({
    adminApi,
    uniqueId,
  }) => {
    let providerId: IdParam | null = null;
    let bobId: IdParam | null = null;

    try {
      const provider = await createTempLdapProvider(
        adminApi,
        `${uniqueIdentifier('ldap')}-${uniqueId('dis').slice(0, 4)}`,
      );
      providerId = provider.id;

      const bobClient = new OpenHelmApiClient();
      await loginViaLdapApi(bobClient, {
        login: 'ldap_bob',
        password: 'Password123!',
        providerSlug: provider.slug,
      });
      const bobMe = await bobClient.me();
      bobId = bobMe.id;

      await adminApi.updateUser(bobId, { active: false });

      const probe = new OpenHelmApiClient();
      const denied = await probe.rawRequest('POST', '/api/v1/auth/ldap/login', {
        skipAuth: true,
        body: {
          login: 'ldap_bob',
          password: 'Password123!',
          provider_slug: provider.slug,
        },
      });
      expect([401, 403]).toContain(denied.status);
    } finally {
      if (bobId !== null) {
        await adminApi.updateUser(bobId, { active: true }).catch(() => undefined);
      }
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('Disabled auth provider (enabled: false) and unknown provider slug reject OIDC/LDAP login @tier2 @F07', async ({
    adminApi,
    api,
    uniqueId,
  }) => {
    let oidcId: IdParam | null = null;
    let ldapId: IdParam | null = null;

    try {
      const oidc = await createTempOidcProvider(
        adminApi,
        `${uniqueIdentifier('oidc')}-${uniqueId('off').slice(0, 4)}`,
        false,
      );
      oidcId = oidc.id;

      const ldap = await createTempLdapProvider(
        adminApi,
        `${uniqueIdentifier('ldap')}-${uniqueId('off').slice(0, 4)}`,
        false,
      );
      ldapId = ldap.id;

      const disOidc = await api.oidcLogin(oidc.slug);
      expect([400, 403, 404]).toContain(disOidc.status);

      const unknownOidc = await api.oidcLogin('unknown-slug-999');
      expect([400, 403, 404]).toContain(unknownOidc.status);

      const disLdap = await api.rawRequest('POST', '/api/v1/auth/ldap/login', {
        skipAuth: true,
        body: {
          login: 'ldap_alice',
          password: 'Password123!',
          provider_slug: ldap.slug,
        },
      });
      expect([400, 403, 404]).toContain(disLdap.status);
    } finally {
      if (ldapId !== null) {
        await adminApi.deleteAuthProvider(ldapId).catch(() => undefined);
      }
      if (oidcId !== null) {
        await adminApi.deleteAuthProvider(oidcId).catch(() => undefined);
      }
    }
  });
});
