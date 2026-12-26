import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { TokenStorageService } from '../../../../core/auth/token-storage.service';
import { WorkPackageDto } from '../../../../core/models/shell.models';
import { MetadataService } from '../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../core/services/project-context.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../../testing/testing-helpers';
import { WpWorkspaceStore } from '../../state/wp-workspace.store';
import { WpTreeTableComponent } from './wp-tree-table.component';

function makeWp(overrides: Partial<WorkPackageDto>): WorkPackageDto {
  return {
    id: 1,
    org_id: 1,
    project_id: 10,
    project_identifier: 'demo',
    project_name: 'Demo',
    type_id: 1,
    type_name: 'Task',
    type_color: '#1A67A3',
    status_id: 1,
    status_name: 'New',
    status_color: '#1A67A3',
    status_is_closed: false,
    status_is_readonly: false,
    priority_id: 1,
    priority_name: 'Normal',
    priority_color: '#737373',
    category_id: null,
    category_name: null,
    version_id: null,
    version_name: null,
    author_id: 1,
    author_login: 'admin',
    author_name: 'Admin',
    assigned_to_id: null,
    assigned_to_login: null,
    assigned_to_name: null,
    responsible_id: null,
    parent_id: null,
    hierarchy_path: '1',
    depth: 0,
    subject: 'Sample WP',
    description: null,
    start_date: null,
    due_date: null,
    duration: null,
    done_ratio: 0,
    derived_done_ratio: null,
    estimated_hours: 10,
    derived_estimated_hours: null,
    remaining_hours: 10,
    schedule_manually: false,
    ignore_non_working_days: false,
    story_points: 5,
    sprint_id: null,
    position: 0,
    lock_version: 2,
    custom_data: {},
    created_at: '',
    updated_at: '',
    ...overrides,
  };
}

