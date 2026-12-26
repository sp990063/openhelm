import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Router } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { vi } from 'vitest';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { AppShellComponent } from './app-shell.component';

describe('AppShellComponent', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;
  let router: Router;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [AppShellComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
    storage = TestBed.inject(TokenStorageService);
    router = TestBed.inject(Router);
  });

  afterEach(() => {
    localStorage.clear();
  });

  function flushBootstrapRequests(): void {
    for (const req of httpMock.match(() => true)) {
      if (req.request.url.includes('/notifications')) {
        req.flush({ items: [], unread_count: 0 });
      } else if (req.request.url.includes('/api/v1/users') || req.request.url.includes('/api/v1/groups')) {
        req.flush({ items: [], total: 0, page: 1, page_size: 100 });
      } else {
        req.flush([]);
      }
    }
  }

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
    flushBootstrapRequests();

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
    expect(text).toContain('Gantt Chart');
    expect(text).toContain('Boards');
    expect(text).toContain('Calendar');
    expect(text).toContain('Team Planner');
    expect(text).toContain('Time & Costs');
    expect(text).not.toMatch(/Meetings|Forums|Budgets|Cloud Storage|Repositories|GitHub|GitLab|Enterprise Trial|WhatsNew/i);
  });

  it('jumps directly to work package detail when pressing Enter on #id in global-search', async () => {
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
    const navSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);

    const fixture = TestBed.createComponent(AppShellComponent);
    fixture.detectChanges();
    flushBootstrapRequests();

    fixture.componentInstance.searchQuery.set('#1234');
    const enterPromise = fixture.componentInstance.onSearchEnter();
    const req = httpMock.expectOne('/api/v1/work-packages/1234');
    req.flush({ id: 1234, project_identifier: 'demo-proj', subject: 'Target WP' });
    await enterPromise;

    expect(navSpy).toHaveBeenCalledWith([
      '/projects',
      'demo-proj',
      'work-packages',
      'details',
      1234,
      'overview',
    ]);
  });

  it('hides Quick-Add New Project and sidebar Project Settings for non-admin Viewer without settings permissions', async () => {
    storage.setToken('tok-viewer');
    storage.setUser({
      id: 9,
      org_id: 1,
      login: 'viewer',
      firstname: 'Read',
      lastname: 'Only',
      email: 'viewer@openhelm.local',
      is_admin: false,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });

    const fixture = TestBed.createComponent(AppShellComponent);
    fixture.detectChanges();
    flushBootstrapRequests();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    comp.toggleQuickAdd();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).not.toContain('New Project');

    comp.currentUrl.set('/projects/alpha/overview');
    comp.projectCtx.currentProject.set({
      id: 10,
      org_id: 1,
      identifier: 'alpha',
      name: 'Alpha',
      description: null,
      public: false,
      active: true,
      parent_id: null,
      path: '10',
      status_code: 'on_track',
      status_explanation: null,
      enabled_modules: ['work_package_tracking'],
      custom_data: {},
      settings: {},
      created_at: '',
      updated_at: '',
    });
    comp.projectCtx.permissionsByProjectId.set({
      10: { project_id: 10, is_admin: false, permissions: ['view_project', 'view_work_packages'] },
    });
    fixture.detectChanges();

    expect(comp.projectNavLinks().some((l) => l.route.endsWith('/settings'))).toBe(false);
    expect(comp.projectNavLinks().some((l) => l.route.endsWith('/boards'))).toBe(false);
    expect(comp.projectNavLinks().some((l) => l.route.endsWith('/backlogs'))).toBe(false);

    comp.projectCtx.currentProject.update((p) =>
      p ? { ...p, enabled_modules: ['work_package_tracking', 'boards', 'backlogs'] } : p,
    );
    fixture.detectChanges();
    expect(comp.projectNavLinks().some((l) => l.route.endsWith('/boards'))).toBe(true);
    expect(comp.projectNavLinks().some((l) => l.route.endsWith('/backlogs'))).toBe(true);
  });
});
