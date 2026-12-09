import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { ActivatedRouteSnapshot, provideRouter, Router, RouterStateSnapshot, UrlTree } from '@angular/router';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { TokenStorageService } from '../auth/token-storage.service';
import { adminGuard } from './admin.guard';

describe('adminGuard', () => {
  let storage: TokenStorageService;
  let router: Router;

  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({
      imports: [provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    });
    storage = TestBed.inject(TokenStorageService);
    router = TestBed.inject(Router);
  });

  it('redirects unauthenticated users to /login', () => {
    const res = TestBed.runInInjectionContext(() =>
      adminGuard({} as ActivatedRouteSnapshot, { url: '/admin/users' } as RouterStateSnapshot),
    );
    expect(res instanceof UrlTree).toBe(true);
    expect(router.serializeUrl(res as UrlTree)).toContain('/login');
  });

  it('redirects non-admin authenticated users to /forbidden', () => {
    storage.setToken('tok-1');
    storage.setUser({
      id: 2,
      org_id: 1,
      login: 'member',
      firstname: 'M',
      lastname: 'User',
      email: 'm@local',
      is_admin: false,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });
    const res = TestBed.runInInjectionContext(() =>
      adminGuard({} as ActivatedRouteSnapshot, { url: '/admin/users' } as RouterStateSnapshot),
    );
    expect(res instanceof UrlTree).toBe(true);
    expect(router.serializeUrl(res as UrlTree)).toBe('/forbidden');
  });

  it('allows admin users', () => {
    storage.setToken('tok-1');
    storage.setUser({
      id: 1,
      org_id: 1,
      login: 'admin',
      firstname: 'A',
      lastname: 'User',
      email: 'a@local',
      is_admin: true,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });
    const res = TestBed.runInInjectionContext(() =>
      adminGuard({} as ActivatedRouteSnapshot, { url: '/admin/users' } as RouterStateSnapshot),
    );
    expect(res).toBe(true);
  });
});
