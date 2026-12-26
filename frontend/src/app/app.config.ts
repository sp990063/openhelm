import { provideHttpClient, withInterceptors } from '@angular/common/http';
import {
  ApplicationConfig,
  inject,
  isDevMode,
  provideAppInitializer,
  provideZonelessChangeDetection,
} from '@angular/core';
import { provideRouter, withComponentInputBinding } from '@angular/router';
import { provideTransloco, TranslocoService } from '@jsverse/transloco';
import { definePreset } from '@openng/optimus-ui-themes';
import Aura from '@openng/optimus-ui-themes/aura';
import { ConfirmationService, MessageService } from '@openng/optimus-ui/api';
import { provideOptimus } from '@openng/optimus-ui/config';
import { firstValueFrom } from 'rxjs';
import { routes } from './app.routes';
import { AuthStore } from './core/auth/auth.store';
import { I18nService } from './core/i18n/i18n.service';
import { TranslocoHttpLoader } from './core/i18n/transloco-loader';
import { authInterceptor } from './core/interceptors/auth.interceptor';
import { errorInterceptor } from './core/interceptors/error.interceptor';
import { localeInterceptor } from './core/interceptors/locale.interceptor';

const OpenHelmPreset = definePreset(Aura, {
  semantic: {
    primary: {
      50: '#eff7fc',
      100: '#deedf8',
      200: '#b7daf0',
      300: '#7bbce4',
      400: '#3c9ad5',
      500: '#1A67A3',
      600: '#16588c',
      700: '#134873',
      800: '#113c5f',
      900: '#12334f',
      950: '#0b2135',
    },
  },
});

export const appConfig: ApplicationConfig = {
  providers: [
    provideZonelessChangeDetection(),
    provideRouter(routes, withComponentInputBinding()),
    provideHttpClient(withInterceptors([authInterceptor, localeInterceptor, errorInterceptor])),
    MessageService,
    ConfirmationService,
    provideOptimus({
      theme: {
        preset: OpenHelmPreset,
        options: {
          cssLayer: {
            name: 'optimus',
            order: 'theme, base, optimus',
          },
          darkModeSelector: false,
        },
      },
    }),
    provideTransloco({
      config: {
        availableLangs: ['en', 'zh-HK'],
        defaultLang: 'en',
        fallbackLang: 'en',
        reRenderOnLangChange: true,
        prodMode: !isDevMode(),
      },
      loader: TranslocoHttpLoader,
    }),
    provideAppInitializer(async () => {
      const i18n = inject(I18nService);
      const transloco = inject(TranslocoService);
      const auth = inject(AuthStore);
      const initialLang = i18n.lang();
      await Promise.all([
        firstValueFrom(transloco.load(initialLang)).catch(() => null),
        auth.bootstrap(),
      ]);
      if (i18n.lang() !== initialLang) {
        await firstValueFrom(transloco.load(i18n.lang())).catch(() => null);
      }
    }),
  ],
};
