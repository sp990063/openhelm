import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslocoService } from '@jsverse/transloco';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../testing/testing-helpers';
import { LoginComponent } from './login.component';

describe('LoginComponent', () => {
  let httpMock: HttpTestingController;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [LoginComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
    localStorage.clear();
  });

  it('renders login inputs, lang-toggle, and dynamic OIDC provider buttons', async () => {
    const fixture = TestBed.createComponent(LoginComponent);
    fixture.detectChanges();

    const provReq = httpMock.expectOne('/api/v1/auth/providers');
    provReq.flush([
      { id: 1, provider_type: 'oidc', slug: 'corp-sso', display_name: 'Corp SSO' },
      { id: 2, provider_type: 'ldap', slug: 'corp-ldap', display_name: 'Corp LDAP' },
      { id: 3, provider_type: 'saml', slug: 'corp-saml', display_name: 'Corp SAML' },
    ]);

    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="login-input"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="password-input"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="login-submit"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="lang-toggle"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="oidc-login-corp-sso"]')?.textContent).toContain('Corp SSO');
    expect(el.querySelector('[data-testid="saml-login-corp-saml"]')?.textContent).toContain('Corp SAML');
  });

  it('reveals TOTP input step on 401 TOTP_REQUIRED', async () => {
    const fixture = TestBed.createComponent(LoginComponent);
    fixture.detectChanges();
    httpMock.expectOne('/api/v1/auth/providers').flush([]);

    const comp = fixture.componentInstance;
    comp.loginValue.set('admin');
    comp.passwordValue.set('secret');
    const submitPromise = comp.submitLocal();

    const req = httpMock.expectOne('/api/v1/auth/login');
    req.flush(
      { error: 'TOTP_REQUIRED', code: 'TOTP_REQUIRED', message: 'TOTP required', totp_required: true },
      { status: 401, statusText: 'Unauthorized' },
    );
    await submitPromise;
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="totp-input"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="totp-submit"]')).toBeTruthy();
  });

  it('reactively updates validation error message across zh-HK <-> en language switches', async () => {
    const transloco = TestBed.inject(TranslocoService);
    const fixture = TestBed.createComponent(LoginComponent);
    fixture.detectChanges();
    httpMock.expectOne('/api/v1/auth/providers').flush([]);

    transloco.setActiveLang('zh-HK');
    await fixture.componentInstance.submitLocal();
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const errEl = el.querySelector('[data-testid="login-error"]') as HTMLElement;
    expect(errEl).toBeTruthy();
    expect(errEl.textContent?.trim()).toBe('請輸入使用者名稱和密碼。');

    transloco.setActiveLang('en');
    fixture.detectChanges();
    expect(errEl.textContent?.trim()).toBe('Username and password are required.');
  });
});
