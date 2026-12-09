import { DOCUMENT } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import { inject, Injectable, Injector, signal } from '@angular/core';
import { TranslocoService } from '@jsverse/transloco';
import { catchError, of } from 'rxjs';

export type SupportedLang = 'en' | 'zh-HK';

export const LANG_STORAGE_KEY = 'openhelm_lang';
export const SUPPORTED_LANGS: readonly SupportedLang[] = ['en', 'zh-HK'];

export function normalizeLang(raw: string | null | undefined): SupportedLang | null {
  if (!raw) {
    return null;
  }
  const trimmed = raw.trim();
  if (trimmed === 'en' || trimmed.toLowerCase() === 'en') {
    return 'en';
  }
  if (trimmed === 'zh-HK' || trimmed.toLowerCase() === 'zh-hk' || trimmed === 'zh_HK') {
    return 'zh-HK';
  }
  return null;
}

@Injectable({ providedIn: 'root' })
export class I18nService {
  private readonly doc = inject(DOCUMENT);
  private readonly injector = inject(Injector);

  readonly lang = signal<SupportedLang>('en');

  constructor() {
    const { lang, fromQuery } = this.resolveInitialLang();
    this.applyLang(lang, false, true, fromQuery);
  }

  private resolveInitialLang(): { lang: SupportedLang; fromQuery: boolean } {
    try {
      const search = this.doc.defaultView?.location?.search ?? '';
      if (search) {
        const params = new URLSearchParams(search);
        const fromQuery = normalizeLang(params.get('lang'));
        if (fromQuery) {
          return { lang: fromQuery, fromQuery: true };
        }
      }
    } catch {
      // Ignore malformed URL search
    }

    try {
      const stored = normalizeLang(this.doc.defaultView?.localStorage?.getItem(LANG_STORAGE_KEY));
      if (stored) {
        return { lang: stored, fromQuery: false };
      }
    } catch {
      // Ignore storage access errors
    }

    return { lang: 'en', fromQuery: false };
  }

  hasStoredPreference(): boolean {
    try {
      return normalizeLang(this.doc.defaultView?.localStorage?.getItem(LANG_STORAGE_KEY)) !== null;
    } catch {
      return false;
    }
  }

  setLang(next: string, persistRemote = true): SupportedLang {
    const valid = normalizeLang(next) ?? 'en';
    this.applyLang(valid, persistRemote, true, true);
    return valid;
  }

  toggleLang(): SupportedLang {
    const next: SupportedLang = this.lang() === 'en' ? 'zh-HK' : 'en';
    this.applyLang(next, true, true, true);
    return next;
  }

  syncFromUserProfile(userLanguage: string | null | undefined): void {
    if (this.hasStoredPreference()) {
      return;
    }
    const normalized = normalizeLang(userLanguage);
    if (normalized && normalized !== this.lang()) {
      this.applyLang(normalized, false, true, false);
    }
  }

  private applyLang(
    next: SupportedLang,
    persistRemote: boolean,
    syncTransloco: boolean,
    persistLocal = true,
  ): void {
    this.lang.set(next);
    if (this.doc.documentElement) {
      this.doc.documentElement.lang = next;
    }

    if (persistLocal) {
      try {
        this.doc.defaultView?.localStorage?.setItem(LANG_STORAGE_KEY, next);
      } catch {
        // Ignore storage errors
      }
    }

    if (syncTransloco) {
      try {
        const transloco = this.injector.get(TranslocoService);
        transloco.setActiveLang(next);
      } catch {
        // Ignore if TranslocoService not registered in unit test
      }
    }

    if (persistRemote) {
      try {
        const hasToken = !!this.doc.defaultView?.localStorage?.getItem('openhelm_token');
        if (hasToken) {
          const http = this.injector.get(HttpClient);
          http
            .patch('/api/v1/auth/me', { language: next })
            .pipe(catchError(() => of(null)))
            .subscribe();
        }
      } catch {
        // Best-effort only
      }
    }
  }
}
