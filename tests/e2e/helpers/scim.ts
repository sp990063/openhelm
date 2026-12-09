import type { HttpMethod, QueryParams } from './api';

export interface ScimName {
  formatted?: string;
  familyName?: string;
  givenName?: string;
}

export interface ScimEmail {
  value: string;
  type?: string;
  primary?: boolean;
}

export interface ScimUserInput {
  schemas?: string[];
  externalId?: string;
  userName: string;
  name?: ScimName;
  displayName?: string;
  emails?: ScimEmail[];
  active?: boolean;
  [key: string]: unknown;
}

export interface ScimUserResource extends ScimUserInput {
  id: string;
  meta?: {
    resourceType?: string;
    created?: string;
    lastModified?: string;
    location?: string;
    [key: string]: unknown;
  };
}

export interface ScimListParams {
  filter?: string;
  startIndex?: number;
  count?: number;
}

export interface ScimListResponse<T = ScimUserResource> {
  schemas: string[];
  totalResults: number;
  startIndex?: number;
  itemsPerPage?: number;
  Resources: T[];
}

export interface ScimPatchOperation {
  op: 'add' | 'replace' | 'remove';
  path?: string;
  value?: unknown;
}

export interface ScimPatchOpRequest {
  schemas?: string[];
  Operations: ScimPatchOperation[];
}

export interface ScimRawResponse {
  status: number;
  ok: boolean;
  headers: Headers;
  bodyText: string;
  json: unknown | null;
}

export class ScimError extends Error {
  readonly status: number;
  readonly scimType?: string;
  readonly detail?: string;
  readonly bodyText: string;
  readonly json: unknown | null;

  constructor(method: HttpMethod, path: string, response: ScimRawResponse) {
    const obj =
      response.json && typeof response.json === 'object'
        ? (response.json as Record<string, unknown>)
        : null;
    const scimType = typeof obj?.['scimType'] === 'string' ? obj['scimType'] : undefined;
    const detail = typeof obj?.['detail'] === 'string' ? obj['detail'] : undefined;
    const msgSuffix = detail ?? response.bodyText.slice(0, 300);

    super(`SCIM ${method} ${path} failed (${response.status}): ${msgSuffix}`);
    this.name = 'ScimError';
    this.status = response.status;
    this.scimType = scimType;
    this.detail = detail;
    this.bodyText = response.bodyText;
    this.json = response.json;
  }
}

export interface ScimClientOptions {
  baseUrl?: string;
  bearerToken?: string;
  timeoutMs?: number;
}

const SCIM_USER_SCHEMA = 'urn:ietf:params:scim:schemas:core:2.0:User';
const SCIM_PATCH_SCHEMA = 'urn:ietf:params:scim:api:messages:2.0:PatchOp';

function normalizeBaseUrl(raw?: string): string {
  const chosen = raw ?? process.env.OPENHELM_BASE_URL ?? 'http://localhost:8080';
  return chosen.replace(/\/+$/, '');
}

export class ScimClient {
  readonly baseUrl: string;
  private bearerToken: string | null;
  private readonly timeoutMs: number;

  constructor(options?: ScimClientOptions) {
    this.baseUrl = normalizeBaseUrl(options?.baseUrl);
    this.bearerToken = options?.bearerToken ?? process.env.OPENHELM_SCIM_TOKEN ?? null;
    this.timeoutMs = options?.timeoutMs ?? 30_000;
  }

  setBearerToken(token: string | null): void {
    this.bearerToken = token;
  }

  getBearerToken(): string | null {
    return this.bearerToken;
  }

  async rawRequest(
    method: HttpMethod,
    path: string,
    options?: {
      query?: QueryParams;
      headers?: Record<string, string>;
      body?: unknown;
      skipAuth?: boolean;
    },
  ): Promise<ScimRawResponse> {
    const normalizedPath = path.startsWith('/') ? path : `/${path}`;
    const url = new URL(`${this.baseUrl}${normalizedPath}`);
    if (options?.query) {
      for (const [k, v] of Object.entries(options.query)) {
        if (v !== undefined && v !== null) {
          url.searchParams.set(k, String(v));
        }
      }
    }

    const headers: Record<string, string> = {
      Accept: 'application/scim+json, application/json',
      ...(options?.headers ?? {}),
    };

    if (
      !options?.skipAuth &&
      this.bearerToken &&
      !headers['Authorization'] &&
      !headers['authorization']
    ) {
      headers['Authorization'] = `Bearer ${this.bearerToken}`;
    }

    let body: string | undefined;
    if (options?.body !== undefined) {
      headers['Content-Type'] = headers['Content-Type'] ?? 'application/scim+json';
      body = JSON.stringify(options.body);
    }

    const res = await fetch(url.toString(), {
      method,
      headers,
      body,
      signal: AbortSignal.timeout(this.timeoutMs),
    });

    const bodyText = await res.text();
    let json: unknown | null = null;
    if (bodyText.trim().length > 0) {
      try {
        json = JSON.parse(bodyText) as unknown;
      } catch {
        json = null;
      }
    }

    return {
      status: res.status,
      ok: res.ok,
      headers: res.headers,
      bodyText,
      json,
    };
  }

  private async requestScim<T>(
    method: HttpMethod,
    path: string,
    options?: {
      query?: QueryParams;
      body?: unknown;
    },
  ): Promise<T> {
    const res = await this.rawRequest(method, path, options);
    if (!res.ok) {
      throw new ScimError(method, path, res);
    }
    if (res.status === 204 || res.bodyText.trim() === '') {
      return undefined as T;
    }
    return res.json as T;
  }

  async listUsers(params?: ScimListParams): Promise<ScimListResponse<ScimUserResource>> {
    return this.requestScim<ScimListResponse<ScimUserResource>>('GET', '/scim/v2/Users', {
      query: params
        ? {
            filter: params.filter,
            startIndex: params.startIndex,
            count: params.count,
          }
        : undefined,
    });
  }

  async createUser(user: ScimUserInput): Promise<ScimUserResource> {
    const payload: ScimUserInput = {
      schemas: user.schemas ?? [SCIM_USER_SCHEMA],
      ...user,
    };
    return this.requestScim<ScimUserResource>('POST', '/scim/v2/Users', {
      body: payload,
    });
  }

  async getUser(id: string): Promise<ScimUserResource> {
    return this.requestScim<ScimUserResource>(
      'GET',
      `/scim/v2/Users/${encodeURIComponent(id)}`,
    );
  }

  async putUser(id: string, user: ScimUserInput): Promise<ScimUserResource> {
    const payload: ScimUserInput = {
      schemas: user.schemas ?? [SCIM_USER_SCHEMA],
      ...user,
    };
    return this.requestScim<ScimUserResource>(
      'PUT',
      `/scim/v2/Users/${encodeURIComponent(id)}`,
      { body: payload },
    );
  }

  async patchUser(id: string, patch: ScimPatchOpRequest): Promise<ScimUserResource> {
    const payload: ScimPatchOpRequest = {
      schemas: patch.schemas ?? [SCIM_PATCH_SCHEMA],
      Operations: patch.Operations,
    };
    return this.requestScim<ScimUserResource>(
      'PATCH',
      `/scim/v2/Users/${encodeURIComponent(id)}`,
      { body: payload },
    );
  }

  async deleteUser(id: string): Promise<void> {
    await this.requestScim<void>('DELETE', `/scim/v2/Users/${encodeURIComponent(id)}`);
  }
}

export function createScimClient(options?: ScimClientOptions): ScimClient {
  return new ScimClient(options);
}
