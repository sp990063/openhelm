import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslocoService } from '@jsverse/transloco';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { I18nService, LANG_STORAGE_KEY } from './i18n.service';

describe('I18nService', () => {
  let httpMock: HttpTestingController;

  beforeEach(() => {
    localStorage.clear();
    document.documentElement.lang = '';
  });

  afterEach(() => {
    httpMock?.verify();
    localStorage.clear();
  });

  function setup(): I18nService {
    TestBed.configureTestingModule({
      imports: [provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    return TestBed.inject(I18nService);
  }

  it('defaults to en and updates document.documentElement.lang synchronously', () => {
    const svc = setup();
    expect(svc.lang()).toBe('en');
    expect(document.documentElement.lang).toBe('en');
  });

  it('restores zh-HK from localStorage', () => {
    localStorage.setItem(LANG_STORAGE_KEY, 'zh-HK');
    const svc = setup();
    expect(svc.lang()).toBe('zh-HK');
    expect(document.documentElement.lang).toBe('zh-HK');
  });

  it('falls back safely to en when localStorage holds invalid value', () => {
    localStorage.setItem(LANG_STORAGE_KEY, 'zz-NOPE');
    const svc = setup();
    expect(svc.lang()).toBe('en');
    expect(document.documentElement.lang).toBe('en');
  });

  it('toggleLang updates document.documentElement.lang, localStorage, and PATCH /api/v1/auth/me when logged in', () => {
    localStorage.setItem('openhelm_token', 'tok-123');
    const svc = setup();
    const next = svc.toggleLang();
    expect(next).toBe('zh-HK');
    expect(document.documentElement.lang).toBe('zh-HK');
    expect(localStorage.getItem(LANG_STORAGE_KEY)).toBe('zh-HK');

    const req = httpMock.expectOne('/api/v1/auth/me');
    expect(req.request.method).toBe('PATCH');
    expect(req.request.body).toEqual({ language: 'zh-HK' });
    req.flush({});
  });

  it('does not persist default en to localStorage on fresh session and honors syncFromUserProfile(zh-HK)', () => {
    const svc = setup();
    const transloco = TestBed.inject(TranslocoService);

    expect(svc.lang()).toBe('en');
    expect(document.documentElement.lang).toBe('en');
    expect(localStorage.getItem(LANG_STORAGE_KEY)).toBeNull();
    expect(svc.hasStoredPreference()).toBe(false);

    svc.syncFromUserProfile('zh-HK');
    expect(svc.lang()).toBe('zh-HK');
    expect(document.documentElement.lang).toBe('zh-HK');
    expect(transloco.getActiveLang()).toBe('zh-HK');
  });

  it('does not overwrite explicit user toggle or stored localStorage preference via syncFromUserProfile', () => {
    localStorage.setItem(LANG_STORAGE_KEY, 'en');
    const svc = setup();
    const transloco = TestBed.inject(TranslocoService);

    svc.syncFromUserProfile('zh-HK');
    expect(svc.lang()).toBe('en');
    expect(document.documentElement.lang).toBe('en');
    expect(transloco.getActiveLang()).toBe('en');

    // Also verify after explicit toggle back to en when localStorage was initially empty
    localStorage.clear();
    svc.setLang('en', false);
    expect(localStorage.getItem(LANG_STORAGE_KEY)).toBe('en');
    svc.syncFromUserProfile('zh-HK');
    expect(svc.lang()).toBe('en');
  });
});
