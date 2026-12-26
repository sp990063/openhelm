import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { TokenStorageService } from '../../../../core/auth/token-storage.service';
import { WorkPackageDetailResponse } from '../../../../core/models/work-package.models';
import { MetadataService } from '../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../core/services/project-context.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../../testing/testing-helpers';
import { WpWorkspaceStore } from '../../state/wp-workspace.store';
import { WpSplitPaneComponent } from './wp-split-pane.component';

function makeDetail(overrides: Partial<WorkPackageDetailResponse> = {}): WorkPackageDetailResponse {
  return {
    id: 1234,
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
    assigned_to_id: 2,
    assigned_to_login: 'alice',
    assigned_to_name: 'Alice',
    responsible_id: null,
    parent_id: null,
    hierarchy_path: '1234',
    depth: 0,
    subject: 'Implement Status Gate UI',
    description: 'Detailed spec',
    start_date: null,
    due_date: null,
    duration: null,
    done_ratio: 20,
    derived_done_ratio: null,
    estimated_hours: 8,
    derived_estimated_hours: null,
    remaining_hours: 6,
    schedule_manually: false,
    ignore_non_working_days: false,
    story_points: 3,
    sprint_id: null,
    position: 0,
    lock_version: 1,
    custom_data: {},
    created_at: '2026-12-01T00:00:00Z',
    updated_at: '2026-12-01T00:00:00Z',
    pending_approval: null,
    relations: [],
    journals: [],
    attachments: [],
    watchers: [],
    ...overrides,
  };
}

