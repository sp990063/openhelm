import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';

@Component({
  selector: 'oh-saml-callback',
  standalone: true,
  imports: [CommonModule, RouterLink, TranslocoPipe],
  template: `
    <div class="min-h-screen flex items-center justify-center bg-slate-50 px-4">
      <div class="w-full max-w-md rounded-xl border border-slate-200 bg-white p-6 text-center shadow-sm">
        @if (error()) {
          <div role="alert" class="rounded-md border border-red-200 bg-red-50 p-4 text-sm text-red-700">
            <div class="font-semibold">{{ 'AUTH.OIDC_CALLBACK_ERROR' | transloco }}</div>
            <p class="mt-1">{{ error() }}</p>
          </div>
          <a
            routerLink="/login"
            class="mt-4 inline-flex items-center gap-2 rounded bg-[#1A67A3] px-4 py-2 text-sm font-medium text-white no-underline hover:bg-[#134E7C]"
          >
            {{ 'AUTH.BACK_TO_LOGIN' | transloco }}
          </a>
        } @else {
          <i class="pi pi-spin pi-spinner text-2xl text-[#1A67A3]" aria-hidden="true"></i>
          <h1 class="mt-3 text-base font-semibold text-slate-800">{{ 'AUTH.SAML_CALLBACK_TITLE' | transloco }}</h1>
        }
      </div>
    </div>
  `,
})
export class SamlCallbackComponent implements OnInit {
  private readonly router = inject(Router);
  private readonly auth = inject(AuthStore);
  private readonly transloco = inject(TranslocoService);

  readonly error = signal<string | null>(null);

  ngOnInit(): void {
    void this.handleCallback();
  }

  private async handleCallback(): Promise<void> {
    const hash = window.location.hash.startsWith('#') ? window.location.hash.slice(1) : '';
    const params = new URLSearchParams(hash);
    const err = params.get('error');
    if (err) {
      this.error.set(err);
      return;
    }

    const token = params.get('access_token');
    if (!token) {
      this.error.set(this.transloco.translate('AUTH.OIDC_CALLBACK_ERROR'));
      return;
    }

    try {
      window.history.replaceState(null, '', window.location.pathname + window.location.search);
    } catch {
      // Ignore history error
    }

    try {
      this.auth.setToken(token);
      await this.auth.loadMe();
      await this.router.navigateByUrl('/my/page');
    } catch (e) {
      this.auth.clearSession();
      this.error.set(extractApiErrorMessage(e, this.transloco.translate('AUTH.OIDC_CALLBACK_ERROR')));
    }
  }
}
