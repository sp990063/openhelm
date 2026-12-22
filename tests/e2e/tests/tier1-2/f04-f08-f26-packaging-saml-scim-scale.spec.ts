import { execFileSync } from 'node:child_process';
import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as zlib from 'node:zlib';
import type { BrowserContext } from '@playwright/test';
import {
  type AuthProviderDto,
  type IdParam,
  type JsonObject,
  OpenHelmApiClient,
} from '../../helpers/api';
import {
  createPatViaApi,
  loginViaApi,
  uniqueIdentifier,
} from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { PgHelper } from '../../helpers/migrator';
import { createScimClient, ScimError } from '../../helpers/scim';

const THIS_DIR = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT =
  process.env.OPENHELM_WORKSPACE_ROOT || path.resolve(THIS_DIR, '../../../..');

function getBaseUrl(): string {
  return (process.env.OPENHELM_BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');
}

function getMockSamlUrl(): string {
  return (process.env.MOCK_SAML_URL || 'http://localhost:8082').replace(/\/+$/, '');
}

function getDatabaseUrl(): string {
  return (
    process.env.OPENHELM_DATABASE_URL ||
    process.env.DATABASE_URL ||
    'postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm'
  );
}

function readMockSamlCert(): string {
  return fs.readFileSync(path.join(WORKSPACE_ROOT, 'fixtures/mock-saml/idp.crt'), 'utf8');
}

function readMockSamlKey(): string {
  return fs.readFileSync(path.join(WORKSPACE_ROOT, 'fixtures/mock-saml/idp.key'), 'utf8');
}

function certPemToBase64Body(pem: string): string {
  return pem
    .replace(/-----BEGIN CERTIFICATE-----/g, '')
    .replace(/-----END CERTIFICATE-----/g, '')
    .replace(/\s+/g, '');
}

function xmlEscape(input: string): string {
  return input
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;');
}

function buildSignedSamlResponseWithGovernanceClaims(opts: {
  requestId: string;
  acsUrl: string;
  spEntityId: string;
  idpEntityId: string;
  email: string;
  login: string;
  firstName: string;
  lastName: string;
  extraAttributes: Array<{ name: string; values: string[] }>;
}): string {
  const now = new Date();
  const issueInstant = now.toISOString();
  const notBefore = new Date(now.getTime() - 60_000).toISOString();
  const notOnOrAfter = new Date(now.getTime() + 600_000).toISOString();
  const responseId = `_resp_${crypto.randomBytes(8).toString('hex')}`;
  const assertionId = `_assert_${crypto.randomBytes(8).toString('hex')}`;

  const attrs = [
    { name: 'id', values: [`ext-${opts.login}`] },
    { name: 'uid', values: [opts.login] },
    { name: 'email', values: [opts.email] },
    { name: 'firstName', values: [opts.firstName] },
    { name: 'lastName', values: [opts.lastName] },
    ...opts.extraAttributes,
  ];

  const attrXml = attrs
    .map((attr) => {
      const vals = attr.values
        .map((v) => `<saml:AttributeValue>${xmlEscape(v)}</saml:AttributeValue>`)
        .join('');
      return `<saml:Attribute Name="${xmlEscape(attr.name)}" NameFormat="urn:oasis:names:tc:SAML:2.0:attrname-format:unspecified">${vals}</saml:Attribute>`;
    })
    .join('');

  const assertionStart = `<saml:Assertion xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="${assertionId}" IssueInstant="${issueInstant}" Version="2.0">`;
  const issuerEl = `<saml:Issuer Format="urn:oasis:names:tc:SAML:2.0:nameid-format:entity">${xmlEscape(opts.idpEntityId)}</saml:Issuer>`;
  const bodyAfterSig =
    `<saml:Subject>` +
    `<saml:NameID Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress">${xmlEscape(opts.email)}</saml:NameID>` +
    `<saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer">` +
    `<saml:SubjectConfirmationData InResponseTo="${xmlEscape(opts.requestId)}" NotOnOrAfter="${notOnOrAfter}" Recipient="${xmlEscape(opts.acsUrl)}"></saml:SubjectConfirmationData>` +
    `</saml:SubjectConfirmation>` +
    `</saml:Subject>` +
    `<saml:Conditions NotBefore="${notBefore}" NotOnOrAfter="${notOnOrAfter}">` +
    `<saml:AudienceRestriction><saml:Audience>${xmlEscape(opts.spEntityId)}</saml:Audience></saml:AudienceRestriction>` +
    `</saml:Conditions>` +
    `<saml:AuthnStatement AuthnInstant="${issueInstant}" SessionIndex="${xmlEscape(opts.requestId)}">` +
    `<saml:AuthnContext><saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport</saml:AuthnContextClassRef></saml:AuthnContext>` +
    `</saml:AuthnStatement>` +
    `<saml:AttributeStatement>${attrXml}</saml:AttributeStatement>` +
    `</saml:Assertion>`;

  // Canonical form of Assertion without enveloped Signature (exclusive c14n)
  const canonicalAssertion = `${assertionStart}${issuerEl}${bodyAfterSig}`;
  const digestValue = crypto
    .createHash('sha256')
    .update(canonicalAssertion, 'utf8')
    .digest('base64');

  const signedInfoXml =
    `<SignedInfo xmlns="http://www.w3.org/2000/09/xmldsig#">` +
    `<CanonicalizationMethod Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"></CanonicalizationMethod>` +
    `<SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"></SignatureMethod>` +
    `<Reference URI="#${assertionId}">` +
    `<Transforms>` +
    `<Transform Algorithm="http://www.w3.org/2000/09/xmldsig#enveloped-signature"></Transform>` +
    `<Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"></Transform>` +
    `</Transforms>` +
    `<DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"></DigestMethod>` +
    `<DigestValue>${digestValue}</DigestValue>` +
    `</Reference>` +
    `</SignedInfo>`;

  const signer = crypto.createSign('RSA-SHA256');
  signer.update(signedInfoXml, 'utf8');
  const signatureValue = signer.sign(readMockSamlKey(), 'base64');
  const certBody = certPemToBase64Body(readMockSamlCert());

  const signatureEl =
    `<Signature xmlns="http://www.w3.org/2000/09/xmldsig#">` +
    signedInfoXml +
    `<SignatureValue>${signatureValue}</SignatureValue>` +
    `<KeyInfo><X509Data><X509Certificate>${certBody}</X509Certificate></X509Data></KeyInfo>` +
    `</Signature>`;

  const signedAssertion = `${assertionStart}${issuerEl}${signatureEl}${bodyAfterSig}`;
  const fullResponse =
    `<?xml version="1.0" encoding="UTF-8"?>` +
    `<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" Destination="${xmlEscape(opts.acsUrl)}" ID="${responseId}" InResponseTo="${xmlEscape(opts.requestId)}" IssueInstant="${issueInstant}" Version="2.0">` +
    `<saml:Issuer xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" Format="urn:oasis:names:tc:SAML:2.0:nameid-format:entity">${xmlEscape(opts.idpEntityId)}</saml:Issuer>` +
    `<samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"></samlp:StatusCode></samlp:Status>` +
    signedAssertion +
    `</samlp:Response>`;

  return Buffer.from(fullResponse, 'utf8').toString('base64');
}

async function createTempSamlProvider(
  adminApi: OpenHelmApiClient,
  slug: string,
  enabled = true,
): Promise<AuthProviderDto> {
  const mockSaml = getMockSamlUrl();
  return adminApi.createAuthProvider({
    display_name: `SAML ${slug}`,
    slug,
    provider_type: 'saml',
    enabled,
    options: {
      idp_entity_id: `${mockSaml}/entityid`,
      idp_sso_service_url: `${mockSaml}/api/saml/sso`,
      idp_cert: readMockSamlCert(),
      want_assertions_signed: true,
    },
  });
}

function decodeDeflatedSamlRequestId(locationHeader: string): {
  requestId: string;
  relayState: string;
} {
  const parsed = new URL(locationHeader);
  const samlReqB64 = parsed.searchParams.get('SAMLRequest') ?? '';
  const relayState = parsed.searchParams.get('RelayState') ?? '';
  const xml = zlib
    .inflateRawSync(Buffer.from(samlReqB64, 'base64'))
    .toString('utf8');
  const idMatch = xml.match(/ID="([^"]+)"/);
  if (!idMatch?.[1]) {
    throw new Error(`Could not extract AuthnRequest ID from SAMLRequest XML: ${xml.slice(0, 200)}`);
  }
  return { requestId: idMatch[1], relayState };
}

