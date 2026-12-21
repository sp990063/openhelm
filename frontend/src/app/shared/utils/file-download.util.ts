import { HttpErrorResponse } from '@angular/common/http';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import { ApiErrorResponse } from '../../core/models/api.models';

export function triggerBlobDownload(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = filename;
  anchor.style.display = 'none';
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 100);
}

export async function extractBlobErrorMessage(
  err: unknown,
  fallback = 'An unexpected error occurred.',
): Promise<string> {
  if (err instanceof HttpErrorResponse && err.error instanceof Blob) {
    try {
      const text = await err.error.text();
      if (text.trim()) {
        const parsed = JSON.parse(text) as Partial<ApiErrorResponse>;
        if (parsed.details && Array.isArray(parsed.details) && parsed.details.length > 0) {
          return parsed.details.map((d) => `${d.field}: ${d.message}`).join('; ');
        }
        if (parsed.message) {
          return parsed.message;
        }
      }
    } catch {
      // Fall through to standard error extractor
    }
  }
  return extractApiErrorMessage(err, fallback);
}
