import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { TeamPlannerPageComponent } from './team-planner-page.component';

describe('TeamPlannerPageComponent', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [TeamPlannerPageComponent, provideTestTransloco()],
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
  });

  afterEach(() => {
    localStorage.clear();
  });

  async function flushUntilSettled(items: unknown[] = [], assignable: unknown[] = []): Promise<void> {
    for (let i = 0; i < 6; i++) {
      for (const req of httpMock.match(() => true)) {
        const u = req.request.url;
        if (u.includes('/api/v1/working-days')) {
          req.flush({ working_days: [1, 2, 3, 4, 5], days: [], non_working_days: [] });
        } else if (u.includes('/api/v1/work-packages')) {
          req.flush({ items, total: items.length, has_more: false, next_cursor: null });
        } else if (u.includes('/assignable-users')) {
          req.flush(assignable);
        } else if (u.includes('/api/v1/users') || u.includes('/api/v1/groups')) {
          req.flush({ items: [], total: 0, page: 1, page_size: 100 });
        } else {
          req.flush([]);
        }
      }
      await new Promise((r) => setTimeout(r, 0));
    }
  }

  it('renders Unassigned + assignee lanes, supports drag-reassign, and blocks reassign without permission', async () => {
    storage.setToken('tok-member');
    storage.setUser({
      id: 5,
      org_id: 1,
      login: 'member',
      firstname: 'Member',
      lastname: 'One',
      email: 'm@openhelm.local',
      is_admin: false,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });

    const projectCtx = TestBed.inject(ProjectContextService);
    projectCtx.permissionsByProjectId.set({
      10: {
        project_id: 10,
        is_admin: false,
        permissions: ['view_project', 'view_work_packages', 'edit_work_packages'],
      },
    });

    const fixture = TestBed.createComponent(TeamPlannerPageComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));

    const wp = {
      id: 77,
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
      hierarchy_path: '77',
      depth: 0,
      subject: 'Planner Item',
      description: null,
      start_date: '2026-12-07',
      due_date: '2026-12-08',
      duration: 2,
      done_ratio: 0,
      derived_done_ratio: null,
      estimated_hours: null,
      derived_estimated_hours: null,
      remaining_hours: null,
      schedule_manually: true,
      ignore_non_working_days: false,
      story_points: null,
      sprint_id: null,
      position: 0,
      lock_version: 1,
      custom_data: {},
      created_at: '',
      updated_at: '',
    };

    const comp = fixture.componentInstance;
    comp.store.anchorDate.set('2026-12-07');
    await flushUntilSettled([wp], [{ id: 8, login: 'bob', firstname: 'Bob', lastname: 'Dev', name: 'Bob Dev' }]);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="team-planner-row-unassigned"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="team-planner-row-8"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="team-planner-card-77"]')).toBeTruthy();

    // Attempt reassign to user 8 without assign_work_packages -> blocked client-side (no HTTP call)
    await comp.store.moveTask(77, 8, '2026-12-09');
    httpMock.expectNone('/api/v1/work-packages/77');

    // Grant assign_work_packages -> PATCH succeeds
    projectCtx.permissionsByProjectId.set({
      10: {
        project_id: 10,
        is_admin: false,
        permissions: [
          'view_project',
          'view_work_packages',
          'edit_work_packages',
          'assign_work_packages',
        ],
      },
    });
    const movePromise = comp.store.moveTask(77, 8, '2026-12-09');
    await new Promise((r) => setTimeout(r, 0));
    const req = httpMock.expectOne('/api/v1/work-packages/77');
    expect(req.request.method).toBe('PATCH');
    expect(req.request.body).toEqual({
      lock_version: 1,
      start_date: '2026-12-09',
      due_date: '2026-12-10',
      assigned_to_id: 8,
    });
    req.flush({
      ...wp,
      start_date: '2026-12-09',
      due_date: '2026-12-10',
      assigned_to_id: 8,
      lock_version: 2,
      pending_approval: null,
      approval_locked_initiated: false,
    });
    await movePromise;
    expect(comp.store.workPackages()[0].assigned_to_id).toBe(8);
  });

  it('dispatches move when dragging a card onto an occupied date cell and resets drag state on dragend', async () => {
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

    const fixture = TestBed.createComponent(TeamPlannerPageComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));

    const makeWp = (id: number, subject: string, assignedTo: number | null, start: string, due: string) => ({
      id,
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
      assigned_to_id: assignedTo,
      assigned_to_login: assignedTo ? 'bob' : null,
      assigned_to_name: assignedTo ? 'Bob Dev' : null,
      responsible_id: null,
      parent_id: null,
      hierarchy_path: String(id),
      depth: 0,
      subject,
      description: null,
      start_date: start,
      due_date: due,
      duration: 1,
      done_ratio: 0,
      derived_done_ratio: null,
      estimated_hours: null,
      derived_estimated_hours: null,
      remaining_hours: null,
      schedule_manually: true,
      ignore_non_working_days: false,
      story_points: null,
      sprint_id: null,
      position: 0,
      lock_version: 1,
      custom_data: {},
      created_at: '',
      updated_at: '',
    });

    const wpUnassigned = makeWp(10, 'Unassigned Card', null, '2026-12-07', '2026-12-07');
    const wpOccupied = makeWp(11, 'Occupied Card', 8, '2026-12-09', '2026-12-09');

    const comp = fixture.componentInstance;
    comp.store.anchorDate.set('2026-12-07');
    await flushUntilSettled(
      [wpUnassigned, wpOccupied],
      [{ id: 8, login: 'bob', firstname: 'Bob', lastname: 'Dev', name: 'Bob Dev' }],
    );
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const draggedCard = el.querySelector('[data-testid="team-planner-card-10"]') as HTMLElement;
    const occupiedCard = el.querySelector('[data-testid="team-planner-card-11"]') as HTMLElement;
    const occupiedCell = el.querySelector('[data-testid="team-planner-cell-8-2026-12-09"]') as HTMLElement;
    expect(draggedCard).toBeTruthy();
    expect(occupiedCard).toBeTruthy();
    expect(occupiedCell).toBeTruthy();

    // Start dragging card 10 -> cards gain pointer-events-none so underlying cells receive dragover/drop
    comp.onCardDragStart({ dataTransfer: { setData: () => undefined, effectAllowed: 'move' } } as unknown as DragEvent, wpUnassigned);
    fixture.detectChanges();
    expect(comp.draggingWpId()).toBe(10);
    expect(occupiedCard.classList.contains('pointer-events-none')).toBe(true);

    // Drag over and drop onto occupied cell (user 8, 2026-12-09)
    comp.onCellDragOver({ preventDefault: () => undefined } as unknown as DragEvent, 8, '2026-12-09');
    comp.onCellDrop({ preventDefault: () => undefined } as unknown as DragEvent, 8, '2026-12-09');
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    expect(comp.draggingWpId()).toBeNull();
    expect(occupiedCard.classList.contains('pointer-events-none')).toBe(false);

    const patchReq = httpMock.expectOne('/api/v1/work-packages/10');
    expect(patchReq.request.method).toBe('PATCH');
    expect(patchReq.request.body).toEqual({
      lock_version: 1,
      start_date: '2026-12-09',
      due_date: '2026-12-09',
      assigned_to_id: 8,
    });
    patchReq.flush({
      ...wpUnassigned,
      start_date: '2026-12-09',
      due_date: '2026-12-09',
      assigned_to_id: 8,
      lock_version: 2,
      pending_approval: null,
      approval_locked_initiated: false,
    });
    await new Promise((r) => setTimeout(r, 0));

    // Also verify window dragend resets draggingWpId when cancelled outside cells
    comp.onCardDragStart({ dataTransfer: { setData: () => undefined, effectAllowed: 'move' } } as unknown as DragEvent, wpOccupied);
    expect(comp.draggingWpId()).toBe(11);
    window.dispatchEvent(new Event('dragend'));
    expect(comp.draggingWpId()).toBeNull();
  });
});
