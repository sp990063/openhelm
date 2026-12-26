import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { ProjectDto } from '../../core/models/shell.models';
import { ProjectContextService } from '../../core/services/project-context.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { ProjectsListComponent } from './projects-list.component';

function makeProject(id: number, identifier: string, name: string): ProjectDto {
  return {
    id,
    org_id: 1,
    identifier,
    name,
    description: null,
    public: false,
    active: true,
    parent_id: null,
    path: String(id),
    status_code: 'on_track',
    status_explanation: null,
    enabled_modules: ['work_package_tracking'],
    custom_data: {},
    settings: {},
    created_at: '',
    updated_at: '',
  };
}

describe('ProjectsListComponent & ProjectContextService', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;
  let projectCtx: ProjectContextService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [ProjectsListComponent, provideTestTransloco()],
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
    projectCtx = TestBed.inject(ProjectContextService);
  });

  afterEach(() => {
    localStorage.clear();
  });

  it('hides new-project-btn, + Subproject, and Project Settings links for Viewer users', async () => {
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

    const fixture = TestBed.createComponent(ProjectsListComponent);
    fixture.detectChanges();

    const listReq = httpMock.expectOne('/api/v1/projects');
    listReq.flush([makeProject(1, 'alpha', 'Alpha'), makeProject(2, 'beta', 'Beta')]);
    await Promise.resolve();

    httpMock
      .expectOne('/api/v1/projects/1/my-permissions')
      .flush({ project_id: 1, is_admin: false, permissions: ['view_project', 'view_work_packages'] });
    httpMock
      .expectOne('/api/v1/projects/2/my-permissions')
      .flush({ project_id: 2, is_admin: false, permissions: ['view_project', 'edit_project'] });

    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="new-project-btn"]')).toBeNull();
    expect(fixture.componentInstance.canCreateSubproject(1)).toBe(false);
    expect(fixture.componentInstance.canOpenSettings(1)).toBe(false);
    expect(fixture.componentInstance.canCreateSubproject(2)).toBe(true);
    expect(fixture.componentInstance.canOpenSettings(2)).toBe(true);
  });

  it('deduplicates concurrent ProjectContextService.loadProject requests for unknown identifier', async () => {
    const p1 = projectCtx.loadProject('nonexistent-xyz');
    const p2 = projectCtx.loadProject('nonexistent-xyz');

    const reqs = httpMock.match('/api/v1/projects/nonexistent-xyz');
    expect(reqs.length).toBe(1);
    reqs[0].flush({ error: 'NOT_FOUND' }, { status: 404, statusText: 'Not Found' });

    const [r1, r2] = await Promise.all([p1, p2]);
    expect(r1).toBeNull();
    expect(r2).toBeNull();
    expect(projectCtx.projectNotFound()).toBe(true);
  });

  it('reactively translates activeFilterOptions and statusCodeOptions on en <-> zh-HK switch', () => {
    const transloco = TestBed.inject(TranslocoService);
    const fixture = TestBed.createComponent(ProjectsListComponent);
    const comp = fixture.componentInstance;

    expect(comp.activeFilterOptions().map((o) => o.label)).toEqual(['All', 'Active', 'Inactive']);
    expect(comp.statusCodeOptions()[0].label).toBe('On Track');

    transloco.setActiveLang('zh-HK');
    expect(comp.activeFilterOptions().map((o) => o.label)).toEqual(['全部', '啟用', '停用']);
    expect(comp.statusCodeOptions()[0].label).toBe('進度正常');
  });
});
