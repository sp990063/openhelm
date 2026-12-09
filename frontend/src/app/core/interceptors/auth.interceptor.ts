import { HttpErrorResponse, HttpInterceptorFn } from '@angular/common/http';
import { inject } from '@angular/core';
import { Router } from '@angular/router';
import { catchError, throwError } from 'rxjs';
import { TokenStorageService } from '../auth/token-storage.service';
import { ApiErrorResponse } from '../models/api.models';

const PUBLIC_AUTH_PATHS = [
  '/api/v1/auth/login',
  '/api/v1/auth/ldap/login',
  '/api/v1/auth/providers',
];

const NON_SESSION_401_CODES = new Set([
  'INVALID_TOTP_CODE',
  'INVALID_CREDENTIALS',
  'TOTP_REQUIRED',
]);

function isPublicAuthRequest(url: string): boolean {
  if (url.includes('/api/v1/auth/oidc/')) {
    return true;
  }
  return PUBLIC_AUTH_PATHS.some((p) => url.includes(p));
}

function shouldPreserveSessionOn401(url: string, err: HttpErrorResponse): boolean {
  const body = err.error as Partial<ApiErrorResponse> | null;
  const code = typeof body?.code === 'string' ? body.code : '';
  if (NON_SESSION_401_CODES.has(code)) {
    return true;
  }
  if (url.includes('/api/v1/auth/totp') && code !== 'TOKEN_INVALID') {
    return true;
  }
  return false;
}

export const authInterceptor: HttpInterceptorFn = (req, next) => {
  const storage = inject(TokenStorageService);
  const router = inject(Router);

  const isApi = req.url.startsWith('/api/') || req.url.includes('/api/v1/');
  const isPublic = isPublicAuthRequest(req.url);
  const token = storage.token();

  const outgoing =
    isApi && !isPublic && token
      ? req.clone({
          setHeaders: {
            Authorization: `Bearer ${token}`,
          },
        })
      : req;

  return next(outgoing).pipe(
    catchError((err: unknown) => {
      if (
        err instanceof HttpErrorResponse &&
        err.status === 401 &&
        isApi &&
        !isPublic &&
        !shouldPreserveSessionOn401(req.url, err)
      ) {
        storage.clear();
        if (!router.url.startsWith('/login')) {
          void router.navigate(['/login']);
        }
      }
      return throwError(() => err);
    }),
  );
};
