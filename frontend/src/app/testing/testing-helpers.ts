import { provideZonelessChangeDetection } from '@angular/core';
import { TranslocoTestingModule, TranslocoTestingOptions } from '@jsverse/transloco';
import en from '../../../public/i18n/en.json';
import zhHk from '../../../public/i18n/zh-HK.json';

if (typeof globalThis.ResizeObserver === 'undefined') {
  globalThis.ResizeObserver = class ResizeObserver {
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  };
}

export function provideTestTransloco(options: TranslocoTestingOptions = {}) {
  return TranslocoTestingModule.forRoot({
    langs: { en, 'zh-HK': zhHk },
    translocoConfig: {
      availableLangs: ['en', 'zh-HK'],
      defaultLang: 'en',
      reRenderOnLangChange: true,
    },
    preloadLangs: true,
    ...options,
  });
}

export const ZONELESS_TEST_PROVIDERS = [provideZonelessChangeDetection()];
