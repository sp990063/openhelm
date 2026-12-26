import { HttpErrorResponse, HttpInterceptorFn } from '@angular/common/http';
import { inject } from '@angular/core';
import { MessageService } from '@openng/optimus-ui/api';
import { catchError, throwError } from 'rxjs';
import { ApiErrorResponse } from '../models/api.models';

export function extractApiErrorMessage(err: unknown, fallback = 'An unexpected error occurred.'): string {
  if (err instanceof HttpErrorResponse) {
    const body = err.error as Partial<ApiErrorResponse> | null;
    if (body?.details && Array.isArray(body.details) && body.details.length > 0) {
      return body.details.map((d) => `${d.field}: ${d.message}`).join('; ');
    }
    if (body?.message) {
      return body.message;
    }
    if (err.message) {
      return err.message;
    }
  }
  if (err instanceof Error && err.message) {
    return err.message;
  }
  return fallback;
}

export const errorInterceptor: HttpInterceptorFn = (req, next) => {
  const messages = inject(MessageService);
  return next(req).pipe(
    catchError((err: unknown) => {
      if (err instanceof HttpErrorResponse && err.status >= 500) {
        messages.add({
          severity: 'error',
          summary: `HTTP ${err.status}`,
          detail: extractApiErrorMessage(err),
          life: 5000,
        });
      }
      return throwError(() => err);
    }),
  );
};
