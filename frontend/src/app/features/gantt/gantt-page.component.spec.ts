import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { GanttPageComponent } from './gantt-page.component';

describe('GanttPageComponent', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [GanttPageComponent, provideTestTransloco()],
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

  function makeWp(id: number, subject: string, start: string, due: string, parentId: number | null = null) {
    return {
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
      assigned_to_id: null,
      assigned_to_login: null,
      assigned_to_name: null,
      responsible_id: null,
      parent_id: parentId,
      hierarchy_path: parentId ? `${parentId}.${id}` : String(id),
      depth: parentId ? 1 : 0,
      subject,
      description: null,
      start_date: start,
      due_date: due,
      duration: 2,
      done_ratio: 20,
      derived_done_ratio: null,
      estimated_hours: null,
      derived_estimated_hours: null,
      remaining_hours: null,
      schedule_manually: false,
      ignore_non_working_days: false,
      story_points: null,
      sprint_id: null,
      position: 0,
      lock_version: 1,
      custom_data: {},
      created_at: '',
      updated_at: '',
    };
  }

  async function flushUntilSettled(items: unknown[], relations: unknown[] = [], baselines: Record<string, unknown[]> = {}): Promise<void> {
    for (let i = 0; i < 6; i++) {
      for (const req of httpMock.match(() => true)) {
        const u = req.request.url;
        if (u.includes('/api/v1/working-days')) {
          req.flush({ working_days: [1, 2, 3, 4, 5], days: [], non_working_days: [] });
        } else if (u.includes('/api/v1/work-packages')) {
          req.flush({
            items,
            total: items.length,
            has_more: false,
            next_cursor: null,
            relations,
            baselines_by_wp: baselines,
          });
        } else if (u.includes('/api/v1/users') || u.includes('/api/v1/groups')) {
          req.flush({ items: [], total: 0, page: 1, page_size: 100 });
        } else {
          req.flush([]);
        }
      }
      await new Promise((r) => setTimeout(r, 0));
    }
  }

  it('renders gantt-chart, SVG dependency arrows, auto/manual toggle, and free baseline overlay', async () => {
    const wp1 = makeWp(1, 'Task 1', '2026-12-07', '2026-12-08');
    const wp2 = makeWp(2, 'Task 2', '2026-12-09', '2026-12-10');
    const rel = {
      id: 11,
      org_id: 1,
      from_id: 1,
      to_id: 2,
      relation_type: 'precedes',
      lag: 0,
      description: null,
      created_at: '',
    };

    const fixture = TestBed.createComponent(GanttPageComponent);
    fixture.detectChanges();
    await flushUntilSettled([wp1, wp2], [rel]);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="gantt-chart"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="gantt-baseline-toggle"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="gantt-bar-1"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="gantt-svg-relations"] path[marker-end]')).toBeTruthy();

    // Toggle baseline on -> queries timestamps & renders ghost bar
    const baselineBtn = el.querySelector('[data-testid="gantt-baseline-toggle"]') as HTMLButtonElement;
    baselineBtn.click();
    await new Promise((r) => setTimeout(r, 0));

    const blReqs = httpMock.match((r) => r.url.includes('/api/v1/work-packages'));
    expect(blReqs.length).toBe(1);
    expect(blReqs[0].request.params.get('timestamps')).toContain('oneDayAgo');
    blReqs[0].flush({
      items: [wp1, wp2],
      total: 2,
      has_more: false,
      next_cursor: null,
      relations: [rel],
      baselines_by_wp: {
        '1': [
          {
            timestamp: '2026-12-06T00:00:00Z',
            existed: true,
            status_id: 1,
            type_id: 1,
            priority_id: null,
            assigned_to_id: null,
            subject: 'Task 1',
            start_date: '2026-12-05',
            due_date: '2026-12-06',
            duration: 2,
            schedule_manually: false,
            done_ratio: 0,
            estimated_hours: null,
            remaining_hours: null,
            story_points: null,
            custom_data: {},
          },
        ],
      },
    });
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(el.querySelector('[data-testid="gantt-baseline-bar-1"]')).toBeTruthy();

    // Auto/Manual toggle sends PATCH schedule_manually
    const toggleBtn = el.querySelector('[data-testid="gantt-auto-toggle-1"]') as HTMLButtonElement;
    toggleBtn.click();
    const patchReq = httpMock.expectOne('/api/v1/work-packages/1');
    expect(patchReq.request.method).toBe('PATCH');
    expect(patchReq.request.body).toEqual({ schedule_manually: true, lock_version: 1 });
    patchReq.flush({ ...wp1, schedule_manually: true, lock_version: 2, pending_approval: null, approval_locked_initiated: false });
    await flushUntilSettled([{ ...wp1, schedule_manually: true, lock_version: 2 }, wp2], [rel]);
  });

  it('reactively renders and updates SVG dependency arrows after loading, zoom change, and baseline toggle', async () => {
    const wp1 = makeWp(1, 'Task 1', '2026-12-07', '2026-12-08');
    const wp2 = makeWp(2, 'Task 2', '2026-12-09', '2026-12-10');
    const rel = {
      id: 11,
      org_id: 1,
      from_id: 1,
      to_id: 2,
      relation_type: 'precedes',
      lag: 0,
      description: null,
      created_at: '',
    };

    const fixture = TestBed.createComponent(GanttPageComponent);
    fixture.detectChanges();

    // Flush metadata, projects, and working-days, leaving /api/v1/work-packages pending
    for (let i = 0; i < 6; i++) {
      for (const req of httpMock.match((r) => !r.url.includes('/api/v1/work-packages'))) {
        const u = req.request.url;
        if (u.includes('/api/v1/working-days')) {
          req.flush({ working_days: [1, 2, 3, 4, 5], days: [], non_working_days: [] });
        } else if (u.includes('/api/v1/users') || u.includes('/api/v1/groups')) {
          req.flush({ items: [], total: 0, page: 1, page_size: 100 });
        } else {
          req.flush([]);
        }
      }
      await new Promise((r) => setTimeout(r, 0));
    }

    // Now store.loading() === true while rows() === [] -> <oh-gantt-timeline> mounts empty first
    fixture.detectChanges();
    expect(fixture.componentInstance.store.loading()).toBe(true);

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('oh-gantt-timeline')).toBeTruthy();
    expect(el.querySelectorAll('[data-testid="gantt-svg-relations"] path[marker-end]').length).toBe(0);

    await flushUntilSettled([wp1, wp2], [rel]);
    fixture.detectChanges();

    const dayPaths = el.querySelectorAll('[data-testid="gantt-svg-relations"] path[marker-end]');
    expect(dayPaths.length).toBe(1);
    const dDay = dayPaths[0].getAttribute('d');
    expect(dDay).toBeTruthy();

    // Switch zoom to week -> path d attribute updates horizontally
    const weekBtn = el.querySelector('[data-testid="gantt-zoom-week"]') as HTMLButtonElement;
    weekBtn.click();
    fixture.detectChanges();
    const weekPaths = el.querySelectorAll('[data-testid="gantt-svg-relations"] path[marker-end]');
    expect(weekPaths.length).toBe(1);
    const dWeek = weekPaths[0].getAttribute('d');
    expect(dWeek).toBeTruthy();
    expect(dWeek).not.toBe(dDay);

    // Toggle baseline on -> path d attribute updates vertically (y offset 22 -> 14)
    const baselineBtn = el.querySelector('[data-testid="gantt-baseline-toggle"]') as HTMLButtonElement;
    baselineBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    const blReqs = httpMock.match((r) => r.url.includes('/api/v1/work-packages'));
    expect(blReqs.length).toBe(1);
    blReqs[0].flush({
      items: [wp1, wp2],
      total: 2,
      has_more: false,
      next_cursor: null,
      relations: [rel],
      baselines_by_wp: {},
    });
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const blPaths = el.querySelectorAll('[data-testid="gantt-svg-relations"] path[marker-end]');
    expect(blPaths.length).toBe(1);
    const dBaseline = blPaths[0].getAttribute('d');
    expect(dBaseline).toBeTruthy();
    expect(dBaseline).not.toBe(dWeek);
  });

  it('hides all descendants when parent row is collapsed and restores them on expand', async () => {
    const parent = makeWp(1, 'Phase 1', '2026-12-07', '2026-12-10', null);
    const child = makeWp(2, 'Child A', '2026-12-07', '2026-12-08', 1);
    const grandchild = makeWp(3, 'Grandchild B', '2026-12-09', '2026-12-10', 2);

    const fixture = TestBed.createComponent(GanttPageComponent);
    fixture.detectChanges();
    await flushUntilSettled([parent, child, grandchild], []);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelectorAll('[data-testid="gantt-bar-1"]').length).toBe(1);
    expect(el.querySelectorAll('[data-testid="gantt-bar-2"]').length).toBe(1);
    expect(el.querySelectorAll('[data-testid="gantt-bar-3"]').length).toBe(1);

    const collapseBtn = el.querySelector('[data-testid="gantt-collapse-toggle-1"]') as HTMLButtonElement;
    collapseBtn.click();
    fixture.detectChanges();

    expect(el.querySelectorAll('[data-testid="gantt-bar-1"]').length).toBe(1);
    expect(el.querySelectorAll('[data-testid="gantt-bar-2"]').length).toBe(0);
    expect(el.querySelectorAll('[data-testid="gantt-bar-3"]').length).toBe(0);

    collapseBtn.click();
    fixture.detectChanges();

    expect(el.querySelectorAll('[data-testid="gantt-bar-2"]').length).toBe(1);
    expect(el.querySelectorAll('[data-testid="gantt-bar-3"]').length).toBe(1);
  });

  it('preserves working-day duration when moving a Gantt bar across weekends', async () => {
    // 2026-12-07 (Mon) .. 2026-12-08 (Tue) = 2 working days
    const wp = makeWp(1, 'Move Task', '2026-12-07', '2026-12-08');
    const fixture = TestBed.createComponent(GanttPageComponent);
    fixture.detectChanges();
    await flushUntilSettled([wp], []);
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    const timeline = comp.timeline!;
    expect(timeline).toBeTruthy();

    const row = comp.store.rows()[0];
    // pxPerDay is 36 in day zoom; drag +4 days (144px) -> starts Fri Dec 11, 2 working days -> Mon Dec 14
    timeline.onBarPointerDown({ clientX: 100, stopPropagation: () => undefined } as unknown as PointerEvent, row, 'move');
    window.dispatchEvent(new PointerEvent('pointermove', { clientX: 100 + 4 * 36 }));
    expect(timeline.dragPreview()?.previewStart).toBe('2026-12-11');
    expect(timeline.dragPreview()?.previewDue).toBe('2026-12-14');

    window.dispatchEvent(new PointerEvent('pointerup'));
    await new Promise((r) => setTimeout(r, 0));

    const patchReq = httpMock.expectOne('/api/v1/work-packages/1');
    expect(patchReq.request.method).toBe('PATCH');
    expect(patchReq.request.body).toEqual({
      start_date: '2026-12-11',
      due_date: '2026-12-14',
      lock_version: 1,
    });
    patchReq.flush({ ...wp, start_date: '2026-12-11', due_date: '2026-12-14', lock_version: 2, pending_approval: null, approval_locked_initiated: false });
    await flushUntilSettled([{ ...wp, start_date: '2026-12-11', due_date: '2026-12-14', lock_version: 2 }], []);
  });

  it('exports Gantt PDF with active zoom mode, baseline flags, and Blob error handling', async () => {
    const wp = makeWp(1, 'Export Gantt Task', '2026-12-07', '2026-12-10');
    const fixture = TestBed.createComponent(GanttPageComponent);
    fixture.detectChanges();
    await flushUntilSettled([wp], []);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="gantt-export-pdf-btn"]')).toBeTruthy();

    const createUrlSpy = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:mock-pdf');
    const revokeUrlSpy = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined);
    const messages = TestBed.inject(MessageService);
    const msgSpy = vi.spyOn(messages, 'add');

    fixture.componentInstance.store.zoom.set('month');
    fixture.componentInstance.store.baselineEnabled.set(true);

    const pdfPromise = fixture.componentInstance.store.exportPdf();
    const pdfReq = httpMock.expectOne((r) => r.url === '/api/v1/exports/gantt');
    expect(pdfReq.request.params.get('format')).toBe('pdf');
    expect(pdfReq.request.params.get('mode')).toBe('month');
    expect(pdfReq.request.params.get('show_baselines')).toBe('true');
    expect(pdfReq.request.params.get('timestamps')).toContain('oneDayAgo');
    expect(pdfReq.request.responseType).toBe('blob');
    pdfReq.flush(new Blob(['%PDF-1.7'], { type: 'application/pdf' }));
    await pdfPromise;

    expect(createUrlSpy).toHaveBeenCalledTimes(1);
    expect(fixture.componentInstance.store.exportingPdf()).toBe(false);

    // 422 empty-range error -> parsed from Blob JSON
    fixture.componentInstance.store.baselineEnabled.set(false);
    const errPromise = fixture.componentInstance.store.exportPdf();
    const errReq = httpMock.expectOne((r) => r.url === '/api/v1/exports/gantt');
    expect(errReq.request.params.has('show_baselines')).toBe(false);
    expect(errReq.request.params.has('timestamps')).toBe(false);
    errReq.flush(
      new Blob([JSON.stringify({ message: 'No dated work packages found' })], {
        type: 'application/json',
      }),
      { status: 422, statusText: 'Unprocessable Entity' },
    );
    await errPromise;

    expect(msgSpy).toHaveBeenCalledWith(
      expect.objectContaining({ severity: 'error', detail: 'No dated work packages found' }),
    );
    expect(fixture.componentInstance.store.exportingPdf()).toBe(false);

    createUrlSpy.mockRestore();
    revokeUrlSpy.mockRestore();
  });
});
