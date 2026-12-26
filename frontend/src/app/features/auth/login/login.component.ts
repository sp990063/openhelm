import { CommonModule } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { MessageModule } from '@openng/optimus-ui/message';
import { SelectModule } from '@openng/optimus-ui/select';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { ApiErrorResponse } from '../../../core/models/api.models';
import { PublicAuthProviderDto } from '../../../core/models/auth.models';
import { LangToggleComponent } from '../../../shared/lang-toggle/lang-toggle.component';

@Component({
  selector: 'oh-login',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    LangToggleComponent,
    ButtonModule,
    InputTextModule,
    MessageModule,
    SelectModule,
  ],
  templateUrl: './login.component.html',
})
export class LoginComponent implements OnInit {
  readonly auth = inject(AuthStore);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  private readonly transloco = inject(TranslocoService);

  readonly activeTab = signal<'local' | 'ldap'>('local');
  readonly loginValue = signal('');
  readonly passwordValue = signal('');
  readonly totpCode = signal('');

  readonly ldapLogin = signal('');
  readonly ldapPassword = signal('');
  readonly selectedLdapSlug = signal<string | null>(null);

  readonly providers = signal<PublicAuthProviderDto[]>([]);
  readonly oidcProviders = computed(() =>
    this.providers().filter((p) => p.provider_type === 'oidc'),
  );
  readonly samlProviders = computed(() =>
    this.providers().filter((p) => p.provider_type === 'saml'),
  );
  readonly ldapProviders = computed(() =>
    this.providers().filter((p) => p.provider_type === 'ldap'),
  );

  readonly forgotMode = signal(false);
  readonly forgotLogin = signal('');
  readonly forgotSent = signal(false);
  readonly forgotSubmitting = signal(false);

  readonly errorKey = signal<string | null>(null);
  readonly errorMessage = signal<string | null>(null);
  readonly submitting = signal(false);

  ngOnInit(): void {
    this.auth.resetTotpStep();
    void this.loadProviders();
  }

  private async loadProviders(): Promise<void> {
    const list = await this.auth.fetchPublicProviders();
    this.providers.set(list);
    const firstLdap = list.find((p) => p.provider_type === 'ldap');
    if (firstLdap) {
      this.selectedLdapSlug.set(firstLdap.slug);
    }
  }

  private navigateAfterLogin(): Promise<boolean> {
    const rawReturn = this.route.snapshot.queryParamMap.get('returnUrl');
    const safeTarget = rawReturn && rawReturn.startsWith('/') && !rawReturn.startsWith('//') ? rawReturn : '/my/page';
    return this.router.navigateByUrl(safeTarget);
  }

  private clearError(): void {
    this.errorKey.set(null);
    this.errorMessage.set(null);
  }

  switchTab(tab: 'local' | 'ldap'): void {
    this.activeTab.set(tab);
    this.clearError();
  }

  async submitLocal(): Promise<void> {
    this.clearError();
    const login = this.loginValue().trim();
    const password = this.passwordValue();

    if (!login || !password) {
      this.errorKey.set('AUTH.REQUIRED_CREDENTIALS');
      return;
    }

    if (this.auth.totpRequired() && !this.totpCode().trim()) {
      this.errorKey.set('AUTH.TOTP_HINT');
      return;
    }

    this.submitting.set(true);
    try {
      await this.auth.login({
        login,
        password,
        totp_code: this.auth.totpRequired() ? this.totpCode().trim() : undefined,
      });
      await this.navigateAfterLogin();
    } catch (err) {
      if (err instanceof HttpErrorResponse && err.status === 401) {
        const body = err.error as Partial<ApiErrorResponse> | null;
        if (body?.code === 'TOTP_REQUIRED' || body?.totp_required === true) {
          this.clearError();
          return;
        }
      }
      const msg = extractApiErrorMessage(err, '');
      if (msg) {
        this.errorMessage.set(msg);
      } else {
        this.errorKey.set('AUTH.INVALID_CREDENTIALS');
      }
    } finally {
      this.submitting.set(false);
    }
  }

  toggleForgot(): void {
    this.forgotMode.update((v) => !v);
    this.forgotSent.set(false);
    this.clearError();
  }

  async submitForgot(): Promise<void> {
    this.clearError();
    const login = this.forgotLogin().trim();
    if (!login) {
      this.errorKey.set('AUTH.FORGOT_REQUIRED');
      return;
    }
    this.forgotSubmitting.set(true);
    try {
      await this.auth.requestPasswordReset(login);
    } catch {
      // Non-enumerating: show the same confirmation regardless of outcome.
    } finally {
      this.forgotSubmitting.set(false);
      this.forgotSent.set(true);
    }
  }

  async submitLdap(): Promise<void> {
    this.clearError();
    const login = this.ldapLogin().trim();
    const password = this.ldapPassword();
    if (!login || !password) {
      this.errorKey.set('AUTH.REQUIRED_CREDENTIALS');
      return;
    }

    this.submitting.set(true);
    try {
      await this.auth.loginLdap({
        login,
        password,
        provider_slug: this.selectedLdapSlug() ?? undefined,
      });
      await this.navigateAfterLogin();
    } catch (err) {
      const msg = extractApiErrorMessage(err, '');
      if (msg) {
        this.errorMessage.set(msg);
      } else {
        this.errorKey.set('AUTH.INVALID_CREDENTIALS');
      }
    } finally {
      this.submitting.set(false);
    }
  }

  async startOidc(slug: string): Promise<void> {
    this.clearError();
    this.submitting.set(true);
    try {
      const url = await this.auth.startOidcLogin(slug);
      window.location.href = url;
    } catch (err) {
      this.errorMessage.set(extractApiErrorMessage(err));
      this.submitting.set(false);
    }
  }

  startSaml(slug: string): void {
    this.clearError();
    this.submitting.set(true);
    const redirectUri = encodeURIComponent(`${window.location.origin}/auth/saml/callback`);
    window.location.href = `/api/v1/auth/saml/${encodeURIComponent(slug)}/login?redirect_uri=${redirectUri}`;
  }
}
