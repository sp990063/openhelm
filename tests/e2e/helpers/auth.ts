import * as crypto from 'node:crypto';
import type { Page } from '@playwright/test';
import {
  ApiError,
  type CreatePatRequest,
  type IdParam,
  type JsonObject,
  type LoginResponse,
  type OpenHelmApiClient,
  type RawResponse,
} from './api';

export type TotpAlgorithm = 'sha1' | 'sha256' | 'sha512';

export interface TotpOptions {
  timestampMs?: number;
  periodSeconds?: number;
  digits?: number;
  algorithm?: TotpAlgorithm;
}

export interface UiLoginOptions {
  login: string;
  password: string;
  totpSecret?: string;
  totpCode?: string;
  loginPath?: string;
  expectedUrlPattern?: RegExp;
  timeoutMs?: number;
}

export interface ApiLoginOptions {
  login: string;
  password: string;
  totpSecret?: string;
  totpCode?: string;
}

export interface ApiLoginResult {
  token: string | null;
  cookies: Record<string, string>;
  response: LoginResponse;
}

export interface OidcUiLoginOptions {
  providerSlug?: string;
  providerLabel?: string | RegExp;
  username?: string;
  password?: string;
  expectedUrlPattern?: RegExp;
  timeoutMs?: number;
}

export interface LdapUiLoginOptions {
  login: string;
  password: string;
  providerSlug?: string;
  expectedUrlPattern?: RegExp;
  timeoutMs?: number;
}

export interface SamlUiLoginOptions {
  providerSlug?: string;
  providerLabel?: string | RegExp;
  username?: string;
  password?: string;
  expectedUrlPattern?: RegExp;
  timeoutMs?: number;
}

const BASE32_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
let uniqueCounter = 0;

export function decodeBase32(secret: string): Buffer {
  const cleaned = secret.toUpperCase().replace(/[\s-]+/g, '').replace(/=+$/, '');
  if (cleaned.length === 0) {
    throw new Error('Base32 secret must not be empty');
  }

  let bits = 0;
  let value = 0;
  const bytes: number[] = [];

  for (let i = 0; i < cleaned.length; i += 1) {
    const ch = cleaned.charAt(i);
    const idx = BASE32_ALPHABET.indexOf(ch);
    if (idx < 0) {
      throw new Error(`Invalid Base32 character '${ch}' at index ${i}`);
    }
    value = (value << 5) | idx;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((value >>> bits) & 0xff);
    }
  }

  return Buffer.from(bytes);
}

export function generateTotpCode(secret: string, opts?: TotpOptions): string {
  const periodSeconds = opts?.periodSeconds ?? 30;
  const digits = opts?.digits ?? 6;
  const algorithm = opts?.algorithm ?? 'sha1';
  const timestampMs = opts?.timestampMs ?? Date.now();

  if (periodSeconds <= 0) {
    throw new Error(`Invalid TOTP periodSeconds: ${periodSeconds}`);
  }
  if (digits < 4 || digits > 10) {
    throw new Error(`Invalid TOTP digits: ${digits}`);
  }

  const key = decodeBase32(secret);
  const counter = BigInt(Math.floor(timestampMs / 1000 / periodSeconds));
  const counterBuf = Buffer.alloc(8);
  counterBuf.writeBigUInt64BE(counter, 0);

  const hmac = crypto.createHmac(algorithm, key).update(counterBuf).digest();
  const lastByte = hmac[hmac.length - 1] ?? 0;
  const offset = lastByte & 0x0f;

  const b0 = (hmac[offset] ?? 0) & 0x7f;
  const b1 = (hmac[offset + 1] ?? 0) & 0xff;
  const b2 = (hmac[offset + 2] ?? 0) & 0xff;
  const b3 = (hmac[offset + 3] ?? 0) & 0xff;

  const binary = (b0 << 24) | (b1 << 16) | (b2 << 8) | b3;
  const modulus = 10 ** digits;
  const code = binary % modulus;
  return String(code).padStart(digits, '0');
}

export function patAuthHeaders(
  token: string,
  extra?: Record<string, string>,
): Record<string, string> {
  return {
    Authorization: `Bearer ${token}`,
    ...(extra ?? {}),
  };
}

export function uniqueSuffix(prefix = 'e2e'): string {
  uniqueCounter = (uniqueCounter + 1) % 1_000_000;
  const ts = Date.now().toString(36);
  const seq = uniqueCounter.toString(36).padStart(2, '0');
  const rand = crypto.randomBytes(2).toString('hex');
  return `${prefix}_${ts}_${seq}_${rand}`;
}

