import { CdkDragDrop } from '@angular/cdk/drag-drop';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { ConfirmationService, MessageService } from '@openng/optimus-ui/api';
import { of } from 'rxjs';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { BoardCardDto } from '../../core/models/board.models';
import { provideTestTransloco, ZONELESS_TEST_PROVIDERS } from '../../testing/testing-helpers';
import { BoardDetailPageComponent } from './board-detail-page.component';

function makeWp(id: number, statusId: number, subject: string) {
  return {
    id,
    org_id: 1,
    project_id: 10,
    project_identifier: 'alpha',
    project_name: 'Alpha',
    type_id: 1,
    type_name: 'Task',
    type_color: '#1A67A3',
    status_id: statusId,
    status_name: statusId === 1 ? 'New' : 'Done',
    status_color: '#1A67A3',
    status_is_closed: statusId === 2,
    status_is_readonly: false,
    priority_id: null,
    priority_name: null,
    priority_color: null,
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
    hierarchy_path: String(id),
    depth: 0,
    subject,
    description: null,
    start_date: null,
    due_date: null,
    duration: null,
    done_ratio: 0,
    derived_done_ratio: null,
    estimated_hours: null,
    derived_estimated_hours: null,
    remaining_hours: null,
    schedule_manually: true,
    ignore_non_working_days: false,
    story_points: 5,
    sprint_id: null,
    backlog_bucket_id: null,
    position: 0,
    lock_version: 1,
    custom_data: {},
    created_at: '',
    updated_at: '',
  };
}

