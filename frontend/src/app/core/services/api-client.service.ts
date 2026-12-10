import { HttpClient, HttpHeaders, HttpParams } from '@angular/common/http';
import { inject, Injectable } from '@angular/core';
import { Observable } from 'rxjs';

export type QueryParamValue = string | number | boolean | null | undefined;

@Injectable({ providedIn: 'root' })
export class ApiClientService {
  private readonly http = inject(HttpClient);
  private readonly prefix = '/api/v1';

  private url(path: string): string {
    return path.startsWith('/api/') ? path : `${this.prefix}${path.startsWith('/') ? path : `/${path}`}`;
  }

  buildParams(query?: Record<string, QueryParamValue>): HttpParams {
    let params = new HttpParams();
    if (!query) {
      return params;
    }
    for (const [k, v] of Object.entries(query)) {
      if (v !== undefined && v !== null && v !== '') {
        params = params.set(k, String(v));
      }
    }
    return params;
  }

  get<T>(path: string, query?: Record<string, QueryParamValue>): Observable<T> {
    return this.http.get<T>(this.url(path), { params: this.buildParams(query) });
  }

  getBlob(path: string, query?: Record<string, QueryParamValue>): Observable<Blob> {
    return this.http.get(this.url(path), {
      params: this.buildParams(query),
      responseType: 'blob',
    });
  }

  post<T>(path: string, body: unknown = {}, query?: Record<string, QueryParamValue>): Observable<T> {
    return this.http.post<T>(this.url(path), body, { params: this.buildParams(query) });
  }

  put<T>(path: string, body: unknown = {}): Observable<T> {
    return this.http.put<T>(this.url(path), body);
  }

  patch<T>(path: string, body: unknown = {}): Observable<T> {
    return this.http.patch<T>(this.url(path), body);
  }

  delete<T = void>(path: string, body?: unknown): Observable<T> {
    return body !== undefined
      ? this.http.delete<T>(this.url(path), { body })
      : this.http.delete<T>(this.url(path));
  }

  postFormData<T>(path: string, formData: FormData): Observable<T> {
    return this.http.post<T>(this.url(path), formData);
  }

  postText<T>(path: string, body: string, contentType = 'text/csv'): Observable<T> {
    return this.http.post<T>(this.url(path), body, {
      headers: new HttpHeaders({ 'Content-Type': contentType }),
    });
  }
}
