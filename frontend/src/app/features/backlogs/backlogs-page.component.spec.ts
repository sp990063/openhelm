import { CdkDrag, CdkDragDrop, CdkDragHandle, CdkDropList } from '@angular/cdk/drag-drop';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { TranslocoService } from '@jsverse/transloco';
import { ConfirmationService, MessageService } from '@openng/optimus-ui/api';
import { of } from 'rxjs';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { WorkPackageDto } from '../../core/models/shell.models';
import { provideTestTransloco, ZONELESS_TEST_PROVIDERS } from '../../testing/testing-helpers';
import { BacklogsPageComponent } from './backlogs-page.component';
import { CompleteSprintDialogComponent } from './components/sprint-dialog.component';

function makeWp(id: number, subject: string, sprintId: number | null, points: number | null) {
  return {
    id,
    org_id: 1,
    project_id: 10,
    project_identifier: 'alpha',
    project_name: 'Alpha',
    type_id: 1,
    type_name: 'Task',
    type_color: '#1A67A3',
    status_id: 1,
    status_name: 'Open',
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
    story_points: points,
    sprint_id: sprintId,
    backlog_bucket_id: null,
    position: 0,
    lock_version: 1,
    custom_data: {},
    created_at: '',
    updated_at: '',
  };
}

