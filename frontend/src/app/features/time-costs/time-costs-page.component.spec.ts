import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { BehaviorSubject } from 'rxjs';
import { TokenStorageService } from '../../core/auth/token-storage.service';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { formatLocalDateIso, TimeCostsPageComponent } from './time-costs-page.component';

describe('TimeCostsPageComponent', () => {
  let httpMock: HttpTestingController;
  let paramMap$: BehaviorSubject<ReturnType<typeof convertToParamMap>>;

  beforeEach(async () => {
    paramMap$ = new BehaviorSubject(convertToParamMap({ identifier: 'alpha' }));
    await TestBed.configureTestingModule({
      imports: [TimeCostsPageComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
        { provide: ActivatedRoute, useValue: { paramMap: paramMap$.asObservable() } },
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
  });

  function flushInitial(): void {
    for (const req of httpMock.match(() => true)) {
      if (req.request.url === '/api/v1/projects/alpha') {
        req.flush({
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
          enabled_modules: ['work_package_tracking', 'time_and_costs'],
          custom_data: {},
          settings: {},
          created_at: '',
          updated_at: '',
        });
      } else if (req.request.url === '/api/v1/projects/10/my-permissions') {
        req.flush({ project_id: 10, is_admin: true, permissions: ['view_time_entries', 'log_time', 'view_hourly_rates'] });
      } else if (req.request.url.includes('/activities')) {
        req.flush([{ id: 3, org_id: 1, project_id: null, name: 'Development', position: 1, is_default: true, active: true, is_project_override: false }]);
      } else if (req.request.url.includes('/work-packages')) {
        req.flush({ items: [], total: 0, has_more: false, next_cursor: null });
      } else if (req.request.url.includes('/time-entries')) {
        req.flush({ items: [], total: 0, page: 1, page_size: 50 });
      } else if (req.request.url.includes('/cost-entries')) {
        req.flush({ items: [], total: 0, page: 1, page_size: 50 });
      } else if (req.request.url.includes('/cost-types')) {
        req.flush([{ id: 1, org_id: 1, name: 'GPU', unit: 'hr', unit_plural: 'hrs', is_default: true, deleted_at: null, current_rate: 15, currency: 'USD', created_at: '', updated_at: '' }]);
      } else if (req.request.url.includes('/api/v1/users') || req.request.url.includes('/api/v1/groups')) {
        req.flush({ items: [], total: 0, page: 1, page_size: 200 });
      } else {
        req.flush([]);
      }
    }
  }

  it('submits time entry form and queries grouped report', async () => {
    const fixture = TestBed.createComponent(TimeCostsPageComponent);
    fixture.detectChanges();
    for (let i = 0; i < 4; i++) {
      flushInitial();
      await new Promise((r) => setTimeout(r, 0));
    }
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="time-entry-form"]')).toBeTruthy();

    fixture.componentInstance.teHours.set(2.5);
    fixture.componentInstance.teComments.set('Implemented F22');
    const submitPromise = fixture.componentInstance.submitTimeEntry();

    const postReq = httpMock.expectOne({ method: 'POST', url: '/api/v1/time-entries' });
    expect(postReq.request.body.hours).toBe(2.5);
    expect(postReq.request.body.activity_id).toBe(3);
    postReq.flush({
      id: 77,
      org_id: 1,
      project_id: 10,
      project_identifier: 'alpha',
      project_name: 'Alpha',
      work_package_id: null,
      work_package_subject: null,
      user_id: 1,
      user_login: 'admin',
      user_name: 'Admin',
      logged_by_id: 1,
      activity_id: 3,
      activity_name: 'Development',
      hours: 2.5,
      comments: 'Implemented F22',
      spent_on: '2026-12-14',
      start_time: null,
      end_time: null,
      ongoing: false,
      overridden_costs: null,
      effective_hourly_rate: 100,
      computed_cost: 250,
      currency: 'USD',
      custom_data: {},
      created_at: '',
      updated_at: '',
    });
    await new Promise((r) => setTimeout(r, 0));
    flushInitial();
    await submitPromise;

    fixture.componentInstance.onTabChange('report');
    const repReq = httpMock.expectOne((r) => r.url.includes('/reports/time-costs'));
    repReq.flush({
      groups: [],
      entries: [],
      totals: { total_hours: 2.5, total_units: 0, total_labor_cost: 250, total_material_cost: 0, total_cost: 250 },
    });
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(el.querySelector('[data-testid="time-costs-report-table"]')).toBeTruthy();

    // Export CSV & XLSX with active report filters
    const createUrlSpy = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:mock-tc');
    const revokeUrlSpy = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined);
    const messages = TestBed.inject(MessageService);
    const msgSpy = vi.spyOn(messages, 'add');

    fixture.componentInstance.repFrom.set('2026-12-01');
    fixture.componentInstance.repTo.set('2026-12-31');
    fixture.componentInstance.repGroupBy.set('user');

    expect(el.querySelector('[data-testid="time-costs-export-csv-btn"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="time-costs-export-xlsx-btn"]')).toBeTruthy();

    const csvPromise = fixture.componentInstance.exportTimeCosts('csv');
    const csvReq = httpMock.expectOne((r) => r.url === '/api/v1/exports/time-costs');
    expect(csvReq.request.params.get('format')).toBe('csv');
    expect(csvReq.request.params.get('project_id')).toBe('10');
    expect(csvReq.request.params.get('from')).toBe('2026-12-01');
    expect(csvReq.request.params.get('to')).toBe('2026-12-31');
    expect(csvReq.request.params.get('group_by')).toBe('user');
    csvReq.flush(new Blob(['\ufeffid\n'], { type: 'text/csv' }));
    await csvPromise;
    expect(createUrlSpy).toHaveBeenCalledTimes(1);

    const errPromise = fixture.componentInstance.exportTimeCosts('xlsx');
    const errReq = httpMock.expectOne((r) => r.url === '/api/v1/exports/time-costs');
    expect(errReq.request.params.get('format')).toBe('xlsx');
    errReq.flush(new Blob([JSON.stringify({ message: 'Forbidden export' })], { type: 'application/json' }), {
      status: 403,
      statusText: 'Forbidden',
    });
    await errPromise;

    expect(fixture.componentInstance.errorMsg()).toBe('Forbidden export');
    expect(msgSpy).toHaveBeenCalledWith(
      expect.objectContaining({ severity: 'error', detail: 'Forbidden export' }),
    );
    createUrlSpy.mockRestore();
    revokeUrlSpy.mockRestore();
  });

  it('reactively translates groupByOptions across en <-> zh-HK switch', () => {
    const transloco = TestBed.inject(TranslocoService);
    const fixture = TestBed.createComponent(TimeCostsPageComponent);
    const comp = fixture.componentInstance;

    expect(comp.groupByOptions()[0].label).toBe('None');
    transloco.setActiveLang('zh-HK');
    expect(comp.groupByOptions()[0].label).toBe('不分組');
  });

  it('T5-TC-01: formatLocalDateIso formats local calendar date instead of UTC date', () => {
    const mockLocalMidnight = {
      getFullYear: () => 2026,
      getMonth: () => 11,
      getDate: () => 26,
    } as unknown as Date;
    expect(formatLocalDateIso(mockLocalMidnight)).toBe('2026-12-26');
  });

  it('T5-TC-01: global /time-costs loads project permissions for view_own_hourly_rates and paginates entries', async () => {
    paramMap$.next(convertToParamMap({}));
    const storage = TestBed.inject(TokenStorageService);
    storage.setToken('tok-member');
    storage.setUser({
      id: 2,
      org_id: 1,
      login: 'member',
      firstname: 'M',
      lastname: 'User',
      email: 'm@local',
      is_admin: false,
      language: 'en',
      totp_enabled: false,
      auth_method: 'jwt',
      org_membership: null,
    });

    const fixture = TestBed.createComponent(TimeCostsPageComponent);
    fixture.detectChanges();

    for (let i = 0; i < 6; i++) {
      for (const req of httpMock.match(() => true)) {
        if (req.request.url === '/api/v1/projects') {
          req.flush([
            {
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
              enabled_modules: ['work_package_tracking', 'time_and_costs'],
              custom_data: {},
              settings: {},
              created_at: '',
              updated_at: '',
            },
          ]);
        } else if (req.request.url === '/api/v1/projects/10/my-permissions') {
          req.flush({
            project_id: 10,
            is_admin: false,
            permissions: ['view_time_entries', 'view_own_hourly_rates', 'edit_hourly_rates'],
          });
        } else if (req.request.url.includes('/time-entries')) {
          req.flush({ items: [], total: 55, page: 1, page_size: 50 });
        } else if (req.request.url.includes('/cost-entries')) {
          req.flush({ items: [], total: 0, page: 1, page_size: 50 });
        } else if (req.request.url.includes('/activities')) {
          req.flush([]);
        } else if (req.request.url.includes('/work-packages')) {
          req.flush({ items: [], total: 0, has_more: false, next_cursor: null });
        } else {
          req.flush([]);
        }
      }
      await new Promise((r) => setTimeout(r, 0));
    }
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    expect(comp.canViewRatesTab()).toBe(true);
    expect(comp.canEditHourlyRates()).toBe(true);
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="time-entries-pagination"]')).toBeTruthy();

    const pagePromise = comp.changeTimeEntriesPage(2);
    const pageReq = httpMock.expectOne((r) => r.url === '/api/v1/time-entries');
    expect(pageReq.request.params.get('page')).toBe('2');
    pageReq.flush({ items: [], total: 55, page: 2, page_size: 50 });
    httpMock.expectOne((r) => r.url === '/api/v1/cost-entries').flush({ items: [], total: 0, page: 1, page_size: 50 });
    await pagePromise;
    expect(comp.timeEntriesPage()).toBe(2);
  });
});