describe('WpTreeTableComponent & WpWorkspaceStore', () => {
  let store: WpWorkspaceStore;
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;
  let projectCtx: ProjectContextService;
  let metadata: MetadataService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [WpTreeTableComponent, provideTestTransloco()],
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

  it('computes hierarchy indentation gracefully including orphan roots and supports expand/collapse', () => {
    const parent = makeWp({ id: 10, parent_id: null, hierarchy_path: '10', depth: 0, subject: 'Parent' });
    const child = makeWp({ id: 11, parent_id: 10, hierarchy_path: '10.11', depth: 1, subject: 'Child' });
    // Orphan whose parent #99 is filtered out should sit at indentLevel 0
    const orphan = makeWp({ id: 12, parent_id: 99, hierarchy_path: '99.12', depth: 1, subject: 'Orphan Root' });

    store.showHierarchies.set(true);
    store.items.set([parent, child, orphan]);

    const rows = store.flattenedRows();
    expect(rows.length).toBe(3);
    expect(rows[0].kind === 'wp' && rows[0].indentLevel).toBe(0);
    expect(rows[0].kind === 'wp' && rows[0].hasChildren).toBe(true);
    expect(rows[1].kind === 'wp' && rows[1].indentLevel).toBe(1);
    expect(rows[2].kind === 'wp' && rows[2].indentLevel).toBe(0);

    // Collapsing parent hides child
    store.toggleCollapse(10);
    const collapsedRows = store.flattenedRows();
    expect(collapsedRows.length).toBe(2);
    expect(collapsedRows.map((r) => (r.kind === 'wp' ? r.wp.id : -1))).toEqual([10, 12]);
  });

  it('renders sums footer and handles approval_locked_initiated on inline status PATCH', async () => {
    const wp = makeWp({ id: 55, subject: 'Gate Item', status_id: 1, lock_version: 3 });
    store.items.set([wp]);
    store.showSums.set(true);
    store.sums.set({ count: 1, estimated_hours: 79, remaining_hours: 40, story_points: 8 });

    const fixture = TestBed.createComponent(WpTreeTableComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const tableEl = (fixture.nativeElement as HTMLElement).querySelector('[data-testid="wp-tree-table"]')!;
    expect(tableEl).toBeTruthy();
    expect(tableEl.textContent).toContain('79');

    const patchPromise = store.patchWorkPackage(55, { status_id: 2, lock_version: 3 });
    const patchReq = httpMock.expectOne('/api/v1/work-packages/55');
    expect(patchReq.request.method).toBe('PATCH');
    expect(patchReq.request.body).toEqual({ status_id: 2, lock_version: 3 });
    patchReq.flush({
      ...wp,
      status_id: 1,
      approval_locked_initiated: true,
      pending_approval: {
        id: 77,
        org_id: 1,
        work_package_id: 55,
        gate_id: 3,
        gate_name: 'PM Signoff',
        require_comment_on_approve: false,
        from_status_id: 1,
        target_status_id: 2,
        reject_to_status_id: 1,
        requested_by_id: 1,
        current_step_order: 1,
        total_steps: 1,
        status: 'pending',
        resolved_at: null,
        created_at: '',
        updated_at: '',
        decisions: [],
      },
    });
    await Promise.resolve();
    httpMock.expectOne('/api/v1/approvals/pending').flush([]);
    await patchPromise;

    expect(store.approvalLockInitiated()).toBe(true);
    expect(store.items()[0].status_id).toBe(1);
  });

  it('fails closed on global /work-packages and cross-project rows for non-admin Viewer', async () => {
    storage.setUser({
      id: 9,
      org_id: 1,
      login: 'viewer',
      firstname: 'View',
      lastname: 'Only',
      email: 'viewer@openhelm.local',
      is_admin: false,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });
    // Viewer has read-only perms on project 10, edit+assign on project 20, unknown on project 30
    projectCtx.currentPermissions.set(null);
    projectCtx.permissionsByProjectId.set({
      10: { project_id: 10, is_admin: false, permissions: ['view_project', 'view_work_packages'] },
      20: {
        project_id: 20,
        is_admin: false,
        permissions: ['view_project', 'view_work_packages', 'edit_work_packages', 'assign_work_packages'],
      },
    });
    metadata.statuses.set([
      {
        id: 1,
        org_id: 1,
        name: 'New',
        color: '#1A67A3',
        position: 1,
        category: 'to_do',
        is_closed: false,
        is_default: true,
        is_readonly: false,
        default_done_ratio: 0,
        excluded_from_totals: false,
        created_at: '',
        updated_at: '',
      },
    ]);

    const wpReadonlyProj = makeWp({ id: 1, project_id: 10, subject: 'Viewer Row' });
    const wpEditableProj = makeWp({ id: 2, project_id: 20, subject: 'Member Row' });
    const wpUnknownProj = makeWp({ id: 3, project_id: 30, subject: 'Unknown Perms Row' });
    store.items.set([wpReadonlyProj, wpEditableProj, wpUnknownProj]);

    const fixture = TestBed.createComponent(WpTreeTableComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    expect(comp.canEditWp(wpReadonlyProj)).toBe(false);
    expect(comp.canAssignWp(wpReadonlyProj)).toBe(false);
    expect(comp.canEditWp(wpUnknownProj)).toBe(false);
    expect(comp.canAssignWp(wpUnknownProj)).toBe(false);
    expect(comp.canEditWp(wpEditableProj)).toBe(true);
    expect(comp.canAssignWp(wpEditableProj)).toBe(true);
  });

  it('reverts inline table <select> on 422 PATCH error', async () => {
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
    metadata.statuses.set([
      {
        id: 1,
        org_id: 1,
        name: 'New',
        color: '#1A67A3',
        position: 1,
        category: 'to_do',
        is_closed: false,
        is_default: true,
        is_readonly: false,
        default_done_ratio: 0,
        excluded_from_totals: false,
        created_at: '',
        updated_at: '',
      },
      {
        id: 2,
        org_id: 1,
        name: 'Closed',
        color: '#333333',
        position: 2,
        category: 'closed',
        is_closed: true,
        is_default: false,
        is_readonly: false,
        default_done_ratio: 100,
        excluded_from_totals: false,
        created_at: '',
        updated_at: '',
      },
    ]);
    const wp = makeWp({ id: 88, status_id: 1, status_name: 'New', lock_version: 4 });
    store.items.set([wp]);

    const fixture = TestBed.createComponent(WpTreeTableComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const selectEl = (fixture.nativeElement as HTMLElement).querySelector('select') as HTMLSelectElement;
    expect(selectEl).toBeTruthy();
    const initialDomVal = selectEl.value;
    expect(selectEl.options[selectEl.selectedIndex]?.textContent?.trim()).toBe('New');

    // Change select to Closed (index 1 -> Closed)
    selectEl.value = selectEl.options[1].value;
    selectEl.dispatchEvent(new Event('change'));

    const req = httpMock.expectOne({ method: 'PATCH', url: '/api/v1/work-packages/88' });
    req.flush({ message: 'Forbidden transition' }, { status: 422, statusText: 'Unprocessable Entity' });
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    expect(selectEl.value).toBe(initialDomVal);
    expect(selectEl.options[selectEl.selectedIndex]?.textContent?.trim()).toBe('New');
  });

  it('skips GET /api/v1/queries when non-admin lacks view_queries permission', async () => {
    storage.setUser({
      id: 7,
      org_id: 1,
      login: 'noqueries',
      firstname: 'No',
      lastname: 'Queries',
      email: 'nq@openhelm.local',
      is_admin: false,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });
    projectCtx.permissionsByProjectId.set({
      10: { project_id: 10, is_admin: false, permissions: ['view_project', 'view_work_packages'] },
    });
    store.projectId.set(10);

    await store.loadSavedQueries();
    httpMock.expectNone('/api/v1/queries?project_id=10');
    expect(store.savedQueries()).toEqual([]);
  });

  it('renders role="row" checkboxes and supports select-all and bulk execution', async () => {
    const wp1 = makeWp({ id: 101, subject: 'Bulk One' });
    const wp2 = makeWp({ id: 102, subject: 'Bulk Two' });
    store.items.set([wp1, wp2]);

    const fixture = TestBed.createComponent(WpTreeTableComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const rows = el.querySelectorAll('[role="row"]');
    expect(rows.length).toBe(2);

    const cb1 = el.querySelector('[data-testid="wp-row-checkbox-101"]') as HTMLInputElement;
    expect(cb1).toBeTruthy();
    cb1.click();
    fixture.detectChanges();
    expect(store.selectedWpIds().has(101)).toBe(true);
    expect(store.selectedWpIds().has(102)).toBe(false);

    const selectAll = el.querySelector('[data-testid="wp-select-all"]') as HTMLInputElement;
    selectAll.click();
    fixture.detectChanges();
    expect(store.selectedWpIds().has(101)).toBe(true);
    expect(store.selectedWpIds().has(102)).toBe(true);
  });

  it('reactively updates WP.NO_GROUP group row label in flattenedRows across en <-> zh-HK switch', async () => {
    const transloco = TestBed.inject(TranslocoService);
    const unassignedWp = makeWp({
      id: 201,
      subject: 'Unassigned Task',
      assigned_to_id: null,
      assigned_to_name: null,
      assigned_to_login: null,
    });
    store.groupBy.set('assigned_to_id');
    store.items.set([unassignedWp]);

    const fixture = TestBed.createComponent(WpTreeTableComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    let groupRow = store.flattenedRows().find((r) => r.kind === 'group');
    expect(groupRow?.kind === 'group' ? groupRow.label : null).toBe('(None)');

    transloco.setActiveLang('zh-HK');
    fixture.detectChanges();

    groupRow = store.flattenedRows().find((r) => r.kind === 'group');
    expect(groupRow?.kind === 'group' ? groupRow.label : null).toBe('（無分組）');

    transloco.setActiveLang('en');
    fixture.detectChanges();

    groupRow = store.flattenedRows().find((r) => r.kind === 'group');
    expect(groupRow?.kind === 'group' ? groupRow.label : null).toBe('(None)');
  });
});