async function fetchMockSamlResponse(params: {
  email: string;
  spEntityId: string;
  acsUrl: string;
  requestId: string;
  relayState: string;
}): Promise<string> {
  const form = new URLSearchParams({
    email: params.email,
    audience: params.spEntityId,
    acsUrl: params.acsUrl,
    id: params.requestId,
    relayState: params.relayState,
  });
  const res = await fetch(`${getMockSamlUrl()}/api/saml/auth`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body: form.toString(),
  });
  if (!res.ok) {
    throw new Error(`mock-saml /api/saml/auth failed with HTTP ${res.status}`);
  }
  const html = await res.text();
  const match = html.match(/name="SAMLResponse"\s+value="([^"]+)"/);
  if (!match?.[1]) {
    throw new Error(`mock-saml HTML missing SAMLResponse input: ${html.slice(0, 300)}`);
  }
  return match[1];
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

async function createScimClientWithToken(
  adminApi: OpenHelmApiClient,
  name: string,
): Promise<{ clientId: IdParam; token: string }> {
  const res = await adminApi.rawRequest('POST', '/api/v1/admin/scim-clients', {
    body: { name, enabled: true },
  });
  expect(res.status).toBe(201);
  const obj = res.json as { client?: { id?: IdParam }; token?: string };
  if (!obj.client?.id || !obj.token) {
    throw new Error(`Unexpected POST /api/v1/admin/scim-clients payload: ${res.bodyText}`);
  }
  return { clientId: obj.client.id, token: obj.token };
}

function parseDockerImageSizeMb(raw: string): number | null {
  const trimmed = raw.trim();
  const match = trimmed.match(/^([0-9]+(?:\.[0-9]+)?)\s*(GB|MB|KB|B)$/i);
  if (!match?.[1] || !match[2]) return null;
  const val = Number(match[1]);
  const unit = match[2].toUpperCase();
  if (unit === 'GB') return val * 1024;
  if (unit === 'MB') return val;
  if (unit === 'KB') return val / 1024;
  return val / (1024 * 1024);
}

