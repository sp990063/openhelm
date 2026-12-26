import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';

@Component({
  selector: 'oh-oidc-callback',
  standalone: true,
  imports: [CommonModule, RouterLink, TranslocoPipe, ButtonModule],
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
          <h1 class="mt-3 text-base font-semibold text-slate-800">{{ 'AUTH.OIDC_CALLBACK_TITLE' | transloco }}</h1>
        }
      </div>
    </div>
  `,
})
export class OidcCallbackComponent implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly auth = inject(AuthStore);
  private readonly transloco = inject(TranslocoService);

  readonly error = signal<string | null>(null);

  ngOnInit(): void {
    void this.handleCallback();
  }

  private async handleCallback(): Promise<void> {
    const q = this.route.snapshot.queryParamMap;
    const err = q.get('error');
    if (err) {
      const desc = q.get('error_description') ?? '';
      this.error.set(`${err} ${desc}`.trim());
      return;
    }

    const code = q.get('code');
    const state = q.get('state');
    const slug = q.get('provider');

    if (!code || !state) {
      this.error.set(this.transloco.translate('AUTH.OIDC_CALLBACK_ERROR'));
      return;
    }

    try {
      await this.auth.completeOidcCallback(code, state, slug);
      await this.router.navigateByUrl('/my/page');
    } catch (e) {
      this.error.set(extractApiErrorMessage(e, this.transloco.translate('AUTH.OIDC_CALLBACK_ERROR')));
    }
  }
}
