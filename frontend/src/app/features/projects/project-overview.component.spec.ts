import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { BehaviorSubject } from 'rxjs';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { ProjectOverviewComponent } from './project-overview.component';

describe('ProjectOverviewComponent', () => {
  let httpMock: HttpTestingController;
  let paramMap$: BehaviorSubject<ReturnType<typeof convertToParamMap>>;

  beforeEach(async () => {
    paramMap$ = new BehaviorSubject(convertToParamMap({ identifier: 'alpha' }));
    await TestBed.configureTestingModule({
      imports: [ProjectOverviewComponent, provideTestTransloco()],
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

  function flushAll(): void {
    for (const req of httpMock.match(() => true)) {
      if (req.request.url === '/api/v1/projects/alpha') {
        req.flush({
          id: 10,
          org_id: 1,
          identifier: 'alpha',
          name: 'Alpha',
          description: 'Alpha desc',
          public: false,
          active: true,
          parent_id: null,
          path: '10',
          status_code: 'on_track',
          status_explanation: null,
          enabled_modules: ['work_package_tracking', 'wiki', 'time_and_costs'],
          custom_data: {},
          settings: {},
          created_at: '',
          updated_at: '',
        });
      } else if (req.request.url === '/api/v1/projects/10/my-permissions') {
        req.flush({ project_id: 10, is_admin: false, permissions: ['view_project', 'edit_project'] });
      } else if (req.request.url === '/api/v1/projects/10/overview') {
        req.flush({
          id: 1,
          org_id: 1,
          dashboard_type: 'project_overview',
          project_id: 10,
          user_id: null,
          name: 'Overview',
          row_count: 6,
          column_count: 4,
          widgets: [
            { id: 'project_description', identifier: 'project_description', start_row: 1, end_row: 2, start_column: 1, end_column: 3, options: {} },
            { id: 'time_costs_summary', identifier: 'time_costs_summary', start_row: 1, end_row: 3, start_column: 3, end_column: 5, options: {} },
          ],
          updated_at: null,
        });
      } else if (req.request.url.includes('/reports/time-costs')) {
        req.flush({ groups: [], entries: [], totals: { total_hours: 12.5, total_units: 0, total_labor_cost: 1250, total_material_cost: 0, total_cost: 1250 } });
      } else if (req.request.url.includes('/work-packages')) {
        req.flush({ items: [], total: 3, has_more: false, next_cursor: null });
      } else {
        req.flush([]);
      }
    }
  }

  it('renders custom overview widgets and persists grid updates via PUT /overview', async () => {
    const fixture = TestBed.createComponent(ProjectOverviewComponent);
    fixture.detectChanges();
    for (let i = 0; i < 4; i++) {
      flushAll();
      await new Promise((r) => setTimeout(r, 0));
    }
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-widget-identifier="project_description"]')).toBeTruthy();
    expect(el.querySelector('[data-widget-identifier="time_costs_summary"]')).toBeTruthy();
    expect(el.textContent).toContain('12.50 h');
    expect(el.querySelector('[data-testid="dashboard-customize-btn"]')).toBeTruthy();

    const savePromise = fixture.componentInstance.saveGrid({
      row_count: 6,
      column_count: 4,
      widgets: [{ id: 'project_status', identifier: 'project_status', start_row: 1, end_row: 2, start_column: 1, end_column: 3, options: {} }],
    });
    const putReq = httpMock.expectOne({ method: 'PUT', url: '/api/v1/projects/10/overview' });
    putReq.flush({
      id: 1,
      org_id: 1,
      dashboard_type: 'project_overview',
      project_id: 10,
      user_id: null,
      name: 'Overview',
      row_count: 6,
      column_count: 4,
      widgets: putReq.request.body.widgets,
      updated_at: null,
    });
    await savePromise;
    expect(fixture.componentInstance.widgets().length).toBe(1);
  });

  it('does not request /wiki/pages/wiki when wiki page list is empty, and renders multiple wiki_page widgets independently', async () => {
    const fixture = TestBed.createComponent(ProjectOverviewComponent);
    fixture.detectChanges();

    const flushEmptyWiki = () => {
      for (const req of httpMock.match(() => true)) {
        if (req.request.url === '/api/v1/projects/alpha') {
          req.flush({
            id: 10,
            org_id: 1,
            identifier: 'alpha',
            name: 'Alpha',
            description: 'Alpha desc',
            public: false,
            active: true,
            parent_id: null,
            path: '10',
            status_code: 'on_track',
            status_explanation: null,
            enabled_modules: ['work_package_tracking', 'wiki', 'time_and_costs'],
            custom_data: {},
            settings: {},
            created_at: '',
            updated_at: '',
          });
        } else if (req.request.url === '/api/v1/projects/10/my-permissions') {
          req.flush({ project_id: 10, is_admin: false, permissions: ['view_project', 'edit_project'] });
        } else if (req.request.url === '/api/v1/projects/10/overview') {
          req.flush({
            id: 1,
            org_id: 1,
            dashboard_type: 'project_overview',
            project_id: 10,
            user_id: null,
            name: 'Overview',
            row_count: 6,
            column_count: 4,
            widgets: [
              { id: 'wiki_a', identifier: 'wiki_page', start_row: 1, end_row: 3, start_column: 1, end_column: 3, options: {} },
            ],
            updated_at: null,
          });
        } else if (req.request.url === '/api/v1/projects/10/wiki/pages') {
          req.flush([]);
        } else if (req.request.url.includes('/work-packages')) {
          req.flush({ items: [], total: 0, has_more: false, next_cursor: null });
        } else {
          req.flush([]);
        }
      }
    };

    for (let i = 0; i < 4; i++) {
      flushEmptyWiki();
      await new Promise((r) => setTimeout(r, 0));
    }
    fixture.detectChanges();

    httpMock.expectNone('/api/v1/projects/alpha/wiki/pages/wiki');
    httpMock.expectNone('/api/v1/projects/10/wiki/pages/wiki');
    expect(fixture.componentInstance.wikiWidgetPages()).toEqual({ wiki_a: null });

    // Now test multiple wiki_page widgets resolving distinct pages independently
    const savePromise = fixture.componentInstance.saveGrid({
      row_count: 6,
      column_count: 4,
      widgets: [
        { id: 'wiki_1', identifier: 'wiki_page', start_row: 1, end_row: 3, start_column: 1, end_column: 3, options: { slug: 'guide-one' } },
        { id: 'wiki_2', identifier: 'wiki_page', start_row: 1, end_row: 3, start_column: 3, end_column: 5, options: { slug: 'guide-two' } },
      ],
    });
    const putReq = httpMock.expectOne({ method: 'PUT', url: '/api/v1/projects/10/overview' });
    putReq.flush({
      id: 1,
      org_id: 1,
      dashboard_type: 'project_overview',
      project_id: 10,
      user_id: null,
      name: 'Overview',
      row_count: 6,
      column_count: 4,
      widgets: putReq.request.body.widgets,
      updated_at: null,
    });
    await savePromise;

    for (let i = 0; i < 4; i++) {
      for (const req of httpMock.match(() => true)) {
        if (req.request.url === '/api/v1/projects/10/wiki/pages') {
          req.flush([
            { id: 1, slug: 'guide-one', title: 'Guide One' },
            { id: 2, slug: 'guide-two', title: 'Guide Two' },
          ]);
        } else if (req.request.url === '/api/v1/projects/alpha/wiki/pages/guide-one') {
          req.flush({
            id: 1,
            org_id: 1,
            wiki_id: 1,
            project_id: 10,
            parent_id: null,
            title: 'Guide One',
            slug: 'guide-one',
            protected: false,
            position: 1,
            author_id: 1,
            author_login: 'admin',
            author_name: 'Admin',
            lock_version: 1,
            version: 1,
            children_count: 0,
            created_at: '',
            updated_at: '',
            content: 'Content One',
            comment: null,
            redirected_from: null,
            attachments: [],
            work_package_refs: [],
          });
        } else if (req.request.url === '/api/v1/projects/alpha/wiki/pages/guide-two') {
          req.flush({
            id: 2,
            org_id: 1,
            wiki_id: 1,
            project_id: 10,
            parent_id: null,
            title: 'Guide Two',
            slug: 'guide-two',
            protected: false,
            position: 2,
            author_id: 1,
            author_login: 'admin',
            author_name: 'Admin',
            lock_version: 1,
            version: 1,
            children_count: 0,
            created_at: '',
            updated_at: '',
            content: 'Content Two',
            comment: null,
            redirected_from: null,
            attachments: [],
            work_package_refs: [],
          });
        } else {
          req.flush([]);
        }
      }
      await new Promise((r) => setTimeout(r, 0));
    }
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).toContain('Guide One');
    expect(el.textContent).toContain('Content One');
    expect(el.textContent).toContain('Guide Two');
    expect(el.textContent).toContain('Content Two');
  });
});