export function uniqueIdentifier(prefix = 'e2e'): string {
  const raw = uniqueSuffix(prefix)
    .toLowerCase()
    .replace(/[^a-z0-9-]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return /^[a-z]/.test(raw) ? raw : `p-${raw}`;
}

export async function loginViaUi(page: Page, opts: UiLoginOptions): Promise<void> {
  const timeoutMs = opts.timeoutMs ?? 20_000;
  const expectedUrlPattern = opts.expectedUrlPattern ?? /\/(my\/page|projects|work-packages)/;
  const loginPath = opts.loginPath ?? '/login';

  await page.goto(loginPath, { waitUntil: 'domcontentloaded' });

  const loginInput = page
    .locator(
      'input[name="login"], input[name="username"], input[formcontrolname="login"], input[data-testid="login-input"], input[type="email"], input[type="text"]',
    )
    .first();
  const passwordInput = page
    .locator(
      'input[name="password"], input[formcontrolname="password"], input[data-testid="password-input"], input[type="password"]',
    )
    .first();

  await loginInput.waitFor({ state: 'visible', timeout: timeoutMs });
  await loginInput.fill(opts.login);
  await passwordInput.fill(opts.password);

  const submitBtn = page
    .locator('button[type="submit"], button[data-testid="login-submit"]')
    .first();
  await submitBtn.click();

  if (opts.totpSecret || opts.totpCode) {
    const totpSelector =
      'input[name="totp_code"], input[name="code"], input[name="otp"], input[autocomplete="one-time-code"], input[formcontrolname="totpCode"], input[formcontrolname="code"], input[data-testid="totp-input"]';
    const totpInput = page.locator(totpSelector).first();

    const outcome = await Promise.race([
      page
        .waitForURL(expectedUrlPattern, { timeout: timeoutMs })
        .then(() => 'navigated' as const)
        .catch(() => 'ignored' as const),
      totpInput
        .waitFor({ state: 'visible', timeout: Math.min(timeoutMs, 8_000) })
        .then(() => 'totp' as const)
        .catch(() => 'ignored' as const),
    ]);

    if (outcome !== 'navigated' && (await totpInput.isVisible().catch(() => false))) {
      const code =
        opts.totpCode ?? (opts.totpSecret ? generateTotpCode(opts.totpSecret) : '');
      await totpInput.fill(code);
      const totpFormSubmit = totpInput
        .locator('xpath=ancestor::form[1]')
        .locator('button[data-testid="totp-submit"], button[type="submit"]');
      const totpSubmit = (await totpFormSubmit.first().isVisible().catch(() => false))
        ? totpFormSubmit.first()
        : page
            .locator('button[data-testid="totp-submit"]:visible, button[type="submit"]:visible')
            .first();
      await totpSubmit.click();
    }
  }

  await page.waitForURL(expectedUrlPattern, { timeout: timeoutMs });
}

function isTotpChallengeError(err: unknown): boolean {
  return (
    err instanceof ApiError &&
    err.status === 401 &&
    err.json !== null &&
    typeof err.json === 'object' &&
    ((err.json as JsonObject)['totp_required'] === true ||
      (err.json as JsonObject)['code'] === 'TOTP_REQUIRED' ||
      (err.json as JsonObject)['error'] === 'TOTP_REQUIRED')
  );
}

function isInvalidTotpCodeError(err: unknown): boolean {
  return (
    err instanceof ApiError &&
    err.status === 401 &&
    err.json !== null &&
    typeof err.json === 'object' &&
    ((err.json as JsonObject)['code'] === 'INVALID_TOTP_CODE' ||
      (err.json as JsonObject)['error'] === 'INVALID_TOTP_CODE')
  );
}

export async function loginViaApi(
  api: OpenHelmApiClient,
  opts: ApiLoginOptions,
): Promise<ApiLoginResult> {
  const explicitTotp = opts.totpCode;

  const submitTotpWithSecret = async (secret: string): Promise<LoginResponse> => {
    try {
      return await api.login({
        login: opts.login,
        password: opts.password,
        totp_code: generateTotpCode(secret),
      });
    } catch (err) {
      if (isInvalidTotpCodeError(err)) {
        return await api.login({
          login: opts.login,
          password: opts.password,
          totp_code: generateTotpCode(secret, { timestampMs: Date.now() + 30_000 }),
        });
      }
      throw err;
    }
  };

  let response: LoginResponse;
  try {
    response = await api.login({
      login: opts.login,
      password: opts.password,
      ...(explicitTotp ? { totp_code: explicitTotp } : {}),
    });
  } catch (err) {
    if (isTotpChallengeError(err) && opts.totpSecret && !explicitTotp) {
      response = await submitTotpWithSecret(opts.totpSecret);
    } else {
      throw err;
    }
  }

  if (response.totp_required && opts.totpSecret && !explicitTotp) {
    response = await submitTotpWithSecret(opts.totpSecret);
  }

  const token =
    api.getBearerToken() ??
    response.token ??
    response.access_token ??
    response.session_token ??
    null;

  return {
    token,
    cookies: api.getCookies(),
    response,
  };
}

export async function createPatViaApi(
  api: OpenHelmApiClient,
  opts: CreatePatRequest,
): Promise<{ id: IdParam; token: string }> {
  const created = await api.createToken(opts);
  const rawObj = created as unknown as {
    id?: IdParam;
    token?: string | { id?: IdParam };
    plaintext_token?: string;
  };
  const resolvedId =
    rawObj.id ??
    (rawObj.token && typeof rawObj.token === 'object' ? rawObj.token.id : undefined);
  const resolvedToken =
    typeof rawObj.plaintext_token === 'string' && rawObj.plaintext_token.trim().length > 0
      ? rawObj.plaintext_token
      : typeof rawObj.token === 'string'
        ? rawObj.token
        : '';
  if (resolvedId === undefined || resolvedToken.trim().length === 0) {
    throw new Error(`Expected non-empty PAT id and token string from POST /api/v1/auth/tokens`);
  }
  return {
    id: resolvedId,
    token: resolvedToken,
  };
}

async function fillExternalIdpFormIfPresent(
  page: Page,
  username: string | undefined,
  password: string | undefined,
  timeoutMs: number,
): Promise<void> {
  if (!username && !password) {
    return;
  }

  const userLocator = page
    .locator(
      'input[name="username"], input[name="login"], input[name="email"], input[name="user"], input[id="username"], input[type="email"], input[type="text"]',
    )
    .first();
  const passLocator = page
    .locator('input[name="password"], input[id="password"], input[type="password"]')
    .first();

  const visible = await userLocator
    .waitFor({ state: 'visible', timeout: Math.min(timeoutMs, 8_000) })
    .then(() => true)
    .catch(() => false);

  if (!visible) {
    return;
  }

  if (username) {
    await userLocator.fill(username);
  }
  if (password && (await passLocator.isVisible().catch(() => false))) {
    await passLocator.fill(password);
  }

  const submitBtn = page
    .locator('button[type="submit"], input[type="submit"]')
    .first();
  if (await submitBtn.isVisible().catch(() => false)) {
    await submitBtn.click();
  }
}

export async function loginViaOidcUi(page: Page, opts: OidcUiLoginOptions): Promise<void> {
  const timeoutMs = opts.timeoutMs ?? 25_000;
  const expectedUrlPattern = opts.expectedUrlPattern ?? /\/(my\/page|projects|work-packages)/;

  await page.goto('/login', { waitUntil: 'domcontentloaded' });

  const slugSelector = opts.providerSlug
    ? `[data-testid="oidc-login-${opts.providerSlug}"], a[href*="/oidc/${opts.providerSlug}"], button[data-provider="${opts.providerSlug}"]`
    : '[data-testid^="oidc-login"], a[href*="/oidc/"]';

  const trigger = opts.providerLabel
    ? page.getByRole('button', { name: opts.providerLabel }).or(
        page.getByRole('link', { name: opts.providerLabel }),
      )
    : page.locator(slugSelector).first();

  await trigger.first().waitFor({ state: 'visible', timeout: timeoutMs });
  await Promise.all([
    page.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout: timeoutMs }),
    trigger.first().click(),
  ]);

  if (!expectedUrlPattern.test(page.url()) && !page.url().includes('/auth/oidc/callback')) {
    await Promise.race([
      page.waitForURL(expectedUrlPattern, { timeout: timeoutMs }).catch(() => undefined),
      fillExternalIdpFormIfPresent(page, opts.username, opts.password, timeoutMs),
    ]);
  }

  await page.waitForURL(expectedUrlPattern, { timeout: timeoutMs });
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