describe('BoardDetailPageComponent', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [BoardDetailPageComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
        ConfirmationService,
        {
          provide: ActivatedRoute,
          useValue: { paramMap: of(convertToParamMap({ identifier: 'alpha', boardId: '7' })) },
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

  async function initBoard(mode: 'free' | 'status') {
    const fixture = TestBed.createComponent(BoardDetailPageComponent);
    fixture.detectChanges();

    httpMock.expectOne('/api/v1/projects/alpha').flush({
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
      permissions: ['view_project', 'view_work_packages', 'edit_work_packages', 'manage_boards'],
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/boards/7').flush({
      id: 7,
      org_id: 1,
      project_id: 10,
      project_identifier: 'alpha',
      project_name: 'Alpha',
      sprint_id: null,
      name: mode === 'free' ? 'Free Board' : 'Status Board',
      board_mode: mode,
      custom_field_id: null,
      custom_field_name: null,
      custom_field_key: null,
      filters: [],
      options: {},
      position: 0,
      column_count: 2,
      card_count: 1,
      created_at: '',
      updated_at: '',
      columns: [
        {
          id: 101,
          org_id: 1,
          board_id: 7,
          name: 'To Do',
          match_value: mode === 'free' ? null : 1,
          color: '#64748B',
          position: 0,
          wip_limit: null,
          created_at: '',
          updated_at: '',
          cards: [
            {
              work_package_id: 50,
              column_id: 101,
              position: 0,
              has_pending_approval: false,
              work_package: makeWp(50, 1, 'Gated Card'),
            },
          ],
        },
        {
          id: 102,
          org_id: 1,
          board_id: 7,
          name: 'Done',
          match_value: mode === 'free' ? null : 2,
          color: '#16A34A',
          position: 1,
          wip_limit: null,
          created_at: '',
          updated_at: '',
          cards: [],
        },
      ],
    });

    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();
    return fixture;
  }

  it('renders kanban-board and supports Free mode column add, rename, reorder, delete', async () => {
    const fixture = await initBoard('free');
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="kanban-board"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="board-add-column-btn"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="board-card-50"]')).toBeTruthy();

    const store = fixture.componentInstance.store;
    const addPromise = store.addColumn('Blocked');
    httpMock.expectOne('/api/v1/boards/7/columns').flush({
      id: 103,
      org_id: 1,
      board_id: 7,
      name: 'Blocked',
      match_value: null,
      color: null,
      position: 2,
      wip_limit: null,
      cards: [],
      created_at: '',
      updated_at: '',
    });
    expect(await addPromise).toBe(true);
    expect(store.columns().length).toBe(3);

    const renamePromise = store.renameColumn(103, 'QA Review');
    httpMock.expectOne('/api/v1/boards/7/columns/103').flush({
      id: 103,
      org_id: 1,
      board_id: 7,
      name: 'QA Review',
      match_value: null,
      color: null,
      position: 2,
      wip_limit: null,
      cards: [],
      created_at: '',
      updated_at: '',
    });
    expect(await renamePromise).toBe(true);
    expect(store.columns()[2].name).toBe('QA Review');

    const delPromise = store.deleteColumn(103);
    httpMock.expectOne('/api/v1/boards/7/columns/103').flush(null);
    expect(await delPromise).toBe(true);
    expect(store.columns().length).toBe(2);
  });

  it('reverts card and displays localized error banner on 403 APPROVAL_GATE_LOCKED move', async () => {
    const fixture = await initBoard('status');
    const store = fixture.componentInstance.store;

    const srcCards = store.columns()[0].cards;
    const dstCards = store.columns()[1].cards;
    const dropEvent = {
      previousIndex: 0,
      currentIndex: 0,
      item: { data: srcCards[0] },
      previousContainer: { id: '101', data: srcCards },
      container: { id: '102', data: dstCards },
    } as unknown as CdkDragDrop<BoardCardDto[]>;

    const movePromise = store.moveCard(dropEvent, 102);

    // Optimistically moved to col 102 before HTTP response
    expect(store.columns()[0].cards.length).toBe(0);
    expect(store.columns()[1].cards.length).toBe(1);

    const req = httpMock.expectOne('/api/v1/boards/7/cards/move');
    expect(req.request.body.target_column_id).toBe(102);
    req.flush(
      {
        error: 'APPROVAL_GATE_LOCKED',
        code: 'APPROVAL_GATE_LOCKED',
        message: 'Status transition locked by approval gate',
        details: { gate_id: 3, gate_name: 'Lead Signoff' },
      },
      { status: 403, statusText: 'Forbidden' },
    );

    await movePromise;
    fixture.detectChanges();

    // Reverted back to col 101 + error banner rendered
    expect(store.columns()[0].cards.length).toBe(1);
    expect(store.columns()[1].cards.length).toBe(0);
    const banner = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="board-error-banner"]',
    );
    expect(banner?.textContent).toContain('Lead Signoff');
  });

  it('supports adding match_value columns on custom_field int boards and shows empty hint', async () => {
    const fixture = TestBed.createComponent(BoardDetailPageComponent);
    fixture.detectChanges();

    httpMock.expectOne('/api/v1/projects/alpha').flush({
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
      permissions: ['view_project', 'view_work_packages', 'edit_work_packages', 'manage_boards'],
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/boards/7').flush({
      id: 7,
      org_id: 1,
      project_id: 10,
      project_identifier: 'alpha',
      project_name: 'Alpha',
      sprint_id: null,
      name: 'Rank CF Board',
      board_mode: 'custom_field',
      custom_field_id: 55,
      custom_field_name: 'Rank',
      custom_field_key: 'rank_num',
      filters: [],
      options: {},
      position: 0,
      column_count: 0,
      card_count: 0,
      created_at: '',
      updated_at: '',
      columns: [],
    });

    await new Promise((r) => setTimeout(r, 10));
    for (const ep of [
      '/api/v1/types',
      '/api/v1/statuses',
      '/api/v1/priorities',
      '/api/v1/roles',
      '/api/v1/workflows',
      '/api/v1/workflow-approval-gates',
    ]) {
      httpMock.match(ep).forEach((r) => r.flush([]));
    }
    httpMock.match('/api/v1/custom-fields').forEach((r) =>
      r.flush([
        {
          id: 55,
          org_id: 1,
          customized_type: 'WorkPackage',
          name: 'Rank',
          field_key: 'rank_num',
          field_format: 'int',
          is_required: false,
          is_for_all: true,
          is_filter: true,
          searchable: true,
          editable: true,
          multi_value: false,
          admin_only: false,
          default_value: null,
          position: 0,
          settings: {},
          options: [],
          project_ids: [],
          type_ids: [],
        },
      ]),
    );
    httpMock.match('/api/v1/users?page_size=200').forEach((r) => r.flush({ items: [], total: 0, page: 1, page_size: 200 }));
    httpMock.match('/api/v1/groups?page_size=200').forEach((r) => r.flush({ items: [], total: 0, page: 1, page_size: 200 }));

    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="board-empty-columns-hint"]')).toBeTruthy();
    const addBtn = el.querySelector('[data-testid="board-add-column-btn"]') as HTMLButtonElement;
    expect(addBtn).toBeTruthy();
    addBtn.click();
    fixture.detectChanges();

    const nameInput = el.querySelector('[data-testid="board-new-column-input"]') as HTMLInputElement;
    const matchInput = el.querySelector(
      '[data-testid="board-new-column-match-input"]',
    ) as HTMLInputElement;
    const saveBtn = el.querySelector('[data-testid="board-save-column-btn"]') as HTMLButtonElement;
    expect(nameInput).toBeTruthy();
    expect(matchInput).toBeTruthy();
    expect(matchInput.type).toBe('number');
    expect(saveBtn).toBeTruthy();

    // Clearing <input type="number"> emits null via NumberValueAccessor; saving must not throw TypeError
    nameInput.value = 'Empty Rank';
    nameInput.dispatchEvent(new Event('input'));
    matchInput.value = '';
    matchInput.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(fixture.componentInstance.newColumnMatchStr()).toBeNull();
    saveBtn.click();
    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectNone('/api/v1/boards/7/columns');

    // Non-integer float input must be rejected gracefully without throwing or calling API
    matchInput.value = '12.5';
    matchInput.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(fixture.componentInstance.newColumnMatchStr()).toBe(12.5);
    saveBtn.click();
    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectNone('/api/v1/boards/7/columns');

    // Valid integer input emits JS number (42) via NumberValueAccessor and submits { name: 'Rank 42', match_value: 42 }
    nameInput.value = 'Rank 42';
    nameInput.dispatchEvent(new Event('input'));
    matchInput.value = '42';
    matchInput.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(fixture.componentInstance.newColumnMatchStr()).toBe(42);
    saveBtn.click();

    const colReq = httpMock.expectOne('/api/v1/boards/7/columns');
    expect(colReq.request.body).toEqual({ name: 'Rank 42', match_value: 42 });
    colReq.flush({
      id: 201,
      org_id: 1,
      board_id: 7,
      name: 'Rank 42',
      match_value: 42,
      color: null,
      position: 0,
      wip_limit: null,
      cards: [],
      created_at: '',
      updated_at: '',
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/boards/7').flush({
      id: 7,
      org_id: 1,
      project_id: 10,
      project_identifier: 'alpha',
      project_name: 'Alpha',
      sprint_id: null,
      name: 'Rank CF Board',
      board_mode: 'custom_field',
      custom_field_id: 55,
      custom_field_name: 'Rank',
      custom_field_key: 'rank_num',
      filters: [],
      options: {},
      position: 0,
      column_count: 1,
      card_count: 0,
      created_at: '',
      updated_at: '',
      columns: [
        {
          id: 201,
          org_id: 1,
          board_id: 7,
          name: 'Rank 42',
          match_value: 42,
          color: null,
          position: 0,
          wip_limit: null,
          created_at: '',
          updated_at: '',
          cards: [],
        },
      ],
    });
    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();
    expect(fixture.componentInstance.store.columns().length).toBe(1);
    expect(fixture.componentInstance.store.columns()[0].match_value).toBe(42);
  });

  it('T5-AGILE-01: offers Status Gate initiation on locked drag and executes initiate_approval: true', async () => {
    const fixture = await initBoard('status');
    const store = fixture.componentInstance.store;

    const srcCards = store.columns()[0].cards;
    const dstCards = store.columns()[1].cards;
    const dropEvent = {
      previousIndex: 0,
      currentIndex: 0,
      item: { data: srcCards[0] },
      previousContainer: { id: '101', data: srcCards },
      container: { id: '102', data: dstCards },
    } as unknown as CdkDragDrop<BoardCardDto[]>;

    const movePromise = store.moveCard(dropEvent, 102);
    const req1 = httpMock.expectOne('/api/v1/boards/7/cards/move');
    expect(req1.request.body.initiate_approval).toBe(false);
    req1.flush(
      {
        error: 'APPROVAL_GATE_LOCKED',
        code: 'APPROVAL_GATE_LOCKED',
        message: 'Status transition locked by approval gate',
        details: { request_id: 0, gate_id: 3, gate_name: 'Release Gate' },
      },
      { status: 403, statusText: 'Forbidden' },
    );
    await movePromise;
    fixture.detectChanges();

    expect(store.pendingGateMove()).toBeTruthy();
    const initBtn = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="board-initiate-approval-btn"]',
    ) as HTMLButtonElement;
    expect(initBtn).toBeTruthy();

    const confirmPromise = store.confirmInitiateGateMove();
    const req2 = httpMock.expectOne('/api/v1/boards/7/cards/move');
    expect(req2.request.body.initiate_approval).toBe(true);
    req2.flush({
      work_package: { ...srcCards[0].work_package, status_id: 1 },
      column_id: 101,
      position: 0,
      approval_locked_initiated: true,
    });
    await new Promise((r) => setTimeout(r, 0));
    httpMock.expectOne('/api/v1/boards/7').flush({
      id: 7,
      org_id: 1,
      project_id: 10,
      project_identifier: 'alpha',
      project_name: 'Alpha',
      sprint_id: null,
      name: 'Board 7',
      board_mode: 'status',
      custom_field_id: null,
      custom_field_name: null,
      custom_field_key: null,
      filters: [],
      options: {},
      position: 0,
      column_count: 2,
      card_count: 1,
      created_at: '',
      updated_at: '',
      columns: [
        { ...store.columns()[0], cards: srcCards },
        { ...store.columns()[1], cards: [] },
      ],
    });
    await confirmPromise;
    expect(store.errorBanner()?.code).toBe('APPROVAL_GATE_LOCKED');
    expect(store.errorBanner()?.severity).toBe('warn');
  });
});
