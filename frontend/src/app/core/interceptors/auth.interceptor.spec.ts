import { HttpClient, provideHttpClient, withInterceptors } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Router } from '@angular/router';
import { ZONELESS_TEST_PROVIDERS } from '../../testing/testing-helpers';
import { TokenStorageService } from '../auth/token-storage.service';
import { authInterceptor } from './auth.interceptor';

describe('authInterceptor', () => {
  let http: HttpClient;
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;
  let router: Router;

  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([{ path: 'login', children: [] }]),
        provideHttpClient(withInterceptors([authInterceptor])),
        provideHttpClientTesting(),
      ],
    });
    http = TestBed.inject(HttpClient);
    httpMock = TestBed.inject(HttpTestingController);
    storage = TestBed.inject(TokenStorageService);
    router = TestBed.inject(Router);
  });

  afterEach(() => {
    httpMock.verify();
    localStorage.clear();
  });

  it('attaches Bearer token to protected API calls and skips login endpoints', () => {
    storage.setToken('tok-xyz');

    http.get('/api/v1/projects').subscribe();
    const req1 = httpMock.expectOne('/api/v1/projects');
    expect(req1.request.headers.get('Authorization')).toBe('Bearer tok-xyz');
    req1.flush([]);

    http.post('/api/v1/auth/login', {}).subscribe();
    const req2 = httpMock.expectOne('/api/v1/auth/login');
    expect(req2.request.headers.has('Authorization')).toBe(false);
    req2.flush({});
  });

  it('does NOT clear session on 401 from /api/v1/auth/login, but clears & redirects on 401 from protected endpoint', () => {
    const navSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    storage.setToken('tok-xyz');

    http.post('/api/v1/auth/login', {}).subscribe({ error: () => {} });
    const loginReq = httpMock.expectOne('/api/v1/auth/login');
    loginReq.flush({ code: 'TOTP_REQUIRED' }, { status: 401, statusText: 'Unauthorized' });

    expect(storage.token()).toBe('tok-xyz');
    expect(navSpy).not.toHaveBeenCalled();

    http.get('/api/v1/projects').subscribe({ error: () => {} });
    const projReq = httpMock.expectOne('/api/v1/projects');
    projReq.flush({ code: 'UNAUTHORIZED' }, { status: 401, statusText: 'Unauthorized' });

    expect(storage.token()).toBeNull();
    expect(navSpy).toHaveBeenCalledWith(['/login']);
  });

  it('preserves session on 401 INVALID_TOTP_CODE / INVALID_CREDENTIALS from /api/v1/auth/totp endpoints', () => {
    const navSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    storage.setToken('tok-valid');

    let totpVerifyErr: unknown;
    http.post('/api/v1/auth/totp/verify', { code: '000000' }).subscribe({
      error: (err) => {
        totpVerifyErr = err;
      },
    });
    const verifyReq = httpMock.expectOne('/api/v1/auth/totp/verify');
    expect(verifyReq.request.headers.get('Authorization')).toBe('Bearer tok-valid');
    verifyReq.flush(
      { error: 'INVALID_TOTP_CODE', code: 'INVALID_TOTP_CODE', message: 'Invalid TOTP code' },
      { status: 401, statusText: 'Unauthorized' },
    );

    expect(totpVerifyErr).toBeTruthy();
    expect(storage.token()).toBe('tok-valid');
    expect(navSpy).not.toHaveBeenCalled();

    let totpDisableErr: unknown;
    http.delete('/api/v1/auth/totp', { body: { current_password: 'wrong' } }).subscribe({
      error: (err) => {
        totpDisableErr = err;
      },
    });
    const disableReq = httpMock.expectOne('/api/v1/auth/totp');
    expect(disableReq.request.headers.get('Authorization')).toBe('Bearer tok-valid');
    disableReq.flush(
      { error: 'INVALID_CREDENTIALS', code: 'INVALID_CREDENTIALS', message: 'Invalid credentials' },
      { status: 401, statusText: 'Unauthorized' },
    );

    expect(totpDisableErr).toBeTruthy();
    expect(storage.token()).toBe('tok-valid');
    expect(navSpy).not.toHaveBeenCalled();
  });

  it('clears session on 401 TOKEN_INVALID even on /api/v1/auth/totp endpoints', () => {
    const navSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    storage.setToken('tok-expired');

    http.post('/api/v1/auth/totp/verify', { code: '123456' }).subscribe({ error: () => {} });
    const verifyReq = httpMock.expectOne('/api/v1/auth/totp/verify');
    verifyReq.flush(
      { error: 'TOKEN_INVALID', code: 'TOKEN_INVALID', message: 'Token invalid or expired' },
      { status: 401, statusText: 'Unauthorized' },
    );

    expect(storage.token()).toBeNull();
    expect(navSpy).toHaveBeenCalledWith(['/login']);
  });
});