interface PublicAuthProviderEntry {
  id?: IdParam;
  provider_type?: string;
  slug?: string;
  display_name?: string;
}

export async function loginViaLdapUi(page: Page, opts: LdapUiLoginOptions): Promise<void> {
  const timeoutMs = opts.timeoutMs ?? 20_000;
  const expectedUrlPattern = opts.expectedUrlPattern ?? /\/(my\/page|projects|work-packages)/;

  const providersResponsePromise = page.waitForResponse(
    (resp) => {
      if (resp.request().method() !== 'GET') return false;
      try {
        return new URL(resp.url()).pathname === '/api/v1/auth/providers';
      } catch {
        return false;
      }
    },
    { timeout: timeoutMs },
  );

  await page.goto('/login', { waitUntil: 'domcontentloaded' });
  const providersResp = await providersResponsePromise;
  const rawProviders: unknown = providersResp.ok()
    ? await providersResp.json().catch(() => [])
    : [];
  const providers: PublicAuthProviderEntry[] = Array.isArray(rawProviders)
    ? (rawProviders as PublicAuthProviderEntry[])
    : [];
  const ldapProviders = providers.filter((p) => p.provider_type === 'ldap');

  const ldapTab = page
    .locator('[data-testid="ldap-login-tab"], [data-testid="auth-mode-ldap"]')
    .first();
  await ldapTab.waitFor({ state: 'visible', timeout: timeoutMs });
  await ldapTab.click();

  if (opts.providerSlug) {
    const targetProvider = ldapProviders.find((p) => p.slug === opts.providerSlug);
    if (!targetProvider) {
      throw new Error(
        `Requested LDAP provider '${opts.providerSlug}' not found among enabled LDAP providers: ${JSON.stringify(
          ldapProviders.map((p) => ({ slug: p.slug, display_name: p.display_name })),
        )}`,
      );
    }

    if (ldapProviders.length > 1) {
      const providerSelect = page.locator('p-select[name="ldap_provider"]').first();
      await providerSelect.waitFor({ state: 'visible', timeout: 5_000 });
      await providerSelect.click();

      const matchCandidates = [targetProvider.display_name, opts.providerSlug].filter(
        (v): v is string => typeof v === 'string' && v.trim().length > 0,
      );
      const optionPattern = new RegExp(
        `^\\s*(?:${matchCandidates.map((c) => escapeRegExp(c.trim())).join('|')})\\s*$`,
        'i',
      );
      const option = page
        .locator('[role="listbox"] [role="option"], .p-select-overlay .p-select-option')
        .filter({ hasText: optionPattern })
        .first();
      await option.waitFor({ state: 'visible', timeout: 5_000 });
      await option.click();
    }
  }

  const loginInput = page
    .locator('[data-testid="ldap-login-input"], input[name="ldap_login"]')
    .first();
  const passwordInput = page
    .locator('[data-testid="ldap-password-input"], input[name="ldap_password"]')
    .first();

  await loginInput.waitFor({ state: 'visible', timeout: timeoutMs });
  await loginInput.fill(opts.login);
  await passwordInput.fill(opts.password);

  const submitBtn = page
    .locator('button[data-testid="ldap-submit"], button[type="submit"]')
    .first();
  await submitBtn.click();

  await page.waitForURL(expectedUrlPattern, { timeout: timeoutMs });
}

