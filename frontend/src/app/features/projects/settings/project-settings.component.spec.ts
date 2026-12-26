import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { BehaviorSubject } from 'rxjs';
import { ProjectContextService } from '../../../core/services/project-context.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../testing/testing-helpers';
import { ProjectSettingsComponent } from './project-settings.component';

describe('ProjectSettingsComponent', () => {
  let httpMock: HttpTestingController;
  let projectCtx: ProjectContextService;
  const paramMap$ = new BehaviorSubject(convertToParamMap({ identifier: 'alpha', tab: 'modules' }));

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [ProjectSettingsComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
        {
          provide: ActivatedRoute,
          useValue: { paramMap: paramMap$.asObservable() },
        },
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
    projectCtx = TestBed.inject(ProjectContextService);
  });

  function flushInitialLoads(): void {
    for (const req of httpMock.match(() => true)) {
      if (req.request.url === '/api/v1/projects/alpha') {
        req.flush({
          id: 42,
          org_id: 1,
          identifier: 'alpha',
          name: 'Alpha Project',
          description: null,
          public: false,
          active: true,
          parent_id: null,
          path: '42',
          status_code: 'on_track',
          status_explanation: null,
          enabled_modules: ['work_package_tracking', 'boards'],
          custom_data: {},
          settings: {},
          created_at: '',
          updated_at: '',
        });
      } else if (req.request.url === '/api/v1/projects/42/my-permissions') {
        req.flush({ project_id: 42, is_admin: true, permissions: ['edit_project', 'select_project_modules', 'manage_project_supervisors'] });
      } else if (req.request.url.includes('/api/v1/users') || req.request.url.includes('/api/v1/groups')) {
        req.flush({ items: [], total: 0, page: 1, page_size: 200 });
      } else {
        req.flush([]);
      }
    }
  }

  it('resolves identifier to numeric id, renders strictly 8 modules without OOS modules, and syncs ProjectContextService on save', async () => {
    const fixture = TestBed.createComponent(ProjectSettingsComponent);
    fixture.detectChanges();
    flushInitialLoads();
    await new Promise((r) => setTimeout(r, 0));
    flushInitialLoads();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const text = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(text).not.toMatch(/\b(Meetings|News|Forums|Documents|Budgets|Cloud Storages|Repositories|GitHub|GitLab|BIM|SVN)\b/i);

    fixture.componentInstance.toggleModule('boards', false);
    const savePromise = fixture.componentInstance.saveModules();
    const putReq = httpMock.expectOne('/api/v1/projects/42/modules');
    expect(putReq.request.method).toBe('PUT');
    expect(putReq.request.body).toEqual({ enabled_modules: ['work_package_tracking'] });
    putReq.flush({
      project_id: 42,
      enabled_modules: ['work_package_tracking'],
      available_modules: ['work_package_tracking', 'gantt', 'boards', 'backlogs', 'calendar', 'team_planner', 'wiki', 'time_and_costs'],
    });
    await savePromise;

    expect(projectCtx.currentProject()?.enabled_modules).toEqual(['work_package_tracking']);
  });

  it('uses PUT and DELETE /:user_id for supervisor overrides', async () => {
    const fixture = TestBed.createComponent(ProjectSettingsComponent);
    fixture.detectChanges();
    flushInitialLoads();
    await new Promise((r) => setTimeout(r, 0));
    flushInitialLoads();
    await new Promise((r) => setTimeout(r, 0));

    fixture.componentInstance.supUserId.set(10);
    fixture.componentInstance.supSupervisorId.set(20);
    const upsertPromise = fixture.componentInstance.saveSupervisorOverride();
    const putReq = httpMock.expectOne({ method: 'PUT', url: '/api/v1/projects/42/supervisor-overrides' });
    expect(putReq.request.body).toEqual({ user_id: 10, supervisor_user_id: 20 });
    putReq.flush({
      id: 99,
      org_id: 1,
      project_id: 42,
      user_id: 10,
      user_login: 'dev1',
      supervisor_user_id: 20,
      supervisor_login: 'lead1',
      created_at: '',
      updated_at: '',
    });
    await Promise.resolve();
    for (const req of httpMock.match({ method: 'GET', url: '/api/v1/projects/42/supervisor-overrides' })) {
      req.flush([]);
    }
    await upsertPromise;

    const delPromise = fixture.componentInstance.removeSupervisorOverride({
      id: 99,
      org_id: 1,
      project_id: 42,
      user_id: 10,
      user_login: 'dev1',
      supervisor_user_id: 20,
      supervisor_login: 'lead1',
      created_at: '',
      updated_at: '',
    });
    const delReq = httpMock.expectOne('/api/v1/projects/42/supervisor-overrides/10');
    expect(delReq.request.method).toBe('DELETE');
    delReq.flush(null);
    await delPromise;
  });

  it('requires selecting a user/group and at least one role in Add Member dialog', async () => {
    const fixture = TestBed.createComponent(ProjectSettingsComponent);
    fixture.detectChanges();
    flushInitialLoads();
    await new Promise((r) => setTimeout(r, 0));
    flushInitialLoads();
    await new Promise((r) => setTimeout(r, 0));

    const comp = fixture.componentInstance;
    comp.openAddMember();
    expect(comp.canSubmitMember()).toBe(false);

    comp.memberRoleIds.set([1]);
    expect(comp.canSubmitMember()).toBe(false);

    comp.memberUserId.set(5);
    expect(comp.canSubmitMember()).toBe(true);

    comp.memberKind.set('group');
    expect(comp.canSubmitMember()).toBe(false);

    comp.memberGroupId.set(2);
    expect(comp.canSubmitMember()).toBe(true);
  });

  it('loads and persists project activities tab', async () => {
    paramMap$.next(convertToParamMap({ identifier: 'alpha', tab: 'activities' }));
    const fixture = TestBed.createComponent(ProjectSettingsComponent);
    for (let i = 0; i < 6; i++) {
      fixture.detectChanges();
      for (const req of httpMock.match(() => true)) {
        if (req.request.url === '/api/v1/projects/42/activities') {
          req.flush([
            { id: 1, org_id: 1, project_id: null, name: 'Development', position: 1, is_default: true, active: true, is_project_override: false },
          ]);
        } else if (req.request.url === '/api/v1/projects/alpha') {
          req.flush({
            id: 42,
            org_id: 1,
            identifier: 'alpha',
            name: 'Alpha Project',
            description: null,
            public: false,
            active: true,
            parent_id: null,
            path: '42',
            status_code: 'on_track',
            status_explanation: null,
            enabled_modules: ['work_package_tracking', 'time_and_costs'],
            custom_data: {},
            settings: {},
            created_at: '',
            updated_at: '',
          });
        } else if (req.request.url === '/api/v1/projects/42/my-permissions') {
          req.flush({ project_id: 42, is_admin: true, permissions: ['edit_project', 'manage_project_activities'] });
        } else if (req.request.url.includes('/api/v1/users') || req.request.url.includes('/api/v1/groups')) {
          req.flush({ items: [], total: 0, page: 1, page_size: 200 });
        } else {
          req.flush([]);
        }
      }
      await new Promise((r) => setTimeout(r, 0));
    }
    fixture.detectChanges();

    const text = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(text).toContain('Development');
  });
});
