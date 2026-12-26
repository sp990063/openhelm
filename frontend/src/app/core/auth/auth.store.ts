import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { computed, inject, Injectable, signal } from '@angular/core';
import { Router } from '@angular/router';
import { catchError, firstValueFrom, of, tap } from 'rxjs';
import { I18nService } from '../i18n/i18n.service';
import { ApiErrorResponse } from '../models/api.models';
import {
  LdapLoginRequest,
  LoginRequest,
  LoginResponse,
  MeResponse,
  OidcAuthorizeJsonResponse,
  PublicAuthProviderDto,
} from '../models/auth.models';
import { TokenStorageService } from './token-storage.service';

export { TOKEN_STORAGE_KEY } from './token-storage.service';
export const OIDC_SLUG_STORAGE_KEY = 'openhelm_oidc_slug';

@Injectable({ providedIn: 'root' })
export class AuthStore {
  private readonly http = inject(HttpClient);
  private readonly router = inject(Router);
  private readonly i18n = inject(I18nService);
  private readonly storage = inject(TokenStorageService);

  private readonly _loading = signal<boolean>(false);
  private readonly _initialized = signal<boolean>(false);
  private readonly _totpRequired = signal<boolean>(false);

  readonly token = this.storage.token;
  readonly user = this.storage.user;
  readonly loading = this._loading.asReadonly();
  readonly initialized = this._initialized.asReadonly();
  readonly totpRequired = this._totpRequired.asReadonly();

  readonly isAuthenticated = computed(() => !!this.token() && !!this.user());
  readonly isAdmin = computed(() => this.user()?.is_admin === true);
  readonly displayName = computed(() => {
    const u = this.user();
    if (!u) {
      return '';
    }
    const full = `${u.firstname} ${u.lastname}`.trim();
    return full || u.login;
  });

  async bootstrap(): Promise<void> {
    const tok = this.token();
    if (!tok) {
      this._initialized.set(true);
      return;
    }
    try {
      await this.loadMe();
    } catch {
      this.clearSession();
    } finally {
      this._initialized.set(true);
    }
  }

  async loadMe(): Promise<MeResponse> {
    const me = await firstValueFrom(this.http.get<MeResponse>('/api/v1/auth/me'));
    this.storage.setUser(me);
    this.i18n.syncFromUserProfile(me.language);
    return me;
  }

  async fetchPublicProviders(): Promise<PublicAuthProviderDto[]> {
    return firstValueFrom(
      this.http
        .get<PublicAuthProviderDto[]>('/api/v1/auth/providers')
        .pipe(catchError(() => of([]))),
    );
  }

  async login(req: LoginRequest): Promise<MeResponse> {
    this._loading.set(true);
    try {
      const resp = await firstValueFrom(
        this.http.post<LoginResponse>('/api/v1/auth/login', req),
      );
      this._totpRequired.set(false);
      this.setToken(resp.access_token);
      return await this.loadMe();
    } catch (err) {
      if (err instanceof HttpErrorResponse && err.status === 401) {
        const body = err.error as Partial<ApiErrorResponse> | null;
        if (body?.code === 'TOTP_REQUIRED' || body?.totp_required === true) {
          this._totpRequired.set(true);
        }
      }
      throw err;
    } finally {
      this._loading.set(false);
    }
  }

  /** Always resolves (server never reveals whether the account exists). */
  async requestPasswordReset(login: string): Promise<void> {
    await firstValueFrom(
      this.http.post('/api/v1/auth/password-reset/request', { login }),
    );
  }

  async confirmPasswordReset(token: string, newPassword: string): Promise<void> {
    await firstValueFrom(
      this.http.post('/api/v1/auth/password-reset/confirm', {
        token,
        new_password: newPassword,
      }),
    );
  }

  async loginLdap(req: LdapLoginRequest): Promise<MeResponse> {
    this._loading.set(true);
    try {
      const resp = await firstValueFrom(
        this.http.post<LoginResponse>('/api/v1/auth/ldap/login', req),
      );
      this._totpRequired.set(false);
      this.setToken(resp.access_token);
      return await this.loadMe();
    } finally {
      this._loading.set(false);
    }
  }

  async startOidcLogin(slug: string): Promise<string> {
    try {
      sessionStorage.setItem(OIDC_SLUG_STORAGE_KEY, slug);
    } catch {
      // Ignore storage errors
    }
    const redirectUri = `${window.location.origin}/auth/oidc/callback`;
    const res = await firstValueFrom(
      this.http.get<OidcAuthorizeJsonResponse>(`/api/v1/auth/oidc/${encodeURIComponent(slug)}/login`, {
        params: {
          mode: 'json',
          redirect_uri: redirectUri,
        },
      }),
    );
    return res.authorization_url;
  }

  async completeOidcCallback(code: string, state: string, explicitSlug?: string | null): Promise<MeResponse> {
    let slug = explicitSlug?.trim() || '';
    if (!slug) {
      try {
        slug = sessionStorage.getItem(OIDC_SLUG_STORAGE_KEY) || '';
      } catch {
        slug = '';
      }
    }
    if (!slug) {
      throw new Error('Missing OIDC provider slug');
    }
    this._loading.set(true);
    try {
      const resp = await firstValueFrom(
        this.http.get<LoginResponse>(`/api/v1/auth/oidc/${encodeURIComponent(slug)}/callback`, {
          params: { code, state },
        }),
      );
      try {
        sessionStorage.removeItem(OIDC_SLUG_STORAGE_KEY);
      } catch {
        // Ignore
      }
      this.setToken(resp.access_token);
      return await this.loadMe();
    } finally {
      this._loading.set(false);
    }
  }

  resetTotpStep(): void {
    this._totpRequired.set(false);
  }

  setToken(token: string): void {
    this.storage.setToken(token);
  }

  clearSession(): void {
    this.storage.clear();
    this._totpRequired.set(false);
  }

  async logout(): Promise<void> {
    const tok = this.token();
    if (tok) {
      await firstValueFrom(
        this.http.post('/api/v1/auth/logout', {}).pipe(
          tap(() => {}),
          catchError(() => of(null)),
        ),
      );
    }
    this.clearSession();
    await this.router.navigate(['/login']);
  }
}