describe('BacklogsPageComponent', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [BacklogsPageComponent, provideTestTransloco()],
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

  it('supports multiple concurrent active sprints, inline story points, and drag move with rollback', async () => {
    const fixture = TestBed.createComponent(BacklogsPageComponent);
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
      enabled_modules: ['work_package_tracking', 'backlogs'],
      custom_data: {},
      settings: {},
      created_at: '',
      updated_at: '',
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/projects/10/my-permissions').flush({
      project_id: 10,
      is_admin: true,
      permissions: ['view_project', 'view_work_packages', 'edit_work_packages', 'manage_sprints'],
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/projects/10/backlog').flush({
      sprints: [
        {
          id: 1,
          org_id: 1,
          project_id: 10,
          name: 'Sprint 1',
          goal: 'Goal 1',
          status: 'active',
          start_date: '2026-07-01',
          finish_date: '2026-07-14',
          sharing: 'none',
          started_at: '2026-07-01T00:00:00Z',
          completed_at: null,
          total_points: 5,
          completed_points: 0,
          work_package_count: 1,
          created_at: '',
          updated_at: '',
        },
        {
          id: 2,
          org_id: 1,
          project_id: 10,
          name: 'Sprint 2',
          goal: 'Goal 2',
          status: 'active',
          start_date: '2026-07-03',
          finish_date: '2026-07-17',
          sharing: 'none',
          started_at: '2026-07-03T00:00:00Z',
          completed_at: null,
          total_points: 0,
          completed_points: 0,
          work_package_count: 0,
          created_at: '',
          updated_at: '',
        },
        {
          id: 3,
          org_id: 1,
          project_id: 10,
          name: 'Sprint 3',
          goal: null,
          status: 'planned',
          start_date: '2026-07-18',
          finish_date: '2026-07-31',
          sharing: 'none',
          started_at: null,
          completed_at: null,
          total_points: 0,
          completed_points: 0,
          work_package_count: 0,
          created_at: '',
          updated_at: '',
        },
      ],
      buckets: [],
      backlog_items: [makeWp(201, 'Backlog Story', null, 8)],
      sprint_items: {
        '1': [makeWp(101, 'Sprint 1 Story', 1, 5)],
        '2': [],
        '3': [],
      },
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/sprints/1/burndown?unit=story_points').flush({
      sprint_id: 1,
      sprint_name: 'Sprint 1',
      status: 'active',
      start_date: '2026-07-01',
      finish_date: '2026-07-14',
      unit: 'story_points',
      step: 'day',
      charted_from: '2026-07-01T00:00:00Z',
      charted_until: '2026-07-14T23:59:59Z',
      measured_until: '2026-07-05T00:00:00Z',
      planned_finish: '2026-07-14T23:59:59Z',
      initial_value: 5,
      remaining_value: 5,
      completed_value: 0,
      remaining: [{ at: '2026-07-01T00:00:00Z', value: 5 }],
      guideline: [{ at: '2026-07-01T00:00:00Z', value: 5 }],
      projection: [],
      non_working_intervals: [],
    });

    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();

    const store = fixture.componentInstance.store;
    const el = fixture.nativeElement as HTMLElement;
    expect(store.activeSprints().length).toBe(2);
    expect(el.querySelector('[data-testid="sprint-burndown-chart"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="start-sprint-btn-3"]')).toBeTruthy();

    // Starting Sprint 3 while Sprint 1 & 2 are already active succeeds
    const startBtn = el.querySelector('[data-testid="start-sprint-btn-3"]') as HTMLButtonElement;
    expect(startBtn.disabled).toBe(false);
    const startPromise = store.startSprint(3);
    httpMock.expectOne('/api/v1/sprints/3/start').flush({
      id: 3,
      org_id: 1,
      project_id: 10,
      name: 'Sprint 3',
      goal: null,
      status: 'active',
      start_date: '2026-07-18',
      finish_date: '2026-07-31',
      sharing: 'none',
      started_at: '2026-07-18T00:00:00Z',
      completed_at: null,
      total_points: 0,
      completed_points: 0,
      work_package_count: 0,
      created_at: '',
      updated_at: '',
    });
    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/sprints/3/burndown?unit=story_points').flush({
      sprint_id: 3,
      sprint_name: 'Sprint 3',
      status: 'active',
      start_date: '2026-07-18',
      finish_date: '2026-07-31',
      unit: 'story_points',
      step: 'day',
      charted_from: '2026-07-18T00:00:00Z',
      charted_until: '2026-07-31T23:59:59Z',
      measured_until: '2026-07-18T00:00:00Z',
      planned_finish: '2026-07-31T23:59:59Z',
      initial_value: 0,
      remaining_value: 0,
      completed_value: 0,
      remaining: [],
      guideline: [],
      projection: [],
      non_working_intervals: [],
    });
    expect(await startPromise).toBe(true);
    expect(store.activeSprints().length).toBe(3);

    // Inline story points update
    const wpBacklog = store.backlogItems()[0];
    const spPromise = store.updateStoryPoints(wpBacklog, '13');
    const spReq = httpMock.expectOne('/api/v1/work-packages/201');
    expect(spReq.request.method).toBe('PATCH');
    expect(spReq.request.body.story_points).toBe(13);
    spReq.flush({ ...wpBacklog, story_points: 13, lock_version: 2 });
    await spPromise;
    expect(store.backlogItems()[0].story_points).toBe(13);

    // Drag move failure rolls back and sets errorBanner
    const dropEvent = {
      previousIndex: 0,
      currentIndex: 0,
      item: { data: store.backlogItems()[0] },
      previousContainer: { id: 'backlog', data: store.backlogItems() },
      container: { id: 'sprint-2', data: store.sprintItems(2) },
    } as unknown as CdkDragDrop<WorkPackageDto[]>;

    const movePromise = store.moveItem(dropEvent, 2);
    const moveReq = httpMock.expectOne('/api/v1/projects/10/backlog');
    moveReq.flush({ error: 'FORBIDDEN', code: 'FORBIDDEN', message: 'Forbidden' }, { status: 403, statusText: 'Forbidden' });
    await movePromise;

    expect(store.backlogItems().length).toBe(1);
    expect(store.sprintItems(2).length).toBe(0);
    expect(store.errorBanner()).toBe('Forbidden');
  });

  it('wires real DOM CdkDrag/CdkDropList/CdkDragHandle, drops across lists, resets failed story_points input, and localizes CompleteSprintDialog targets', async () => {
    const fixture = TestBed.createComponent(BacklogsPageComponent);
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
      enabled_modules: ['work_package_tracking', 'backlogs'],
      custom_data: {},
      settings: {},
      created_at: '',
      updated_at: '',
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/projects/10/my-permissions').flush({
      project_id: 10,
      is_admin: true,
      permissions: ['view_project', 'view_work_packages', 'edit_work_packages', 'manage_sprints'],
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/projects/10/backlog').flush({
      sprints: [
        {
          id: 1,
          org_id: 1,
          project_id: 10,
          name: 'Sprint 1',
          goal: null,
          status: 'active',
          start_date: '2026-07-01',
          finish_date: '2026-07-14',
          sharing: 'none',
          started_at: '2026-07-01T00:00:00Z',
          completed_at: null,
          total_points: 5,
          completed_points: 0,
          work_package_count: 1,
          created_at: '',
          updated_at: '',
        },
        {
          id: 2,
          org_id: 1,
          project_id: 10,
          name: 'Sprint 2',
          goal: null,
          status: 'active',
          start_date: '2026-07-03',
          finish_date: '2026-07-17',
          sharing: 'none',
          started_at: '2026-07-03T00:00:00Z',
          completed_at: null,
          total_points: 0,
          completed_points: 0,
          work_package_count: 0,
          created_at: '',
          updated_at: '',
        },
        {
          id: 3,
          org_id: 1,
          project_id: 10,
          name: 'Sprint 3',
          goal: null,
          status: 'planned',
          start_date: '2026-07-18',
          finish_date: '2026-07-31',
          sharing: 'none',
          started_at: null,
          completed_at: null,
          total_points: 0,
          completed_points: 0,
          work_package_count: 0,
          created_at: '',
          updated_at: '',
        },
        {
          id: 4,
          org_id: 1,
          project_id: 10,
          name: 'Sprint Old',
          goal: null,
          status: 'completed',
          start_date: '2026-06-01',
          finish_date: '2026-06-14',
          sharing: 'none',
          started_at: '2026-06-01T00:00:00Z',
          completed_at: '2026-06-14T00:00:00Z',
          total_points: 5,
          completed_points: 5,
          work_package_count: 0,
          created_at: '',
          updated_at: '',
        },
      ],
      buckets: [],
      backlog_items: [makeWp(201, 'Backlog Story', null, 13)],
      sprint_items: {
        '1': [makeWp(101, 'Sprint 1 Story', 1, 5)],
        '2': [],
        '3': [],
        '4': [],
      },
    });

    await new Promise((r) => setTimeout(r, 10));
    httpMock.expectOne('/api/v1/sprints/1/burndown?unit=story_points').flush({
      sprint_id: 1,
      sprint_name: 'Sprint 1',
      status: 'active',
      start_date: '2026-07-01',
      finish_date: '2026-07-14',
      unit: 'story_points',
      step: 'day',
      charted_from: '2026-07-01T00:00:00Z',
      charted_until: '2026-07-14T23:59:59Z',
      measured_until: '2026-07-05T00:00:00Z',
      planned_finish: '2026-07-14T23:59:59Z',
      initial_value: 5,
      remaining_value: 5,
      completed_value: 0,
      remaining: [{ at: '2026-07-01T00:00:00Z', value: 5 }],
      guideline: [{ at: '2026-07-01T00:00:00Z', value: 5 }],
      projection: [],
      non_working_intervals: [],
    });

    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();

    // 1. Real CDK DI wiring verification
    const dropListDebugs = fixture.debugElement.queryAll(By.directive(CdkDropList));
    const dropLists = dropListDebugs.map((d) => d.injector.get(CdkDropList));
    const drags = fixture.debugElement
      .queryAll(By.directive(CdkDrag))
      .map((d) => d.injector.get(CdkDrag));
    const handles = fixture.debugElement
      .queryAll(By.directive(CdkDragHandle))
      .map((d) => d.injector.get(CdkDragHandle));

    expect(drags.length).toBe(2);
    expect(handles.length).toBe(2);
    for (const drag of drags) {
      expect(drag.dropContainer).toBeTruthy();
    }

    const backlogDe = dropListDebugs.find((d) => d.injector.get(CdkDropList).id === 'backlog')!;
    const sprint2De = dropListDebugs.find((d) => d.injector.get(CdkDropList).id === 'sprint-2')!;
    const backlogList = backlogDe.injector.get(CdkDropList);
    const sprint2List = sprint2De.injector.get(CdkDropList);
    expect(backlogList.getSortedItems().map((d) => d.data.id)).toEqual([201]);

    // 2. Failed story_points input resets DOM value back to canonical 13
    const el = fixture.nativeElement as HTMLElement;
    const spInput = el.querySelector('[data-testid="story-points-input-201"]') as HTMLInputElement;
    expect(spInput.value).toBe('13');
    spInput.value = '99';
    spInput.dispatchEvent(new Event('input'));
    spInput.dispatchEvent(new FocusEvent('blur'));
    const failPatch = httpMock.expectOne('/api/v1/work-packages/201');
    expect(failPatch.request.body.story_points).toBe(99);
    failPatch.flush(
      { error: 'FORBIDDEN', code: 'FORBIDDEN', message: 'Forbidden' },
      { status: 403, statusText: 'Forbidden' },
    );
    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();
    expect(spInput.value).toBe('13');

    // 3. Real DOM CdkDropList drop moves #201 from #backlog into #sprint-2
    const movedWp = { ...makeWp(201, 'Backlog Story', 2, 13), position: 0, lock_version: 2 };
    sprint2De.triggerEventHandler('cdkDropListDropped', {
      previousIndex: 0,
      currentIndex: 0,
      item: backlogList.getSortedItems()[0],
      previousContainer: backlogList,
      container: sprint2List,
      isPointerOverContainer: true,
      distance: { x: 0, y: -120 },
      dropPoint: { x: 100, y: 100 },
      event: new MouseEvent('mouseup'),
    });
    const putBacklog = httpMock.expectOne('/api/v1/projects/10/backlog');
    expect(putBacklog.request.method).toBe('PUT');
    expect(putBacklog.request.body).toMatchObject({
      work_package_id: 201,
      sprint_id: 2,
      ordered_ids: [201],
    });
    putBacklog.flush(movedWp);
    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();
    expect(
      (sprint2De.nativeElement as HTMLElement).querySelector('[data-testid="backlog-item-201"]'),
    ).toBeTruthy();

    // 4. CompleteSprintDialogComponent shows active/planned targets & switches to zh-HK
    const completeBtn = el.querySelector('[data-testid="complete-sprint-btn-1"]') as HTMLButtonElement;
    completeBtn.click();
    fixture.detectChanges();

    const completeDlg = fixture.debugElement
      .query(By.directive(CompleteSprintDialogComponent))
      .injector.get(CompleteSprintDialogComponent);
    expect(completeDlg.targetOptions()).toEqual([
      { label: 'Product Backlog (Top)', value: 'top' },
      { label: 'Product Backlog (Bottom)', value: 'bottom' },
      { label: 'Sprint 2', value: 'sprint:2' },
      { label: 'Sprint 3', value: 'sprint:3' },
    ]);

    const transloco = TestBed.inject(TranslocoService);
    transloco.setActiveLang('zh-HK');
    await new Promise((r) => setTimeout(r, 10));
    fixture.detectChanges();

    const hkOpts = completeDlg.targetOptions();
    expect(hkOpts[0].label).toBe('產品待辦清單（頂部）');
    expect(hkOpts[1].label).toBe('產品待辦清單（底部）');
    expect(fixture.componentInstance.burndownSprintOptions()[0].label).toContain('進行中');
  });
});
