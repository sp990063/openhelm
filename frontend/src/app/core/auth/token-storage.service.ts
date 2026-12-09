import { Injectable, signal } from '@angular/core';
import { MeResponse } from '../models/auth.models';

export const TOKEN_STORAGE_KEY = 'openhelm_token';

@Injectable({ providedIn: 'root' })
export class TokenStorageService {
  private readonly _token = signal<string | null>(this.readStoredToken());
  private readonly _user = signal<MeResponse | null>(null);

  readonly token = this._token.asReadonly();
  readonly user = this._user.asReadonly();

  private readStoredToken(): string | null {
    try {
      return localStorage.getItem(TOKEN_STORAGE_KEY);
    } catch {
      return null;
    }
  }

  setToken(token: string | null): void {
    this._token.set(token);
    try {
      if (token) {
        localStorage.setItem(TOKEN_STORAGE_KEY, token);
      } else {
        localStorage.removeItem(TOKEN_STORAGE_KEY);
      }
    } catch {
      // Ignore storage errors
    }
  }

  setUser(user: MeResponse | null): void {
    this._user.set(user);
  }

  clear(): void {
    this.setToken(null);
    this._user.set(null);
  }
}