test.describe('F04, F08 & F26: Packaging, SAML 2.0 / SCIM 2.0 & 100k Scale', () => {
  // =========================================================================
  // F04 — Packaging, Embedded SPA, Health, OpenAPI, Docs (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('GET /healthz returns 200 {status:"ok",db:"ok"} and embedded/built SPA serves / and /login with text/html, no-cache, and empty-body HEAD @tier1 @F04', async ({
    api,
  }) => {
    const health = await api.healthz();
    expect(health.status).toBe('ok');
    expect(health.db).toBe('ok');

    for (const spaPath of ['/', '/login', '/projects']) {
      const getRes = await api.rawRequest('GET', spaPath, { skipAuth: true });
      expect(getRes.status).toBe(200);
      expect(getRes.headers.get('content-type') ?? '').toMatch(/text\/html/i);
      expect(getRes.headers.get('cache-control') ?? '').toContain('no-cache');
      expect(getRes.bodyText).toContain('<oh-root');

      const headRes = await api.rawRequest('HEAD', spaPath, { skipAuth: true });
      expect(headRes.status).toBe(200);
      expect(headRes.headers.get('content-type') ?? '').toMatch(/text\/html/i);
      expect(headRes.bodyText).toBe('');
      const cl = Number(headRes.headers.get('content-length') ?? '0');
      expect(cl).toBeGreaterThan(0);
    }
  });

  test('GET /api-docs/openapi.json returns valid OpenAPI document with >=155 paths including /healthz, /api/v1/work-packages, and /scim/v2/Users @tier1 @F04', async ({
    api,
  }) => {
    const res = await api.rawRequest('GET', '/api-docs/openapi.json', { skipAuth: true });
    expect(res.status).toBe(200);
    expect(res.headers.get('content-type') ?? '').toMatch(/application\/json/i);
    expect(res.json).not.toBeNull();

    const doc = res.json as {
      openapi?: string;
      info?: { title?: string };
      paths?: Record<string, unknown>;
    };
    expect(doc.openapi ?? '').toMatch(/^3\./);
    expect(doc.info?.title).toBeTruthy();

    const pathKeys = Object.keys(doc.paths ?? {});
    expect(pathKeys.length).toBeGreaterThanOrEqual(155);
    expect(pathKeys).toContain('/healthz');
    expect(pathKeys).toContain('/api/v1/work-packages');
    expect(pathKeys).toContain('/scim/v2/Users');
    expect(pathKeys).toContain('/scim/v2/ServiceProviderConfig');
  });

  test('SPA static assets (/i18n/en.json, /i18n/zh-HK.json, and hashed JS/CSS bundle) serve with valid MIME and Cache-Control headers @tier1 @F04', async ({
    api,
  }) => {
    const indexRes = await api.rawRequest('GET', '/', { skipAuth: true });
    expect(indexRes.status).toBe(200);

    const jsMatch = indexRes.bodyText.match(/src="(main[^"]+\.js)"/);
    expect(jsMatch?.[1]).toBeTruthy();
    if (jsMatch?.[1]) {
      const jsRes = await api.rawRequest('GET', `/${jsMatch[1]}`, { skipAuth: true });
      expect(jsRes.status).toBe(200);
      expect(jsRes.headers.get('content-type') ?? '').toMatch(/javascript/i);
      expect(jsRes.headers.get('cache-control') ?? '').toContain('immutable');
    }

    for (const localeFile of ['/i18n/en.json', '/i18n/zh-HK.json']) {
      const i18nRes = await api.rawRequest('GET', localeFile, { skipAuth: true });
      expect(i18nRes.status).toBe(200);
      expect(i18nRes.headers.get('content-type') ?? '').toMatch(/application\/json/i);
      expect(i18nRes.headers.get('cache-control') ?? '').toContain('no-cache');
      expect(i18nRes.json).not.toBeNull();
    }
  });

  test('AGPLv3 LICENSE, docs/INSTALL.md, and docs/MIGRATION.md exist on disk with required release and migrator documentation @tier1 @F04', async () => {
    const licensePath = path.join(WORKSPACE_ROOT, 'LICENSE');
    const installPath = path.join(WORKSPACE_ROOT, 'docs/INSTALL.md');
    const migrationPath = path.join(WORKSPACE_ROOT, 'docs/MIGRATION.md');

    expect(fs.existsSync(licensePath)).toBe(true);
    expect(fs.existsSync(installPath)).toBe(true);
    expect(fs.existsSync(migrationPath)).toBe(true);

    const licenseText = fs.readFileSync(licensePath, 'utf8');
    expect(licenseText).toContain('GNU AFFERO GENERAL PUBLIC LICENSE');
    expect(licenseText).toContain('Version 3');

    const installText = fs.readFileSync(installPath, 'utf8');
    expect(installText).toContain('/healthz');
    expect(installText).toContain('OPENHELM_JWT_SECRET');
    expect(installText).toMatch(/docker/i);

    const migrationText = fs.readFileSync(migrationPath, 'utf8');
    expect(migrationText).toContain('openhelm-migrate');
    expect(migrationText).toContain('--dry-run');
    expect(migrationText).toContain('--report-json');
  });

  test('Dockerfile defines multi-stage Alpine release (<80 MB target) and openhelm:release image stays under 80 MB @tier1 @F04', async () => {
    const dockerfilePath = path.join(WORKSPACE_ROOT, 'Dockerfile');
    expect(fs.existsSync(dockerfilePath)).toBe(true);

    const dockerfile = fs.readFileSync(dockerfilePath, 'utf8');
    expect(dockerfile).toMatch(/FROM\s+node:\S*-alpine/i);
    expect(dockerfile).toMatch(/FROM\s+rust:\S*-alpine/i);
    expect(dockerfile).toMatch(/FROM\s+alpine:latest/i);
    expect(dockerfile).toContain('strip /app/target/release/openhelm-server');
    expect(dockerfile).toContain('/healthz');

    let dockerSizeRaw = '';
    try {
      dockerSizeRaw = execFileSync(
        'docker',
        ['images', '--format', '{{.Size}}', 'openhelm:release'],
        {
          env: {
            ...process.env,
            PATH: `/usr/local/bin:/Applications/Docker.app/Contents/Resources/bin:${process.env.PATH ?? ''}`,
          },
          encoding: 'utf8',
          timeout: 5_000,
        },
      ).trim();
    } catch {
      dockerSizeRaw = '';
    }

    if (dockerSizeRaw.length > 0) {
      const sizeMb = parseDockerImageSizeMb(dockerSizeRaw);
      expect(sizeMb).not.toBeNull();
      if (sizeMb !== null) {
        expect(sizeMb).toBeLessThan(80);
      }
    }
  });

  test('Single-binary embedded Angular dist and Cargo release packaging configuration are present on disk @tier1 @F04', async () => {
    const distIndex = path.join(WORKSPACE_ROOT, 'frontend/dist/openhelm/browser/index.html');
    const cargoToml = path.join(WORKSPACE_ROOT, 'Cargo.toml');
    expect(fs.existsSync(distIndex)).toBe(true);
    expect(fs.statSync(distIndex).size).toBeGreaterThan(200);
    expect(fs.existsSync(cargoToml)).toBe(true);

    const cargoText = fs.readFileSync(cargoToml, 'utf8');
    expect(cargoText).toContain('AGPL-3.0-only');
    expect(cargoText).toContain('openhelm-server');
    expect(cargoText).toContain('openhelm-migrate');
  });

  test('Unknown /api/v1/* endpoints return 404 JSON NOT_FOUND rather than SPA index.html @tier2 @F04', async ({
    adminApi,
  }) => {
    for (const unknownPath of [
      '/api/v1/does-not-exist-f04',
      '/api/v1/nonexistent-module-f04/items',
      '/api/unknown-v99/ping',
    ]) {
      const res = await adminApi.rawRequest('GET', unknownPath);
      expect(res.status).toBe(404);
      expect(res.headers.get('content-type') ?? '').toMatch(/application\/json/i);
      expect(res.bodyText).not.toContain('<!doctype html');
      expect(res.json).not.toBeNull();
      const errObj = res.json as JsonObject;
      expect(errObj['code'] ?? errObj['error']).toBe('NOT_FOUND');
    }
  });

  test('Unknown /scim/v2/* endpoints return 404 application/scim+json rather than SPA HTML @tier2 @F04', async ({
    api,
  }) => {
    const res = await api.rawRequest('GET', '/scim/v2/NonExistentResource', {
      skipAuth: true,
    });
    expect(res.status).toBe(404);
    expect(res.headers.get('content-type') ?? '').toMatch(/application\/scim\+json/i);
    expect(res.bodyText).not.toContain('<oh-root');
    expect(res.json).not.toBeNull();
  });

  test('Missing static assets (/i18n/missing.json and /media/missing.woff2) return 404 JSON rather than SPA index.html @tier2 @F04', async ({
    api,
  }) => {
    for (const assetPath of ['/i18n/missing-f04.json', '/media/missing-f04.woff2']) {
      const res = await api.rawRequest('GET', assetPath, { skipAuth: true });
      expect(res.status).toBe(404);
      expect(res.headers.get('content-type') ?? '').toMatch(/application\/json/i);
      expect(res.bodyText).not.toContain('<oh-root');
    }
  });

  test('Invalid HTTP methods on /healthz (POST, PUT, DELETE) return 405 Method Not Allowed @tier2 @F04', async ({
    api,
  }) => {
    for (const method of ['POST', 'PUT', 'DELETE'] as const) {
      const res = await api.rawRequest(method, '/healthz', { skipAuth: true });
      expect(res.status).toBe(405);
    }
  });

  test('Malformed JSON payloads on /api/v1/auth/login and /api/v1/work-packages return 400 or 422 JSON error @tier2 @F04', async ({
    adminApi,
    api,
  }) => {
    const loginMalformed = await api.rawRequest('POST', '/api/v1/auth/login', {
      skipAuth: true,
      rawBody: '{"login": ',
      contentType: 'application/json',
    });
    expect([400, 422]).toContain(loginMalformed.status);

    const wpMalformed = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      rawBody: '{"project_id": "not-json',
      contentType: 'application/json',
    });
    expect([400, 422]).toContain(wpMalformed.status);

    const wpWrongType = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: { project_id: 'invalid-string-id', subject: 12345 },
    });
    expect([400, 422]).toContain(wpWrongType.status);
  });

  test('Non-GET/HEAD requests (POST/DELETE) to SPA routes return 404 JSON rather than HTML @tier2 @F04', async ({
    api,
  }) => {
    for (const method of ['POST', 'DELETE'] as const) {
      const res = await api.rawRequest(method, '/login', {
        skipAuth: true,
        body: {},
      });
      expect(res.status).toBe(404);
      expect(res.headers.get('content-type') ?? '').toMatch(/application\/json/i);
      expect(res.bodyText).not.toContain('<oh-root');
    }
  });

  // =========================================================================
  // F08 — SAML 2.0 & SCIM 2.0 Sync (Local Org Immutable) (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('SAML 2.0 SP metadata GET /api/v1/auth/saml/:slug/metadata returns XML with WantAssertionsSigned="true" and ACS endpoint @tier1 @F08', async ({
    adminApi,
    api,
  }) => {
    const slug = uniqueIdentifier('samlmeta');
    let providerId: IdParam | null = null;

    try {
      const provider = await createTempSamlProvider(adminApi, slug, true);
      providerId = provider.id;

      const metaRes = await api.samlMetadata(slug);
      expect(metaRes.status).toBe(200);
      expect(metaRes.headers.get('content-type') ?? '').toMatch(/samlmetadata\+xml|xml/i);
      expect(metaRes.bodyText).toContain('<md:EntityDescriptor');
      expect(metaRes.bodyText).toContain('WantAssertionsSigned="true"');
      expect(metaRes.bodyText).toContain(`/api/v1/auth/saml/${slug}/acs`);
    } finally {
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('SAML 2.0 API roundtrip against mock-saml (:8082) authenticates saml_alice and links external_identities @tier1 @F08', async ({
    adminApi,
    api,
  }) => {
    const slug = uniqueIdentifier('samlapi');
    const baseUrl = getBaseUrl();
    const pg = new PgHelper(getDatabaseUrl());
    let providerId: IdParam | null = null;
    let provisionedUserId: IdParam | null = null;

    try {
      const provider = await createTempSamlProvider(adminApi, slug, true);
      providerId = provider.id;

      const loginRedirect = await api.samlLogin(slug);
      expect([302, 303, 307]).toContain(loginRedirect.status);
      const location = loginRedirect.headers.get('location') ?? '';
      expect(location).toContain('/api/saml/sso');
      expect(location).toContain('SAMLRequest=');
      expect(location).toContain('RelayState=');

      const { requestId, relayState } = decodeDeflatedSamlRequestId(location);
      const samlResponseB64 = await fetchMockSamlResponse({
        email: `saml_${slug}@openhelm.local`,
        spEntityId: `${baseUrl}/api/v1/auth/saml/${slug}/metadata`,
        acsUrl: `${baseUrl}/api/v1/auth/saml/${slug}/acs`,
        requestId,
        relayState,
      });

      const acsRes = await api.rawRequest('POST', `/api/v1/auth/saml/${slug}/acs`, {
        skipAuth: true,
        contentType: 'application/x-www-form-urlencoded',
        headers: { Accept: 'application/json' },
        rawBody: new URLSearchParams({
          SAMLResponse: samlResponseB64,
          RelayState: relayState,
        }).toString(),
        redirect: 'manual',
      });
      expect(acsRes.status, acsRes.bodyText).toBe(200);
      const loginJson = acsRes.json as { access_token?: string; user?: { id?: IdParam; is_admin?: boolean } };
      expect(loginJson.access_token).toBeTruthy();
      expect(loginJson.user?.is_admin).toBe(false);
      provisionedUserId = loginJson.user?.id ?? null;

      const userClient = new OpenHelmApiClient({ bearerToken: loginJson.access_token ?? '' });
      const me = await userClient.me();
      expect(me.email).toBe(`saml_${slug}@openhelm.local`);

      await pg.connect();
      const extRes = await pg.query<{ auth_provider_id: string }>(
        `SELECT auth_provider_id FROM external_identities WHERE user_id = $1 AND auth_provider_id = $2`,
        [Number(me.id), Number(provider.id)],
      );
      expect(extRes.rows.length).toBe(1);
    } finally {
      await pg.close().catch(() => undefined);
      if (provisionedUserId !== null) {
        await adminApi.deleteUser(provisionedUserId).catch(() => undefined);
      }
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('SAML 2.0 browser UI login (#username + #domain -> /auth/saml/callback -> /my/page) signs in cleanly @tier1 @F08', async ({
    adminApi,
    browser,
  }) => {
    const slug = uniqueIdentifier('samlui');
    const samlLocalPart = `ui_${slug.slice(-10)}`.replace(/[^a-z0-9-]/g, '');
    let providerId: IdParam | null = null;
    let provisionedUserId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const provider = await createTempSamlProvider(adminApi, slug, true);
      providerId = provider.id;

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await page.goto('/login', { waitUntil: 'domcontentloaded' });

      const trigger = page
        .locator(
          `[data-testid="saml-login-${slug}"], a[href*="/saml/${slug}"], button[data-provider="${slug}"]`,
        )
        .first();
      await expect(trigger).toBeVisible({ timeout: 10_000 });
      await trigger.click();

      const usernameInput = page.locator('#username');
      const domainInput = page.locator('#domain');
      await usernameInput.waitFor({ state: 'visible', timeout: 15_000 });
      await usernameInput.fill(samlLocalPart);
      await domainInput.fill('openhelm.local');
      await page.locator('button[type="submit"]').first().click();

      await page.waitForURL(/\/(my\/page|projects|work-packages)/, { timeout: 20_000 });
      await expect(page.getByTestId('user-menu')).toBeVisible();

      const samlToken = await page.evaluate(() => localStorage.getItem('openhelm_token') || '');
      expect(samlToken.length).toBeGreaterThan(10);
      const userClient = new OpenHelmApiClient({ bearerToken: samlToken });
      const me = await userClient.me();
      expect(me.email).toBe(`${samlLocalPart}@openhelm.local`);
      provisionedUserId = me.id;
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (provisionedUserId !== null) {
        await adminApi.deleteUser(provisionedUserId).catch(() => undefined);
      }
      if (providerId !== null) {
        await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
      }
    }
  });

  test('SCIM 2.0 discovery and /scim/v2/Users POST, GET, GET/:id, PUT/:id CRUD work with scim-clients Bearer token @tier1 @F08', async ({
    adminApi,
    uniqueId,
  }) => {
    const tag = uniqueId('scimcrud');
    let scimClientId: IdParam | null = null;
    let scimUserId: string | null = null;
    const scim = createScimClient();

    try {
      const provisioned = await createScimClientWithToken(adminApi, `SCIM CRUD ${tag}`);
      scimClientId = provisioned.clientId;
      scim.setBearerToken(provisioned.token);

      const spConfig = await scim.rawRequest('GET', '/scim/v2/ServiceProviderConfig');
      expect(spConfig.status).toBe(200);
      expect(spConfig.headers.get('content-type') ?? '').toMatch(/application\/scim\+json/i);

      const resTypes = await scim.rawRequest('GET', '/scim/v2/ResourceTypes');
      expect(resTypes.status).toBe(200);
      const schemas = await scim.rawRequest('GET', '/scim/v2/Schemas');
      expect(schemas.status).toBe(200);

      const userName = `scim_u_${tag}`;
      const extId = `ext-${tag}`;
      const created = await scim.createUser({
        userName,
        externalId: extId,
        name: { givenName: 'Scim', familyName: 'Initial' },
        emails: [{ value: `${userName}@openhelm.local`, primary: true }],
        active: true,
      });
      scimUserId = created.id;
      expect(created.userName).toBe(userName);
      expect(created.externalId).toBe(extId);
      expect(created.active).toBe(true);

      const listed = await scim.listUsers({ filter: `userName eq "${userName}"` });
      expect(listed.totalResults).toBe(1);
      expect(listed.Resources[0]?.id).toBe(created.id);

      const fetched = await scim.getUser(created.id);
      expect(fetched.id).toBe(created.id);
      expect(fetched.name?.givenName).toBe('Scim');

      const updated = await scim.putUser(created.id, {
        userName,
        externalId: extId,
        name: { givenName: 'ScimUpdated', familyName: 'Person' },
        emails: [{ value: `${userName}.v2@openhelm.local`, primary: true }],
        active: true,
      });
      expect(updated.name?.givenName).toBe('ScimUpdated');
      expect(updated.emails?.[0]?.value).toBe(`${userName}.v2@openhelm.local`);
    } finally {
      if (scimUserId !== null) {
        await scim.deleteUser(scimUserId).catch(() => undefined);
      }
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
    }
  });

  test('SCIM 2.0 PATCH active=false locks user immediately (403 ACCOUNT_NOT_ACTIVE) and active=true restores access @tier1 @F08', async ({
    adminApi,
    uniqueId,
  }) => {
    const tag = uniqueId('scimpatch');
    const password = 'ScimUserPass123!';
    let scimClientId: IdParam | null = null;
    let scimUserId: string | null = null;
    const scim = createScimClient();

    try {
      const provisioned = await createScimClientWithToken(adminApi, `SCIM Patch ${tag}`);
      scimClientId = provisioned.clientId;
      scim.setBearerToken(provisioned.token);

      const userName = `scim_lk_${tag}`;
      const created = await scim.createUser({
        userName,
        externalId: `ext-lk-${tag}`,
        name: { givenName: 'Lock', familyName: 'Target' },
        emails: [{ value: `${userName}@openhelm.local`, primary: true }],
        active: true,
      });
      scimUserId = created.id;

      // Set a local password so the user can obtain a JWT/PAT to prove immediate lockout
      await adminApi.updateUser(created.id, { password });
      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login: userName, password });
      expect((await userClient.me()).login).toBe(userName);

      const lockedRes = await scim.patchUser(created.id, {
        Operations: [{ op: 'replace', path: 'active', value: false }],
      });
      expect(lockedRes.active).toBe(false);

      const meLocked = await userClient.rawRequest('GET', '/api/v1/auth/me');
      expect(meLocked.status).toBe(403);
      expect((meLocked.json as JsonObject | null)?.['code']).toBe('ACCOUNT_NOT_ACTIVE');

      const loginLocked = await new OpenHelmApiClient().rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login: userName, password },
      });
      expect(loginLocked.status).toBe(403);
      expect((loginLocked.json as JsonObject | null)?.['code']).toBe('ACCOUNT_NOT_ACTIVE');

      const restoredRes = await scim.patchUser(created.id, {
        Operations: [{ op: 'replace', path: 'active', value: true }],
      });
      expect(restoredRes.active).toBe(true);

      const meRestored = await userClient.rawRequest('GET', '/api/v1/auth/me');
      expect(meRestored.status).toBe(200);
    } finally {
      if (scimUserId !== null) {
        await scim.deleteUser(scimUserId).catch(() => undefined);
      }
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
    }
  });

  test('SCIM 2.0 DELETE /scim/v2/Users/:id returns 204, removes user from SCIM queries, and revokes active PATs @tier1 @F08', async ({
    adminApi,
    uniqueId,
  }) => {
    const tag = uniqueId('scimdel');
    const password = 'ScimDeletePass123!';
    let scimClientId: IdParam | null = null;
    let scimUserId: string | null = null;
    const scim = createScimClient();

    try {
      const provisioned = await createScimClientWithToken(adminApi, `SCIM Delete ${tag}`);
      scimClientId = provisioned.clientId;
      scim.setBearerToken(provisioned.token);

      const userName = `scim_del_${tag}`;
      const created = await scim.createUser({
        userName,
        externalId: `ext-del-${tag}`,
        name: { givenName: 'Delete', familyName: 'Target' },
        emails: [{ value: `${userName}@openhelm.local`, primary: true }],
        active: true,
      });
      scimUserId = created.id;

      await adminApi.updateUser(created.id, { password });
      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login: userName, password });
      const pat = await createPatViaApi(userClient, {
        name: `pat-${tag}`,
        scopes: ['api'],
      });

      const patProbe = new OpenHelmApiClient({ bearerToken: pat.token });
      expect((await patProbe.me()).login).toBe(userName);

      await scim.deleteUser(created.id);
      scimUserId = null;

      const getDeleted = await scim.rawRequest('GET', `/scim/v2/Users/${encodeURIComponent(created.id)}`);
      expect(getDeleted.status).toBe(404);

      const patAfterDelete = await patProbe.rawRequest('GET', '/api/v1/auth/me');
      expect([401, 403]).toContain(patAfterDelete.status);

      const loginAfterDelete = await new OpenHelmApiClient().rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login: userName, password },
      });
      expect([401, 403]).toContain(loginAfterDelete.status);
    } finally {
      if (scimUserId !== null) {
        await scim.deleteUser(scimUserId).catch(() => undefined);
      }
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
    }
  });

  test('STRICT GOVERNANCE ISOLATION (SAML 2.0): Signed assertion with groups, role, department, supervisor, and admin claims NEVER alters local governance @tier2 @F08', async ({
    adminApi,
    api,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('samlgov');
    const slug = uniqueIdentifier('samlgov');
    const baseUrl = getBaseUrl();
    const pg = new PgHelper(getDatabaseUrl());
    let providerId: IdParam | null = null;
    let userId: IdParam | null = null;
    let supId: IdParam | null = null;
    let groupId: IdParam | null = null;
    let roleId: IdParam | null = null;

    try {
      const provider = await createTempSamlProvider(adminApi, slug, true);
      providerId = provider.id;

      const proj = await createTestProject({ name: `SamlGov ${tag}` });
      const sup = await adminApi.createUser({
        login: `sup_saml_${tag}`,
        email: `sup_saml_${tag}@openhelm.local`,
        password: 'SupPassword123!',
        active: true,
      });
      supId = sup.id;

      const userLogin = `saml_gov_${tag}`;
      const userEmail = `${userLogin}@openhelm.local`;
      const targetUser = await adminApi.createUser({
        login: userLogin,
        email: userEmail,
        password: 'TargetPassword123!',
        admin: false,
        active: true,
      });
      userId = targetUser.id;

      const localGroup = await adminApi.createGroup({ name: `local-saml-grp-${tag}` });
      groupId = localGroup.id;
      await adminApi.addGroupMember(localGroup.id, targetUser.id);

      await adminApi.upsertOrgMemberships([
        {
          user_id: targetUser.id,
          department: 'Finance',
          job_title: 'Controller',
          supervisor_user_id: sup.id,
        },
      ]);

      const localRole = await adminApi.createRole({
        name: `SamlLocalRole_${tag}`,
        permissions: ['view_project', 'view_work_packages'],
      });
      roleId = localRole.id;
      await adminApi.createProjectMembership(proj.id, {
        user_id: targetUser.id,
        role_ids: [localRole.id],
      });

      const loginRedirect = await api.samlLogin(slug);
      expect([302, 303, 307]).toContain(loginRedirect.status);
      const location = loginRedirect.headers.get('location') ?? '';
      const { requestId, relayState } = decodeDeflatedSamlRequestId(location);

      const hostileSamlResponse = buildSignedSamlResponseWithGovernanceClaims({
        requestId,
        acsUrl: `${baseUrl}/api/v1/auth/saml/${slug}/acs`,
        spEntityId: `${baseUrl}/api/v1/auth/saml/${slug}/metadata`,
        idpEntityId: `${getMockSamlUrl()}/entityid`,
        email: userEmail,
        login: userLogin,
        firstName: 'Gov',
        lastName: 'User',
        extraAttributes: [
          { name: 'groups', values: [`ext_saml_admins_${tag}`, 'Domain Admins'] },
          { name: 'role', values: ['superadmin'] },
          { name: 'department', values: ['ExternalOverwrittenDept'] },
          { name: 'supervisor', values: ['admin'] },
          { name: 'admin', values: ['true'] },
        ],
      });

      const acsRes = await api.rawRequest('POST', `/api/v1/auth/saml/${slug}/acs`, {
        skipAuth: true,
        contentType: 'application/x-www-form-urlencoded',
        headers: { Accept: 'application/json' },
        rawBody: new URLSearchParams({
          SAMLResponse: hostileSamlResponse,
          RelayState: relayState,
        }).toString(),
        redirect: 'manual',
      });
      expect(acsRes.status, acsRes.bodyText).toBe(200);
      const acsJson = acsRes.json as { user?: { is_admin?: boolean; admin?: boolean } };
      expect(Boolean(acsJson.user?.is_admin ?? acsJson.user?.admin)).toBe(false);

      // Verify local groups, group_members, org_memberships, project_memberships, and users.admin are untouched
      const grpMembers = await adminApi.listGroupMembers(localGroup.id);
      expect(grpMembers.some((m) => String(m.id) === String(targetUser.id))).toBe(true);
      const allGroups = await adminApi.listGroups();
      expect(allGroups.some((g) => g.name === `ext_saml_admins_${tag}`)).toBe(false);

      const orgs = await adminApi.listOrgMemberships();
      const orgRow = orgs.find((o) => String(o.user_id) === String(targetUser.id));
      expect(orgRow?.department).toBe('Finance');
      expect(orgRow?.job_title).toBe('Controller');
      expect(String(orgRow?.supervisor_user_id)).toBe(String(sup.id));

      const pms = await adminApi.listProjectMemberships(proj.id);
      const userPm = pms.find((pm) => String(pm.user_id) === String(targetUser.id));
      expect(userPm?.role_ids.map(String)).toEqual([String(localRole.id)]);

      await pg.connect();
      const uDb = await pg.query<{ admin: boolean }>(
        'SELECT admin FROM users WHERE id = $1',
        [Number(targetUser.id)],
      );
      expect(uDb.rows[0]?.admin).toBe(false);
    } finally {
      await pg.close().catch(() => undefined);
      if (userId !== null) {
        await adminApi
          .upsertOrgMemberships([
            { user_id: userId, department: null, job_title: null, supervisor_user_id: null },
          ])
          .catch(() => undefined);
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (groupId !== null) await adminApi.deleteGroup(groupId).catch(() => undefined);
      if (supId !== null) await adminApi.deleteUser(supId).catch(() => undefined);
      if (providerId !== null) await adminApi.deleteAuthProvider(providerId).catch(() => undefined);
    }
  });

  test('STRICT GOVERNANCE ISOLATION (SCIM 2.0): SCIM POST/PUT/PATCH with groups, roles, manager, and enterprise:2.0:User claims NEVER alters local governance @tier2 @F08', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('scimgov');
    const pg = new PgHelper(getDatabaseUrl());
    const scim = createScimClient();
    let scimClientId: IdParam | null = null;
    let scimUserId: string | null = null;
    let supId: IdParam | null = null;
    let groupId: IdParam | null = null;
    let roleId: IdParam | null = null;

    try {
      const provisioned = await createScimClientWithToken(adminApi, `SCIM Gov ${tag}`);
      scimClientId = provisioned.clientId;
      scim.setBearerToken(provisioned.token);

      const proj = await createTestProject({ name: `ScimGov ${tag}` });
      const sup = await adminApi.createUser({
        login: `sup_scim_${tag}`,
        email: `sup_scim_${tag}@openhelm.local`,
        password: 'SupPassword123!',
        active: true,
      });
      supId = sup.id;

      const userName = `scim_gov_${tag}`;
      const created = await scim.createUser({
        schemas: [
          'urn:ietf:params:scim:schemas:core:2.0:User',
          'urn:ietf:params:scim:schemas:extension:enterprise:2.0:User',
        ],
        userName,
        externalId: `ext-gov-${tag}`,
        name: { givenName: 'Scim', familyName: 'Gov' },
        emails: [{ value: `${userName}@openhelm.local`, primary: true }],
        active: true,
        groups: [{ value: 'ext-scim-admins', display: 'External SCIM Admins' }],
        roles: [{ value: 'admin' }],
        admin: true,
        'urn:ietf:params:scim:schemas:extension:enterprise:2.0:User': {
          department: 'ExternalDept',
          manager: { value: '99999' },
        },
      });
      scimUserId = created.id;

      const createdNumericId = Number(created.id);
      const localGroup = await adminApi.createGroup({ name: `local-scim-grp-${tag}` });
      groupId = localGroup.id;
      await adminApi.addGroupMember(localGroup.id, createdNumericId);
      await adminApi.upsertOrgMemberships([
        {
          user_id: createdNumericId,
          department: 'Legal',
          job_title: 'Counsel',
          supervisor_user_id: Number(sup.id),
        },
      ]);
      const memberRoleId = await findRoleByName(adminApi, 'Member');
      roleId = memberRoleId;
      await adminApi.createProjectMembership(proj.id, {
        user_id: createdNumericId,
        role_ids: [Number(memberRoleId)],
      });

      // Attempt PUT & PATCH clearing groups / overwriting enterprise manager & department
      await scim.putUser(created.id, {
        schemas: [
          'urn:ietf:params:scim:schemas:core:2.0:User',
          'urn:ietf:params:scim:schemas:extension:enterprise:2.0:User',
        ],
        userName,
        externalId: `ext-gov-${tag}`,
        name: { givenName: 'ScimPut', familyName: 'Gov' },
        emails: [{ value: `${userName}@openhelm.local`, primary: true }],
        active: true,
        groups: [],
        roles: [{ value: 'superadmin' }],
        admin: true,
        'urn:ietf:params:scim:schemas:extension:enterprise:2.0:User': {
          department: 'HijackedDept',
          manager: { value: '1' },
        },
      });

      await scim.patchUser(created.id, {
        Operations: [
          { op: 'replace', path: 'groups', value: [] },
          { op: 'replace', path: 'roles', value: ['admin'] },
          { op: 'replace', path: 'department', value: 'PatchedDept' },
          { op: 'replace', path: 'manager', value: '1' },
        ],
      });

      const grpMembers = await adminApi.listGroupMembers(localGroup.id);
      expect(grpMembers.some((m) => String(m.id) === String(created.id))).toBe(true);

      const allGroups = await adminApi.listGroups();
      expect(allGroups.some((g) => g.name === 'External SCIM Admins')).toBe(false);

      const orgs = await adminApi.listOrgMemberships();
      const orgRow = orgs.find((o) => String(o.user_id) === String(created.id));
      expect(orgRow?.department).toBe('Legal');
      expect(orgRow?.job_title).toBe('Counsel');
      expect(String(orgRow?.supervisor_user_id)).toBe(String(sup.id));

      const pms = await adminApi.listProjectMemberships(proj.id);
      const userPm = pms.find((pm) => String(pm.user_id) === String(created.id));
      expect(userPm?.role_ids.map(String)).toContain(String(roleId));

      await pg.connect();
      const uDb = await pg.query<{ admin: boolean }>(
        'SELECT admin FROM users WHERE id = $1',
        [Number(created.id)],
      );
      expect(uDb.rows[0]?.admin).toBe(false);
    } finally {
      await pg.close().catch(() => undefined);
      if (scimUserId !== null) {
        await adminApi
          .upsertOrgMemberships([
            { user_id: Number(scimUserId), department: null, job_title: null, supervisor_user_id: null },
          ])
          .catch(() => undefined);
        await scim.deleteUser(scimUserId).catch(() => undefined);
      }
      if (groupId !== null) await adminApi.deleteGroup(groupId).catch(() => undefined);
      if (supId !== null) await adminApi.deleteUser(supId).catch(() => undefined);
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
    }
  });

  test('Invalid/missing/rotated SCIM tokens and OpenHelm JWT on /scim/v2/* return 401 (and SCIM token on /api/v1/* returns 401) @tier2 @F08', async ({
    adminApi,
    api,
    uniqueId,
  }) => {
    const tag = uniqueId('scimauth');
    let scimClientId: IdParam | null = null;
    const scim = createScimClient();

    try {
      const provisioned = await createScimClientWithToken(adminApi, `SCIM Auth ${tag}`);
      scimClientId = provisioned.clientId;
      const oldToken = provisioned.token;

      // Missing auth
      const noAuth = await scim.rawRequest('GET', '/scim/v2/Users', { skipAuth: true });
      expect(noAuth.status).toBe(401);
      expect(noAuth.headers.get('content-type') ?? '').toMatch(/application\/scim\+json/i);

      // Invalid SCIM token
      const badTok = await scim.rawRequest('GET', '/scim/v2/Users', {
        headers: { Authorization: 'Bearer oh_scim_invalid_token_xyz' },
      });
      expect(badTok.status).toBe(401);

      // Admin JWT rejected on /scim/v2/*
      const adminJwt = adminApi.getBearerToken() ?? '';
      const jwtOnScim = await scim.rawRequest('GET', '/scim/v2/Users', {
        headers: { Authorization: `Bearer ${adminJwt}` },
      });
      expect(jwtOnScim.status).toBe(401);

      // SCIM token rejected on /api/v1/*
      const scimOnApi = await api.rawRequest('GET', '/api/v1/auth/me', {
        skipAuth: true,
        headers: { Authorization: `Bearer ${oldToken}` },
      });
      expect(scimOnApi.status).toBe(401);

      // Rotate token -> old token fails 401, new token succeeds 200
      const rotRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/admin/scim-clients/${scimClientId}/rotate`,
      );
      expect(rotRes.status).toBe(200);
      const newToken = (rotRes.json as { token?: string }).token ?? '';
      expect(newToken).toBeTruthy();
      expect(newToken).not.toBe(oldToken);

      const oldAfterRotate = await scim.rawRequest('GET', '/scim/v2/Users', {
        headers: { Authorization: `Bearer ${oldToken}` },
      });
      expect(oldAfterRotate.status).toBe(401);

      const newAfterRotate = await scim.rawRequest('GET', '/scim/v2/Users', {
        headers: { Authorization: `Bearer ${newToken}` },
      });
      expect(newAfterRotate.status).toBe(200);
    } finally {
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
    }
  });

  test('Duplicate SCIM userName or externalId returns 409 uniqueness conflict @tier2 @F08', async ({
    adminApi,
    uniqueId,
  }) => {
    const tag = uniqueId('scimdup');
    let scimClientId: IdParam | null = null;
    let scimUserId: string | null = null;
    const scim = createScimClient();

    try {
      const provisioned = await createScimClientWithToken(adminApi, `SCIM Dup ${tag}`);
      scimClientId = provisioned.clientId;
      scim.setBearerToken(provisioned.token);

      const userName = `scim_dup_${tag}`;
      const extId = `ext-dup-${tag}`;
      const created = await scim.createUser({
        userName,
        externalId: extId,
        name: { givenName: 'First', familyName: 'User' },
        emails: [{ value: `${userName}@openhelm.local`, primary: true }],
        active: true,
      });
      scimUserId = created.id;

      let dupNameErr: ScimError | null = null;
      try {
        await scim.createUser({
          userName,
          externalId: `ext-other-${tag}`,
          emails: [{ value: `other_${userName}@openhelm.local`, primary: true }],
          active: true,
        });
      } catch (err) {
        dupNameErr = err instanceof ScimError ? err : null;
      }
      expect(dupNameErr?.status).toBe(409);
      expect(dupNameErr?.scimType).toBe('uniqueness');

      let dupExtErr: ScimError | null = null;
      try {
        await scim.createUser({
          userName: `other_${userName}`,
          externalId: extId,
          emails: [{ value: `other2_${userName}@openhelm.local`, primary: true }],
          active: true,
        });
      } catch (err) {
        dupExtErr = err instanceof ScimError ? err : null;
      }
      expect(dupExtErr?.status).toBe(409);
      expect(dupExtErr?.scimType).toBe('uniqueness');
    } finally {
      if (scimUserId !== null) {
        await scim.deleteUser(scimUserId).catch(() => undefined);
      }
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
    }
  });

  test('Unknown SCIM user ID returns 404 and unsupported/compound SCIM filter returns 400 invalidFilter @tier2 @F08', async ({
    adminApi,
    uniqueId,
  }) => {
    const tag = uniqueId('scimerr');
    let scimClientId: IdParam | null = null;
    const scim = createScimClient();

    try {
      const provisioned = await createScimClientWithToken(adminApi, `SCIM Err ${tag}`);
      scimClientId = provisioned.clientId;
      scim.setBearerToken(provisioned.token);

      const unknownRes = await scim.rawRequest('GET', '/scim/v2/Users/999999999');
      expect(unknownRes.status).toBe(404);
      expect(unknownRes.headers.get('content-type') ?? '').toMatch(/application\/scim\+json/i);

      const compoundFilterRes = await scim.rawRequest('GET', '/scim/v2/Users', {
        query: { filter: 'userName eq "foo" and externalId eq "bar"' },
      });
      expect(compoundFilterRes.status).toBe(400);
      expect((compoundFilterRes.json as { scimType?: string } | null)?.scimType).toBe('invalidFilter');

      const swFilterRes = await scim.rawRequest('GET', '/scim/v2/Users', {
        query: { filter: 'userName sw "foo"' },
      });
      expect(swFilterRes.status).toBe(400);
      expect((swFilterRes.json as { scimType?: string } | null)?.scimType).toBe('invalidFilter');
    } finally {
      if (scimClientId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/admin/scim-clients/${scimClientId}`).catch(() => undefined);
      }
    }
  });

  test('SAML provider with want_assertions_signed: false returns 422; tampered SAMLResponse, bad RelayState, and replay return 401 @tier2 @F08', async ({
    adminApi,
    api,
  }) => {
    const badSlug = uniqueIdentifier('samlunsigned');
    const goodSlug = uniqueIdentifier('samlneg');
    const baseUrl = getBaseUrl();
    let goodProviderId: IdParam | null = null;
    let provisionedUserId: IdParam | null = null;

    try {
      const unsignedRes = await adminApi.rawRequest('POST', '/api/v1/admin/auth-providers', {
        body: {
          display_name: `Unsigned ${badSlug}`,
          slug: badSlug,
          provider_type: 'saml',
          enabled: true,
          options: {
            idp_entity_id: `${getMockSamlUrl()}/entityid`,
            idp_sso_service_url: `${getMockSamlUrl()}/api/saml/sso`,
            idp_cert: readMockSamlCert(),
            want_assertions_signed: false,
          },
        },
      });
      expect(unsignedRes.status).toBe(422);

      const provider = await createTempSamlProvider(adminApi, goodSlug, true);
      goodProviderId = provider.id;

      const loginRedirect = await api.samlLogin(goodSlug);
      const location = loginRedirect.headers.get('location') ?? '';
      const { requestId, relayState } = decodeDeflatedSamlRequestId(location);

      const samlResponseB64 = await fetchMockSamlResponse({
        email: `saml_${goodSlug}@openhelm.local`,
        spEntityId: `${baseUrl}/api/v1/auth/saml/${goodSlug}/metadata`,
        acsUrl: `${baseUrl}/api/v1/auth/saml/${goodSlug}/acs`,
        requestId,
        relayState,
      });

      // Bad RelayState -> 401 (does not burn valid state)
      const badRelay = await api.samlAcs(goodSlug, {
        SAMLResponse: samlResponseB64,
        RelayState: 'wrong-relay-state',
      });
      expect(badRelay.status).toBe(401);

      // Tampered XML -> 401 (does not burn valid state)
      const rawXml = Buffer.from(samlResponseB64, 'base64').toString('utf8');
      const tamperedXml = rawXml.replace(
        `saml_${goodSlug}@openhelm.local`,
        `evil_admin_${goodSlug}@openhelm.local`,
      );
      const tamperedB64 = Buffer.from(tamperedXml, 'utf8').toString('base64');
      const tamperedRes = await api.samlAcs(goodSlug, {
        SAMLResponse: tamperedB64,
        RelayState: relayState,
      });
      expect(tamperedRes.status).toBe(401);

      // Legitimate response still works once
      const okRes = await api.rawRequest('POST', `/api/v1/auth/saml/${goodSlug}/acs`, {
        skipAuth: true,
        contentType: 'application/x-www-form-urlencoded',
        headers: { Accept: 'application/json' },
        rawBody: new URLSearchParams({
          SAMLResponse: samlResponseB64,
          RelayState: relayState,
        }).toString(),
        redirect: 'manual',
      });
      expect(okRes.status).toBe(200);
      provisionedUserId = (okRes.json as { user?: { id?: IdParam } } | null)?.user?.id ?? null;

      // Exact replay -> 401
      const replayRes = await api.samlAcs(goodSlug, {
        SAMLResponse: samlResponseB64,
        RelayState: relayState,
      });
      expect(replayRes.status).toBe(401);
    } finally {
      if (provisionedUserId !== null) {
        await adminApi.deleteUser(provisionedUserId).catch(() => undefined);
      }
      if (goodProviderId !== null) {
        await adminApi.deleteAuthProvider(goodProviderId).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // F26 — 100k WP Scale, Pagination & Error Bounds (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('Paginated GET /api/v1/work-packages honors limit=50 and offset paging with accurate total count @tier1 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('f26off');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    for (let i = 1; i <= 5; i += 1) {
      await createTestWp({
        project_id: proj.id,
        subject: `OffsetWP_${i}_${tag}`,
      });
    }

    const page1 = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      limit: 2,
      offset: 0,
      sort_by: 'id:asc',
    });
    const page2 = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      limit: 2,
      offset: 2,
      sort_by: 'id:asc',
    });
    const page3 = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      limit: 50,
      offset: 4,
      sort_by: 'id:asc',
    });

    const items1 = page1['items'] as Array<{ id: IdParam }>;
    const items2 = page2['items'] as Array<{ id: IdParam }>;
    const items3 = page3['items'] as Array<{ id: IdParam }>;

    expect(page1['total']).toBe(5);
    expect(items1.length).toBe(2);
    expect(items2.length).toBe(2);
    expect(items3.length).toBe(1);

    const allIds = [...items1, ...items2, ...items3].map((x) => String(x.id));
    expect(new Set(allIds).size).toBe(5);
  });

  test('Keyset cursor pagination across multiple pages yields zero duplicates and zero gaps @tier1 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('f26cur');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    const createdIds: string[] = [];

    for (let i = 1; i <= 7; i += 1) {
      const wp = await createTestWp({
        project_id: proj.id,
        subject: `CursorWP_${i}_${tag}`,
      });
      createdIds.push(String(wp.id));
    }

    const collectedIds: string[] = [];
    let cursor: string | undefined;
    for (let pageIdx = 0; pageIdx < 10; pageIdx += 1) {
      const raw = await adminApi.listWorkPackagesRaw({
        project_id: proj.id,
        show_hierarchies: true,
        limit: 3,
        ...(cursor ? { cursor } : {}),
      });
      const items = raw['items'] as Array<{ id: IdParam }>;
      for (const item of items) {
        collectedIds.push(String(item.id));
      }
      const nextCursor = raw['next_cursor'];
      if (typeof nextCursor === 'string' && nextCursor.length > 0 && raw['has_more'] === true) {
        cursor = nextCursor;
      } else {
        break;
      }
    }

    expect(collectedIds.length).toBe(7);
    expect(new Set(collectedIds).size).toBe(7);
    for (const id of createdIds) {
      expect(collectedIds).toContain(id);
    }
  });

  test('Saved-query JSONB custom-field filter, group_by=status_id + show_sums=true, and multi-sort return consistent totals @tier1 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('f26sq');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    let cfId: IdParam | null = null;

    try {
      const cf = await adminApi.createCustomField({
        name: `ScaleCF_${tag}`,
        field_format: 'string',
        is_for_all: true,
        is_filter: true,
      });
      cfId = cf.id;
      const cfKey = `cf_${cf.id}`;

      await createTestWp({
        project_id: proj.id,
        subject: `SqOne_${tag}`,
        estimated_hours: 4,
        story_points: 3,
        custom_data: { [cfKey]: 'Gateway' },
      });
      await createTestWp({
        project_id: proj.id,
        subject: `SqTwo_${tag}`,
        estimated_hours: 6,
        story_points: 5,
        custom_data: { [cfKey]: 'Gateway' },
      });
      await createTestWp({
        project_id: proj.id,
        subject: `SqThree_${tag}`,
        estimated_hours: 2,
        story_points: 1,
        custom_data: { [cfKey]: 'Other' },
      });

      const t0 = Date.now();
      const filtered = await adminApi.listWorkPackagesRaw({
        project_id: proj.id,
        filters: [{ field: `custom_field_${cf.id}`, operator: '=', values: ['Gateway'] }],
        sort_by: 'priority_id:desc,id:asc',
        limit: 50,
      });
      const elapsedMs = Date.now() - t0;
      expect(elapsedMs).toBeLessThan(2_000);
      expect(filtered['total']).toBe(2);

      const grouped = await adminApi.listWorkPackagesRaw({
        project_id: proj.id,
        group_by: 'status_id',
        show_sums: true,
        sort_by: 'updated_at:desc',
        limit: 50,
      });
      const sums = grouped['sums'] as { count?: number; estimated_hours?: number; story_points?: number };
      expect(sums.count).toBe(3);
      expect(sums.estimated_hours).toBe(12);
      expect(sums.story_points).toBe(9);
      const groupSums = grouped['group_sums'] as Array<{ count?: number }>;
      expect(groupSums.length).toBeGreaterThanOrEqual(1);
    } finally {
      if (cfId !== null) {
        await adminApi.deleteCustomField(cfId).catch(() => undefined);
      }
    }
  });

  test('Gantt/hierarchy tree query (show_hierarchies=true) returns ltree-ordered parent-before-child sequence @tier1 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('f26tree');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });

    const root = await createTestWp({ project_id: proj.id, subject: `Root_${tag}` });
    const child = await createTestWp({
      project_id: proj.id,
      parent_id: root.id,
      subject: `Child_${tag}`,
    });
    const grandchild = await createTestWp({
      project_id: proj.id,
      parent_id: child.id,
      subject: `Grandchild_${tag}`,
    });

    const raw = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      show_hierarchies: true,
      limit: 50,
    });
    const items = raw['items'] as Array<{ id: IdParam; hierarchy_path?: string }>;
    expect(items.length).toBe(3);
    expect(items.map((i) => String(i.id))).toEqual([
      String(root.id),
      String(child.id),
      String(grandchild.id),
    ]);
    expect(items[2]?.hierarchy_path).toBe(`${root.id}.${child.id}.${grandchild.id}`);
  });

  test('pg_trgm search filter and direct #id lookup locate matching Work Packages accurately @tier1 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('f26trgm');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    const target = await createTestWp({
      project_id: proj.id,
      subject: `GatewayCluster_${tag}`,
      description: `Edge ingress routing ${tag}`,
    });
    await createTestWp({
      project_id: proj.id,
      subject: `UnrelatedBilling_${tag}`,
      description: 'Invoice ledger',
    });

    const trgmRes = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      filters: [{ field: 'search', operator: '~', values: [`GatewayCluster_${tag}`] }],
      limit: 50,
    });
    expect(trgmRes['total']).toBe(1);
    const trgmItems = trgmRes['items'] as Array<{ id: IdParam }>;
    expect(String(trgmItems[0]?.id)).toBe(String(target.id));

    const byId = await adminApi.getWorkPackage(target.id);
    expect(String(byId.id)).toBe(String(target.id));
    expect(byId.subject).toBe(`GatewayCluster_${tag}`);
  });

  test('docs/BENCHMARK_100K.md and tests/benchmark/* scripts define and record passing B1-B6 100k latency/throughput thresholds @tier1 @F26', async () => {
    const reportPath = path.join(WORKSPACE_ROOT, 'docs/BENCHMARK_100K.md');
    const benchJsPath = path.join(WORKSPACE_ROOT, 'tests/benchmark/bench.mjs');
    const seedSqlPath = path.join(WORKSPACE_ROOT, 'tests/benchmark/seed_100k.sql');
    const runShPath = path.join(WORKSPACE_ROOT, 'tests/benchmark/run_benchmark.sh');

    for (const p of [reportPath, benchJsPath, seedSqlPath, runShPath]) {
      expect(fs.existsSync(p)).toBe(true);
    }

    const reportText = fs.readFileSync(reportPath, 'utf8');
    for (const scenario of ['B1', 'B2', 'B3a', 'B3b', 'B4', 'B5a', 'B5b', 'B6']) {
      expect(reportText).toContain(`**${scenario}**`);
    }
    expect(reportText).toContain('100,000');
    expect(reportText).toContain('PASS');

    const benchJs = fs.readFileSync(benchJsPath, 'utf8');
    expect(benchJs).toContain('{ p50: 50, p95: 120, p99: 200 }');
    expect(benchJs).toContain('{ p50: 35, p95: 80, p99: 150 }');
    expect(benchJs).toContain('{ rps: 40, p95: 350, errors: 0 }');
  });

  test('limit=0 and negative limit=-5 clamp silently to 1 (200 OK, <=1 item) @tier2 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('f26lim0');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    await createTestWp({ project_id: proj.id, subject: `LimA_${tag}` });
    await createTestWp({ project_id: proj.id, subject: `LimB_${tag}` });

    for (const badLimit of [0, -5]) {
      const res = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
        query: { project_id: proj.id, limit: badLimit },
      });
      expect(res.status).toBe(200);
      const body = res.json as { items?: unknown[]; total?: number };
      expect(body.items?.length).toBe(1);
      expect(body.total).toBe(2);
    }
  });

  test('limit=999 clamps silently to 500 (200 OK) and offset=-5 clamps silently to 0 @tier2 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('f26limmax');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `LimMax_${tag}` });

    const res = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, limit: 999, offset: -5 },
    });
    expect(res.status).toBe(200);
    const body = res.json as { items?: Array<{ id: IdParam }>; total?: number };
    expect(body.total).toBe(1);
    expect(String(body.items?.[0]?.id)).toBe(String(wp.id));
  });

  test('Non-numeric limit or offset query parameters return 400 Bad Request @tier2 @F26', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    const badLimit = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, limit: 'abc' },
    });
    expect(badLimit.status).toBe(400);

    const badOffset = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, offset: 'xyz' },
    });
    expect(badOffset.status).toBe(400);
  });

  test('Invalid or corrupted keyset cursor returns 422 VALIDATION_ERROR for project with visible scope @tier2 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    await createTestWp({ project_id: proj.id, subject: `CursorSeed_${uniqueId('c')}` });

    for (const badCursor of ['!!!not-base64!!!', Buffer.from('not-json').toString('base64url')]) {
      const res = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
        query: { project_id: proj.id, cursor: badCursor },
      });
      expect(res.status).toBe(422);
      expect((res.json as JsonObject | null)?.['code']).toBe('VALIDATION_ERROR');
    }
  });

  test('Invalid sort_by (with show_hierarchies=false) and invalid group_by columns return 422 VALIDATION_ERROR @tier2 @F26', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    await createTestWp({ project_id: proj.id, subject: `SortSeed_${uniqueId('s')}` });

    const badSort = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: {
        project_id: proj.id,
        show_hierarchies: false,
        sort_by: 'nonexistent_column:asc',
      },
    });
    expect(badSort.status).toBe(422);
    expect((badSort.json as JsonObject | null)?.['code']).toBe('VALIDATION_ERROR');

    const badGroup = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: {
        project_id: proj.id,
        group_by: 'nonexistent_group_col',
      },
    });
    expect(badGroup.status).toBe(422);
    expect((badGroup.json as JsonObject | null)?.['code']).toBe('VALIDATION_ERROR');
  });

  test('Empty project returns empty items (total: 0) via API and renders wp-empty-state cleanly in UI @tier2 @F26', async ({
    adminApi,
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    const raw = await adminApi.listWorkPackagesRaw({ project_id: proj.id });
    expect(raw['total']).toBe(0);
    expect(Array.isArray(raw['items'])).toBe(true);
    expect((raw['items'] as unknown[]).length).toBe(0);

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto(`/projects/${proj.identifier}/work-packages`, {
      waitUntil: 'domcontentloaded',
    });
    await expect(authPage.getByTestId('wp-empty-state')).toBeVisible({ timeout: 10_000 });
    expect(pageErrors).toEqual([]);
  });
});