describe('WpSplitPaneComponent', () => {
  let store: WpWorkspaceStore;
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;
  let projectCtx: ProjectContextService;
  let metadata: MetadataService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [WpSplitPaneComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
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

  it('disables wp-subject-input for read-only viewer without edit_work_packages', async () => {
    storage.setUser({
      id: 5,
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
    projectCtx.currentPermissions.set({
      project_id: 10,
      is_admin: false,
      permissions: ['view_project', 'view_work_packages'],
    });
    store.detail.set(makeDetail());
    store.selectedWpId.set(1234);
    store.selectedTab.set('overview');

    const fixture = TestBed.createComponent(WpSplitPaneComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const subjInput = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="wp-subject-input"]',
    ) as HTMLInputElement;
    expect(subjInput).toBeTruthy();
    expect(subjInput.disabled).toBe(true);
  });

  it('blocks reject with empty/whitespace reason and displays delegation attribution note', async () => {
    storage.setUser({
      id: 2,
      org_id: 1,
      login: 'carol',
      firstname: 'Carol',
      lastname: 'Delegate',
      email: 'carol@openhelm.local',
      is_admin: false,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });
    projectCtx.currentPermissions.set({
      project_id: 10,
      is_admin: false,
      permissions: ['view_project', 'view_work_packages', 'approve_work_packages'],
    });

    const reqDetail = {
      id: 50,
      org_id: 1,
      work_package_id: 1234,
      gate_id: 1,
      gate_name: 'Director Signoff',
      require_comment_on_approve: false,
      from_status_id: 1,
      target_status_id: 2,
      reject_to_status_id: 1,
      requested_by_id: 4,
      current_step_order: 2,
      total_steps: 2,
      status: 'pending' as const,
      resolved_at: null,
      created_at: '2026-12-01T00:00:00Z',
      updated_at: '2026-12-01T00:00:00Z',
      decisions: [
        {
          id: 1,
          request_id: 50,
          step_id: 1,
          step_order: 1,
          approver_type: 'submitter_supervisor',
          step_name: 'Team Lead',
          role_id: null,
          expected_approver_id: 3,
          expected_approver_login: 'bob',
          actual_approver_id: 2,
          actual_approver_login: 'carol',
          delegation_id: 8,
          delegation_note: '由 carol 代 bob 批核',
          decision: 'approved' as const,
          reason: 'LGTM',
          decided_at: '2026-12-01T01:00:00Z',
          created_at: '2026-12-01T00:00:00Z',
        },
        {
          id: 2,
          request_id: 50,
          step_id: 2,
          step_order: 2,
          approver_type: 'project_supervisor',
          step_name: 'Director',
          role_id: null,
          expected_approver_id: 2,
          expected_approver_login: 'carol',
          actual_approver_id: null,
          actual_approver_login: null,
          delegation_id: null,
          delegation_note: null,
          decision: 'pending' as const,
          reason: null,
          decided_at: null,
          created_at: '2026-12-01T00:00:00Z',
        },
      ],
    };

    store.detail.set(makeDetail({ pending_approval: reqDetail }));
    store.approvals.set([reqDetail]);
    store.selectedWpId.set(1234);
    store.selectedTab.set('approvals');

    const fixture = TestBed.createComponent(WpSplitPaneComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).toContain('#1234');
    expect(el.textContent).toContain('由 carol 代 bob 批核');

    const rejectBtn = el.querySelector('[data-testid="approval-reject-btn"]') as HTMLButtonElement;
    const reasonInput = el.querySelector('[data-testid="approval-reason-input"]') as HTMLTextAreaElement;
    expect(rejectBtn.disabled).toBe(true);

    // Whitespace-only input keeps reject disabled and sends zero HTTP requests
    reasonInput.value = '   ';
    reasonInput.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(rejectBtn.disabled).toBe(true);
    rejectBtn.click();
    httpMock.expectNone('/api/v1/work-packages/1234/approvals/reject');
  });

  it('reverts wp-status-select on approval_locked_initiated and 422 error without reload', async () => {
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
    const wp = makeDetail({ id: 1234, status_id: 1, status_name: 'New', lock_version: 5 });
    store.projectId.set(10);
    store.detail.set(wp);
    store.selectedWpId.set(1234);
    store.selectedTab.set('overview');

    const fixture = TestBed.createComponent(WpSplitPaneComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    const statusModel = comp.statusModelRef!;
    expect(statusModel).toBeTruthy();

    // Simulate user selecting Closed (2), which triggers approval_locked_initiated: true
    statusModel.valueAccessor?.writeValue(2);
    statusModel.viewModel = 2;
    fixture.detectChanges();
    expect((fixture.nativeElement as HTMLElement).querySelector('[data-testid="wp-status-select"]')?.textContent).toContain('Closed');

    const lockPromise = comp.onStatusChange(2, statusModel);
    const patch1 = httpMock.expectOne({ method: 'PATCH', url: '/api/v1/work-packages/1234' });
    patch1.flush({
      ...wp,
      status_id: 1,
      status_name: 'New',
      lock_version: 5,
      approval_locked_initiated: true,
      pending_approval: null,
    });
    await Promise.resolve();
    httpMock.expectOne('/api/v1/approvals/pending').flush([]);
    httpMock.expectOne('/api/v1/work-packages/1234').flush(wp);
    httpMock.expectOne('/api/v1/work-packages/1234/approvals').flush([]);
    await lockPromise;
    fixture.detectChanges();

    expect(statusModel.control.value).toBe(1);
    expect((fixture.nativeElement as HTMLElement).querySelector('[data-testid="wp-status-select"]')?.textContent).toContain('New');

    // Simulate 422 transition error
    statusModel.valueAccessor?.writeValue(2);
    statusModel.viewModel = 2;
    fixture.detectChanges();
    expect((fixture.nativeElement as HTMLElement).querySelector('[data-testid="wp-status-select"]')?.textContent).toContain('Closed');

    const errPromise = comp.onStatusChange(2, statusModel);
    const patch2 = httpMock.expectOne({ method: 'PATCH', url: '/api/v1/work-packages/1234' });
    patch2.flush({ message: 'Invalid workflow transition' }, { status: 422, statusText: 'Unprocessable Entity' });
    await Promise.resolve();
    httpMock.expectOne('/api/v1/work-packages/1234').flush(wp);
    httpMock.expectOne('/api/v1/work-packages/1234/approvals').flush([]);
    await errPromise;
    fixture.detectChanges();

    expect(statusModel.control.value).toBe(1);
    expect((fixture.nativeElement as HTMLElement).querySelector('[data-testid="wp-status-select"]')?.textContent).toContain('New');
  });

  it('reverts wp-subject-input to server subject after 409 LOCK_CONFLICT reload', async () => {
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
    const wp = makeDetail({ id: 1234, subject: 'Primary E2E Task Edited', lock_version: 7 });
    store.projectId.set(10);
    store.detail.set(wp);
    store.selectedWpId.set(1234);
    store.selectedTab.set('overview');

    const fixture = TestBed.createComponent(WpSplitPaneComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const subjInput = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="wp-subject-input"]',
    ) as HTMLInputElement;
    subjInput.value = 'Stale Lock Attempt';
    subjInput.dispatchEvent(new Event('input'));
    const enterPromise = fixture.componentInstance.commitSubject();

    const patchReq = httpMock.expectOne({ method: 'PATCH', url: '/api/v1/work-packages/1234' });
    expect(patchReq.request.body).toEqual({ subject: 'Stale Lock Attempt', lock_version: 7 });
    patchReq.flush(
      { error: 'LOCK_CONFLICT', code: 'LOCK_CONFLICT', message: 'Optimistic lock conflict' },
      { status: 409, statusText: 'Conflict' },
    );
    await Promise.resolve();
    httpMock.expectOne('/api/v1/work-packages/1234').flush({ ...wp, lock_version: 8 });
    httpMock.expectOne('/api/v1/work-packages/1234/approvals').flush([]);
    await enterPromise;
    fixture.detectChanges();

    expect(subjInput.value).toBe('Primary E2E Task Edited');
  });

  it('serializes concurrent patchWorkPackage calls per WP and threads updated lock_version', async () => {
    const wp = makeDetail({ id: 1234, lock_version: 7, custom_data: {} });
    store.projectId.set(10);
    store.detail.set(wp);
    store.selectedWpId.set(1234);

    // Fire two concurrent mutations with the same initial lock_version 7
    const p1 = store.patchWorkPackage(1234, { custom_data: { cf_int: 99 }, lock_version: 7 });
    const p2 = store.patchWorkPackage(1234, { custom_data: { cf_bool: true }, lock_version: 7 });

    // Only the first PATCH should be in-flight initially
    const req1 = httpMock.expectOne({ method: 'PATCH', url: '/api/v1/work-packages/1234' });
    expect(req1.request.body).toEqual({ custom_data: { cf_int: 99 }, lock_version: 7 });
    req1.flush({
      ...wp,
      lock_version: 8,
      custom_data: { cf_int: 99 },
      pending_approval: null,
      approval_locked_initiated: false,
    });

    await Promise.resolve();
    httpMock.expectOne('/api/v1/work-packages/1234').flush({
      ...wp,
      lock_version: 8,
      custom_data: { cf_int: 99 },
    });
    httpMock.expectOne('/api/v1/work-packages/1234/approvals').flush([]);

    // Wait for p1 and queue handoff to fire req2
    await p1;
    await new Promise((r) => setTimeout(r, 0));

    const req2 = httpMock.expectOne({ method: 'PATCH', url: '/api/v1/work-packages/1234' });
    expect(req2.request.body).toEqual({ custom_data: { cf_bool: true }, lock_version: 8 });
    req2.flush({
      ...wp,
      lock_version: 9,
      custom_data: { cf_int: 99, cf_bool: true },
      pending_approval: null,
      approval_locked_initiated: false,
    });

    await Promise.resolve();
    httpMock.expectOne('/api/v1/work-packages/1234').flush({
      ...wp,
      lock_version: 9,
      custom_data: { cf_int: 99, cf_bool: true },
    });
    httpMock.expectOne('/api/v1/work-packages/1234/approvals').flush([]);
    await p2;

    expect(store.detail()?.lock_version).toBe(9);
    expect(store.detail()?.custom_data).toEqual({ cf_int: 99, cf_bool: true });
  });

  it('renders available custom actions and executes selected action', async () => {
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
    const ca = {
      id: 42,
      org_id: 1,
      name: 'Escalate Task',
      description: null,
      position: 1,
      conditions: {},
      actions: { status_id: 2 },
      created_at: '',
      updated_at: '',
    };
    const wp = makeDetail({ id: 1234, lock_version: 3, available_custom_actions: [ca] });
    store.projectId.set(10);
    store.detail.set(wp);
    store.availableCustomActions.set([ca]);
    store.selectedWpId.set(1234);

    const fixture = TestBed.createComponent(WpSplitPaneComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const btn = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="custom-action-42"]',
    ) as HTMLButtonElement;
    expect(btn).toBeTruthy();
    expect(btn.textContent).toContain('Escalate Task');

    const execPromise = store.executeCustomAction(1234, 42);
    const req = httpMock.expectOne({
      method: 'POST',
      url: '/api/v1/work-packages/1234/custom-actions/42/execute',
    });
    expect(req.request.body).toEqual({ lock_version: 3 });
    req.flush({
      ...wp,
      status_id: 2,
      lock_version: 4,
      pending_approval: null,
      approval_locked_initiated: false,
    });
    await Promise.resolve();
    httpMock.expectOne('/api/v1/work-packages/1234').flush({ ...wp, status_id: 2, lock_version: 4 });
    httpMock.expectOne('/api/v1/work-packages/1234/approvals').flush([]);
    const ok = await execPromise;
    expect(ok).toBe(true);
    expect(store.detail()?.status_id).toBe(2);
  });
});
