import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Router } from '@angular/router';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { AuthStore, TOKEN_STORAGE_KEY } from './auth.store';

const MOCK_ME = {
  id: 1,
  org_id: 1,
  login: 'admin',
  firstname: 'Open',
  lastname: 'Helm',
  email: 'admin@openhelm.local',
  is_admin: true,
  language: 'en',
  totp_enabled: false,
  auth_method: 'jwt' as const,
  org_membership: null,
};

describe('AuthStore', () => {
  let store: AuthStore;
  let httpMock: HttpTestingController;
  let router: Router;

  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({
      imports: [provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([{ path: 'login', children: [] }]),
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    });
    store = TestBed.inject(AuthStore);
    httpMock = TestBed.inject(HttpTestingController);
    router = TestBed.inject(Router);
  });

  afterEach(() => {
    httpMock.verify();
    localStorage.clear();
  });

  it('handles TOTP_REQUIRED challenge on 401 and succeeds on retry with totp_code', async () => {
    const firstAttempt = store.login({ login: 'admin', password: 'secret' });
    const req1 = httpMock.expectOne('/api/v1/auth/login');
    req1.flush(
      { error: 'TOTP_REQUIRED', code: 'TOTP_REQUIRED', message: 'TOTP code required', totp_required: true },
      { status: 401, statusText: 'Unauthorized' },
    );

    await expect(firstAttempt).rejects.toBeTruthy();
    expect(store.totpRequired()).toBe(true);
    expect(store.isAuthenticated()).toBe(false);

    const secondAttempt = store.login({ login: 'admin', password: 'secret', totp_code: '123456' });
    const req2 = httpMock.expectOne('/api/v1/auth/login');
    expect(req2.request.body).toEqual({ login: 'admin', password: 'secret', totp_code: '123456' });
    req2.flush({
      access_token: 'jwt-abc',
      token_type: 'Bearer',
      expires_in: 3600,
      user: MOCK_ME,
    });

    await Promise.resolve();
    const meReq = httpMock.expectOne('/api/v1/auth/me');
    meReq.flush(MOCK_ME);

    const me = await secondAttempt;
    expect(me.login).toBe('admin');
    expect(store.isAuthenticated()).toBe(true);
    expect(store.totpRequired()).toBe(false);
    expect(localStorage.getItem(TOKEN_STORAGE_KEY)).toBe('jwt-abc');
  });

  it('clears token and redirects to /login on logout', async () => {
    const navSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    store.setToken('jwt-abc');

    const p = store.logout();
    const logoutReq = httpMock.expectOne('/api/v1/auth/logout');
    expect(logoutReq.request.method).toBe('POST');
    logoutReq.flush(null, { status: 204, statusText: 'No Content' });
    await p;

    expect(store.token()).toBeNull();
    expect(localStorage.getItem(TOKEN_STORAGE_KEY)).toBeNull();
    expect(navSpy).toHaveBeenCalledWith(['/login']);
  });
});
