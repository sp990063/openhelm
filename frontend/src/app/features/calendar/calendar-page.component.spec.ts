import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { CalendarPageComponent } from './calendar-page.component';

describe('CalendarPageComponent', () => {
  let httpMock: HttpTestingController;
  let storage: TokenStorageService;

  beforeEach(async () => {
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [CalendarPageComponent, provideTestTransloco()],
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

  async function flushUntilSettled(items: unknown[] = []): Promise<void> {
    for (let i = 0; i < 6; i++) {
      for (const req of httpMock.match(() => true)) {
        const u = req.request.url;
        if (u.includes('/api/v1/working-days')) {
          req.flush({
            working_days: [1, 2, 3, 4, 5],
            days: [],
            non_working_days: [
              { id: 1, org_id: 1, date: '2026-12-08', name: 'Winter Holiday', created_at: '' },
            ],
          });
        } else if (u.includes('/api/v1/work-packages')) {
          req.flush({ items, total: items.length, has_more: false, next_cursor: null });
        } else if (u.includes('/api/v1/users') || u.includes('/api/v1/groups')) {
          req.flush({ items: [], total: 0, page: 1, page_size: 100 });
        } else {
          req.flush([]);
        }
      }
      await new Promise((r) => setTimeout(r, 0));
    }
  }

  it('renders month/week calendar, holiday shading, and drag-reschedule with revert on 422', async () => {
    const fixture = TestBed.createComponent(CalendarPageComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));

    const sampleWp = {
      id: 42,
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
      hierarchy_path: '42',
      depth: 0,
      subject: 'Cal Task',
      description: null,
      start_date: '2026-12-07',
      due_date: '2026-12-07',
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
      lock_version: 2,
      custom_data: {},
      created_at: '',
      updated_at: '',
    };

    const comp = fixture.componentInstance;
    comp.store.anchorDate.set('2026-12-07');
    await flushUntilSettled([sampleWp]);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="calendar-view"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="calendar-day-2026-12-08"]')?.textContent).toContain('Winter Holiday');
    expect(el.querySelector('[data-testid="calendar-event-42"]')).toBeTruthy();

    // Switch to week mode
    comp.store.setMode('week');
    await flushUntilSettled([sampleWp]);
    expect(comp.store.gridRows().length).toBe(1);

    // Drag reschedule -> PATCH fails with 422 -> reverts start_date
    const resched = comp.store.rescheduleToDate(42, '2026-12-10');
    await new Promise((r) => setTimeout(r, 0));
    const patchReq = httpMock.expectOne('/api/v1/work-packages/42');
    expect(patchReq.request.method).toBe('PATCH');
    expect(patchReq.request.body).toEqual({
      start_date: '2026-12-10',
      due_date: '2026-12-10',
      lock_version: 2,
    });
    patchReq.flush({ message: 'Status gate locked' }, { status: 422, statusText: 'Unprocessable' });
    await resched;
    expect(comp.store.workPackages()[0].start_date).toBe('2026-12-07');
  });
});