export async function loginViaLdapApi(
  api: OpenHelmApiClient,
  opts: { login: string; password: string; providerSlug?: string },
): Promise<ApiLoginResult> {
  const response = await api.ldapLogin({
    login: opts.login,
    password: opts.password,
    ...(opts.providerSlug ? { provider_slug: opts.providerSlug } : {}),
  });

  const token =
    api.getBearerToken() ??
    response.token ??
    response.access_token ??
    response.session_token ??
    null;

  return {
    token,
    cookies: api.getCookies(),
    response,
  };
}

export async function loginViaSamlUi(page: Page, opts: SamlUiLoginOptions): Promise<void> {
  const timeoutMs = opts.timeoutMs ?? 25_000;
  const expectedUrlPattern = opts.expectedUrlPattern ?? /\/(my\/page|projects|work-packages)/;

  await page.goto('/login', { waitUntil: 'domcontentloaded' });

  const slugSelector = opts.providerSlug
    ? `[data-testid="saml-login-${opts.providerSlug}"], a[href*="/saml/${opts.providerSlug}"], button[data-provider="${opts.providerSlug}"]`
    : '[data-testid^="saml-login"], a[href*="/saml/"]';

  const trigger = opts.providerLabel
    ? page.getByRole('button', { name: opts.providerLabel }).or(
        page.getByRole('link', { name: opts.providerLabel }),
      )
    : page.locator(slugSelector).first();

  await trigger.first().waitFor({ state: 'visible', timeout: timeoutMs });
  await Promise.all([
    page.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout: timeoutMs }),
    trigger.first().click(),
  ]);

  if (!expectedUrlPattern.test(page.url()) && !page.url().includes('/auth/saml/')) {
    await Promise.race([
      page.waitForURL(expectedUrlPattern, { timeout: timeoutMs }).catch(() => undefined),
      fillExternalIdpFormIfPresent(page, opts.username, opts.password, timeoutMs),
    ]);
  }

  await page.waitForURL(expectedUrlPattern, { timeout: timeoutMs });
}

export async function initiateOidcFlow(
  api: OpenHelmApiClient,
  slug: string,
): Promise<RawResponse> {
  return api.oidcLogin(slug);
}

export async function initiateSamlFlow(
  api: OpenHelmApiClient,
  slug: string,
): Promise<RawResponse> {
  return api.samlLogin(slug);
}
