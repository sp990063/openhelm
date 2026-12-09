import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { AppShellComponent } from './app-shell.component';

describe('AppShellComponent', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [AppShellComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
    storage = TestBed.inject(TokenStorageService);
  });

  afterEach(() => {
    localStorage.clear();
  });

  it('renders all required header and sidebar anchors and omits out-of-scope menu items', async () => {
    storage.setToken('tok-1');
    storage.setUser({
      id: 1,
      org_id: 1,
      login: 'admin',
      firstname: 'Admin',
      lastname: 'User',
      email: 'admin@openhelm.local',
      is_admin: true,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });

    const fixture = TestBed.createComponent(AppShellComponent);
    fixture.detectChanges();

    for (const req of httpMock.match(() => true)) {
      if (req.request.url.includes('/notifications')) {
        req.flush({ items: [], unread_count: 0 });
      } else {
        req.flush([]);
      }
    }

    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="project-switcher"]')).toBeTruthy();
    expect(el.querySelector('header input[type="search"][data-testid="global-search"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="quick-add-btn"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="notification-bell"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="lang-toggle"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="user-menu"]')).toBeTruthy();
    expect(el.querySelector('aside[data-testid="sidebar"]')).toBeTruthy();

    const text = el.textContent ?? '';
    expect(text).not.toMatch(/Meetings|Forums|Budgets|Cloud Storage|Repositories|GitHub|GitLab|Enterprise Trial|WhatsNew/i);
  });
});
