import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { TranslocoService } from '@jsverse/transloco';
import { ConfirmationService, MessageService } from '@openng/optimus-ui/api';
import { of } from 'rxjs';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { MetadataService } from '../../core/services/metadata.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { provideTestTransloco, ZONELESS_TEST_PROVIDERS } from '../../testing/testing-helpers';
import { BoardsListPageComponent } from './boards-list-page.component';
import { CreateBoardDialogComponent } from './components/create-board-dialog.component';

describe('BoardsListPageComponent & CreateBoardDialogComponent', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [BoardsListPageComponent, CreateBoardDialogComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
        ConfirmationService,
        {
          provide: ActivatedRoute,
          useValue: { paramMap: of(convertToParamMap({ identifier: 'alpha' })) },
        },
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
    storage = TestBed.inject(TokenStorageService);
    storage.setToken('tok-admin');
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
  });

  afterEach(() => {
    localStorage.clear();
  });

  it('renders module-disabled-state when boards module is disabled for project', async () => {
    const fixture = TestBed.createComponent(BoardsListPageComponent);
    fixture.detectChanges();

    const projReq = httpMock.expectOne('/api/v1/projects/alpha');
    projReq.flush({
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

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/projects/10/my-permissions').flush({
      project_id: 10,
      is_admin: true,
      permissions: ['view_project', 'view_work_packages', 'manage_boards'],
    });

    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="module-disabled-state"]')).toBeTruthy();
  });

  it('lists project boards and validates custom_field requirement in CreateBoardDialogComponent', async () => {
    const fixture = TestBed.createComponent(BoardsListPageComponent);
    fixture.detectChanges();

    const projReq = httpMock.expectOne('/api/v1/projects/alpha');
    projReq.flush({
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
      enabled_modules: ['work_package_tracking', 'boards'],
      custom_data: {},
      settings: {},
      created_at: '',
      updated_at: '',
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/projects/10/my-permissions').flush({
      project_id: 10,
      is_admin: true,
      permissions: ['view_project', 'view_work_packages', 'manage_boards'],
    });

    await new Promise((r) => setTimeout(r, 10));
    const boardsReq = httpMock.expectOne('/api/v1/projects/10/boards');
    boardsReq.flush([
      {
        id: 5,
        org_id: 1,
        project_id: 10,
        project_identifier: 'alpha',
        project_name: 'Alpha',
        sprint_id: null,
        name: 'Sprint Status Board',
        board_mode: 'status',
        custom_field_id: null,
        custom_field_name: null,
        custom_field_key: null,
        filters: [],
        options: {},
        position: 0,
        column_count: 3,
        card_count: 2,
        created_at: '',
        updated_at: '',
      },
    ]);

    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).toContain('Sprint Status Board');
    expect(el.querySelector('[data-testid="new-board-btn"]')).toBeTruthy();

    // Test CreateBoardDialogComponent 7 modes & custom_field guard
    const dlgFixture = TestBed.createComponent(CreateBoardDialogComponent);
    const dlg = dlgFixture.componentInstance;
    dlg.fixedProjectId = 10;
    dlg.visible = true;
    dlg.ngOnChanges();
    expect(dlg.modeOptions().length).toBe(7);

    dlg.name.set('CF Board');
    dlg.onModeChange('custom_field');
    expect(dlg.canSubmit()).toBe(false);

    dlg.customFieldId.set(99);
    expect(dlg.canSubmit()).toBe(true);

    // Reactive i18n update on modeOptions
    const transloco = TestBed.inject(TranslocoService);
    transloco.setActiveLang('zh-HK');
    await new Promise((r) => setTimeout(r, 10));
    expect(dlg.modeOptions().find((m) => m.value === 'free')?.label).toBe('自由分欄');
  });

  it('resets stale project-scoped customFieldId when switching projects on Global /boards (!fixedProjectId)', async () => {
    const projectCtx = TestBed.inject(ProjectContextService);
    const metadata = TestBed.inject(MetadataService);

    projectCtx.projects.set([
      {
        id: 10,
        org_id: 1,
        identifier: 'alpha',
        name: 'Project Alpha',
        description: null,
        public: false,
        active: true,
        parent_id: null,
        path: '10',
        status_code: 'on_track',
        status_explanation: null,
        enabled_modules: ['work_package_tracking', 'boards'],
        custom_data: {},
        settings: {},
        created_at: '',
        updated_at: '',
      },
      {
        id: 20,
        org_id: 1,
        identifier: 'beta',
        name: 'Project Beta',
        description: null,
        public: false,
        active: true,
        parent_id: null,
        path: '20',
        status_code: 'on_track',
        status_explanation: null,
        enabled_modules: ['work_package_tracking', 'boards'],
        custom_data: {},
        settings: {},
        created_at: '',
        updated_at: '',
      },
    ]);

    metadata.customFields.set([
      {
        id: 55,
        org_id: 1,
        customized_type: 'WorkPackage',
        name: 'Alpha Only Field',
        field_key: 'alpha_only',
        field_format: 'int',
        is_required: false,
        is_for_all: false,
        is_filter: true,
        searchable: true,
        editable: true,
        multi_value: false,
        admin_only: false,
        default_value: null,
        position: 0,
        settings: {},
        options: [],
        project_ids: [10],
        type_ids: [],
        created_at: '',
        updated_at: '',
      },
      {
        id: 56,
        org_id: 1,
        customized_type: 'WorkPackage',
        name: 'Beta Only Field',
        field_key: 'beta_only',
        field_format: 'string',
        is_required: false,
        is_for_all: false,
        is_filter: true,
        searchable: true,
        editable: true,
        multi_value: false,
        admin_only: false,
        default_value: null,
        position: 1,
        settings: {},
        options: [],
        project_ids: [20],
        type_ids: [],
        created_at: '',
        updated_at: '',
      },
      {
        id: 57,
        org_id: 1,
        customized_type: 'WorkPackage',
        name: 'Shared Global Field',
        field_key: 'shared_global',
        field_format: 'bool',
        is_required: false,
        is_for_all: true,
        is_filter: true,
        searchable: true,
        editable: true,
        multi_value: false,
        admin_only: false,
        default_value: null,
        position: 2,
        settings: {},
        options: [],
        project_ids: [],
        type_ids: [],
        created_at: '',
        updated_at: '',
      },
    ]);
    metadata.loaded.set(true);

    const dlgFixture = TestBed.createComponent(CreateBoardDialogComponent);
    const dlg = dlgFixture.componentInstance;
    dlg.fixedProjectId = null;
    dlg.visible = true;
    dlg.ngOnChanges();
    dlgFixture.detectChanges();

    expect(dlg.selectedProjectId()).toBe(10);
    dlg.name.set('Global CF Board');
    dlg.onModeChange('custom_field');
    expect(dlg.customFieldOptions().map((o) => o.value)).toEqual([55, 57]);

    dlg.customFieldId.set(55);
    expect(dlg.canSubmit()).toBe(true);

    // Switch to Project Beta via onProjectChange -> stale Project Alpha CF 55 must reset to null
    dlg.onProjectChange(20);
    dlgFixture.detectChanges();
    expect(dlg.selectedProjectId()).toBe(20);
    expect(dlg.customFieldOptions().map((o) => o.value)).toEqual([56, 57]);
    expect(dlg.customFieldId()).toBeNull();
    expect(dlg.canSubmit()).toBe(false);

    // Also verify direct signal mutation + effect() clears stale CF on project switch
    dlg.customFieldId.set(56);
    expect(dlg.canSubmit()).toBe(true);
    dlg.selectedProjectId.set(10);
    dlgFixture.detectChanges();
    expect(dlg.customFieldId()).toBeNull();
    expect(dlg.canSubmit()).toBe(false);

    // Shared CF (is_for_all: true) survives switching from Project Alpha to Project Beta
    dlg.customFieldId.set(57);
    expect(dlg.canSubmit()).toBe(true);
    dlg.onProjectChange(20);
    dlgFixture.detectChanges();
    expect(dlg.customFieldId()).toBe(57);
    expect(dlg.canSubmit()).toBe(true);
  });
});
