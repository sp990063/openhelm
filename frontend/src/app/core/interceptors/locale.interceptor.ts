import { HttpInterceptorFn } from '@angular/common/http';
import { inject } from '@angular/core';
import { I18nService } from '../i18n/i18n.service';

export const localeInterceptor: HttpInterceptorFn = (req, next) => {
  const i18n = inject(I18nService);
  if (req.url.startsWith('/api/') || req.url.includes('/api/v1/')) {
    const cloned = req.clone({
      setHeaders: {
        'Accept-Language': i18n.lang(),
      },
    });
    return next(cloned);
  }
  return next(req);
};
