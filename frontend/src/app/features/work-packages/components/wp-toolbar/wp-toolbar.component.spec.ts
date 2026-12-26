import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { TokenStorageService } from '../../../../core/auth/token-storage.service';
import { SavedQueryDto } from '../../../../core/models/work-package.models';
import { MetadataService } from '../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../core/services/project-context.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../../testing/testing-helpers';
import { WpWorkspaceStore } from '../../state/wp-workspace.store';
import { WpToolbarComponent } from './wp-toolbar.component';

function makeQuery(overrides: Partial<SavedQueryDto> = {}): SavedQueryDto {
  return {
    id: 11,
    org_id: 1,
    project_id: 10,
    user_id: 1,
    name: 'My Query',
    is_public: false,
    starred: false,
    include_subprojects: true,
    show_hierarchies: true,
    display_sums: false,
    filters: [],
    columns: [],
    sort_by: [['id', 'desc']],
    group_by: null,
    timeline_visible: false,
    timeline_zoom_level: null,
    timestamps: [],
    options: {},
    created_at: '',
    updated_at: '',
    ...overrides,
  };
}

describe('WpToolbarComponent', () => {
  let store: WpWorkspaceStore;
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;
  let projectCtx: ProjectContextService;
  let metadata: MetadataService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [WpToolbarComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
        WpWorkspaceStore,
      ],
    }).compileComponents();
    store = TestBed.inject(WpWorkspaceStore);
    httpMock = TestBed.inject(HttpTestingController);
    storage = TestBed.inject(TokenStorageService);
    projectCtx = TestBed.inject(ProjectContextService);
    metadata = TestBed.inject(MetadataService);
  });

  afterEach(() => {
    localStorage.clear();
  });

  it('hides wp-toolbar-create-btn for Viewer on global /work-packages and allows only when add_work_packages is granted', async () => {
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
    store.projectId.set(null);
    projectCtx.permissionsByProjectId.set({
      10: { project_id: 10, is_admin: false, permissions: ['view_project', 'view_work_packages'] },
    });

    const fixture = TestBed.createComponent(WpToolbarComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    expect(fixture.componentInstance.canCreateWp()).toBe(false);
    expect((fixture.nativeElement as HTMLElement).querySelector('[data-testid="wp-toolbar-create-btn"]')).toBeNull();

    // Grant add_work_packages on another project -> enabled
    projectCtx.permissionsByProjectId.set({
      10: { project_id: 10, is_admin: false, permissions: ['view_project', 'view_work_packages'] },
      11: { project_id: 11, is_admin: false, permissions: ['view_project', 'add_work_packages'] },
    });
    fixture.detectChanges();
    expect(fixture.componentInstance.canCreateWp()).toBe(true);
    expect((fixture.nativeElement as HTMLElement).querySelector('[data-testid="wp-toolbar-create-btn"]')).toBeTruthy();
  });

  it('updates active saved query via PATCH by default and supports Save as New via POST', async () => {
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
    const q = makeQuery({ id: 11, project_id: 10, name: 'QueryV1' });
    store.projectId.set(10);
    store.savedQueries.set([q]);
    store.applyQuery(q);

    const fixture = TestBed.createComponent(WpToolbarComponent);
    fixture.detectChanges();
    const comp = fixture.componentInstance;

    comp.openSaveQueryDialog();
    comp.queryName.set('QueryV1 Updated');
    const patchPromise = comp.commitSaveQuery(false);

    const patchReq = httpMock.expectOne('/api/v1/queries/11');
    expect(patchReq.request.method).toBe('PATCH');
    expect(patchReq.request.body.name).toBe('QueryV1 Updated');
    const updatedQ = { ...q, name: 'QueryV1 Updated' };
    patchReq.flush(updatedQ);
    await Promise.resolve();
    httpMock.expectOne('/api/v1/queries?project_id=10').flush([updatedQ]);
    await patchPromise;
    expect(store.activeQueryId()).toBe(11);

    // Explicit Save as New issues POST /api/v1/queries
    comp.openSaveQueryDialog();
    comp.queryName.set('QueryV2 Copy');
    const postPromise = comp.commitSaveQuery(true);
    const postReq = httpMock.expectOne('/api/v1/queries');
    expect(postReq.request.method).toBe('POST');
    expect(postReq.request.body.name).toBe('QueryV2 Copy');
    const createdQ = makeQuery({ id: 12, project_id: 10, name: 'QueryV2 Copy' });
    postReq.flush(createdQ);
    await Promise.resolve();
    httpMock.expectOne('/api/v1/queries?project_id=10').flush([updatedQ, createdQ]);
    await postPromise;
    expect(store.activeQueryId()).toBe(12);
  });

  it('omits * / !* from type_id and author_id and includes ~ for string/text custom_field filters', () => {
    metadata.customFields.set([
      {
        id: 7,
        org_id: 1,
        customized_type: 'WorkPackage',
        name: 'Summary Note',
        field_key: 'summary_note',
        field_format: 'string',
        is_required: false,
        is_for_all: true,
        is_filter: true,
        searchable: true,
        editable: true,
        multi_value: false,
        admin_only: false,
        default_value: null,
        position: 1,
        settings: {},
        options: [],
        project_ids: [],
        type_ids: [],
        created_at: '',
        updated_at: '',
      },
    ]);

    const fixture = TestBed.createComponent(WpToolbarComponent);
    const comp = fixture.componentInstance;

    const typeOps = comp.operatorOptionsFor('type_id').map((o) => o.value);
    expect(typeOps).toEqual(['=', '!']);
    const authorOps = comp.operatorOptionsFor('author_id').map((o) => o.value);
    expect(authorOps).toEqual(['=', '!']);
    const cfOps = comp.operatorOptionsFor('custom_field_7').map((o) => o.value);
    expect(cfOps).toContain('~');
  });

  it('exports work packages as CSV/XLSX with active query params and handles Blob JSON errors', async () => {
    const q = makeQuery({ id: 21, project_id: 10, columns: ['id', 'subject', 'status'] });
    store.savedQueries.set([q]);
    store.applyQuery(q);
    store.projectId.set(10);
    store.quickSearch.set('香港');
    store.groupBy.set('status_id');
    store.showSums.set(true);

    const createUrlSpy = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:mock-wp');
    const revokeUrlSpy = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined);
    const messages = TestBed.inject(MessageService);
    const msgSpy = vi.spyOn(messages, 'add');

    const fixture = TestBed.createComponent(WpToolbarComponent);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;

    const csvBtn = el.querySelector('[data-testid="wp-export-csv-btn"] button, [data-testid="wp-export-csv-btn"]') as HTMLElement;
    expect(csvBtn).toBeTruthy();
    const csvPromise = fixture.componentInstance.exportWorkPackages('csv');

    const csvReq = httpMock.expectOne((r) => r.url === '/api/v1/exports/work-packages');
    expect(csvReq.request.method).toBe('GET');
    expect(csvReq.request.params.get('format')).toBe('csv');
    expect(csvReq.request.params.get('project_id')).toBe('10');
    expect(csvReq.request.params.get('group_by')).toBe('status_id');
    expect(csvReq.request.params.get('show_sums')).toBe('true');
    expect(csvReq.request.params.get('filters')).toContain('香港');
    expect(csvReq.request.params.get('columns')).toBe('["id","subject","status"]');
    expect(csvReq.request.responseType).toBe('blob');
    csvReq.flush(new Blob(['\ufeffid,subject\n'], { type: 'text/csv' }));
    await csvPromise;

    expect(createUrlSpy).toHaveBeenCalledTimes(1);
    expect(fixture.componentInstance.exportingFormat()).toBeNull();

    // Error Blob JSON -> MessageService.add
    const xlsxPromise = fixture.componentInstance.exportWorkPackages('xlsx');
    const xlsxReq = httpMock.expectOne((r) => r.url === '/api/v1/exports/work-packages');
    expect(xlsxReq.request.params.get('format')).toBe('xlsx');
    const errBlob = new Blob([JSON.stringify({ message: 'Export limit exceeded' })], {
      type: 'application/json',
    });
    xlsxReq.flush(errBlob, { status: 422, statusText: 'Unprocessable Entity' });
    await xlsxPromise;

    expect(msgSpy).toHaveBeenCalledWith(
      expect.objectContaining({ severity: 'error', detail: 'Export limit exceeded' }),
    );
    expect(fixture.componentInstance.exportingFormat()).toBeNull();

    createUrlSpy.mockRestore();
    revokeUrlSpy.mockRestore();
  });

  it('reactively updates groupByOptions, filterFieldOptions, sortFieldOptions, and rendered p-select label on en <-> zh-HK switch without WP.NO_GROUP leakage', async () => {
    const transloco = TestBed.inject(TranslocoService);
    const fixture = TestBed.createComponent(WpToolbarComponent);
    store.groupBy.set(null);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    const el = fixture.nativeElement as HTMLElement;

    expect(comp.groupByOptions()[0].label).toBe('(None)');
    expect(comp.filterFieldOptions()[0].label).toBe('Status');
    expect(comp.sortFieldOptions()[1].label).toBe('Subject');
    expect(el.textContent).toContain('(None)');
    expect(el.textContent).not.toContain('WP.NO_GROUP');

    transloco.setActiveLang('zh-HK');
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(comp.groupByOptions()[0].label).toBe('（無分組）');
    expect(comp.filterFieldOptions()[0].label).toBe('狀態');
    expect(comp.sortFieldOptions()[1].label).toBe('主旨');
    expect(el.textContent).toContain('（無分組）');
    expect(el.textContent).not.toContain('(None)');
    expect(el.textContent).not.toContain('WP.NO_GROUP');

    transloco.setActiveLang('en');
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(comp.groupByOptions()[0].label).toBe('(None)');
    expect(el.textContent).toContain('(None)');
    expect(el.textContent).not.toContain('（無分組）');
    expect(el.textContent).not.toContain('WP.NO_GROUP');
  });
});
