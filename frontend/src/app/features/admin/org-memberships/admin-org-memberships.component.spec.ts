import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { MessageService } from '@openng/optimus-ui/api';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../testing/testing-helpers';
import { AdminOrgMembershipsComponent } from './admin-org-memberships.component';

describe('AdminOrgMembershipsComponent', () => {
  let httpMock: HttpTestingController;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [AdminOrgMembershipsComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
  });

  it('renders CSV file input, excludes self from supervisor options, and displays 422 CSV cycle errors', async () => {
    const fixture = TestBed.createComponent(AdminOrgMembershipsComponent);
    fixture.detectChanges();

    const listReq = httpMock.expectOne((r) => r.url === '/api/v1/admin/org-memberships');
    listReq.flush({
      items: [
        {
          id: 1,
          org_id: 1,
          user_id: 10,
          login: 'alice',
          firstname: 'Alice',
          lastname: 'Chan',
          email: 'alice@local',
          department: 'Eng',
          job_title: 'Dev',
          employee_code: 'E01',
          supervisor_user_id: null,
          supervisor_login: null,
          updated_at: null,
        },
        {
          id: 2,
          org_id: 1,
          user_id: 11,
          login: 'bob',
          firstname: 'Bob',
          lastname: 'Lee',
          email: 'bob@local',
          department: 'Eng',
          job_title: 'Lead',
          employee_code: 'E02',
          supervisor_user_id: null,
          supervisor_login: null,
          updated_at: null,
        },
      ],
      total: 2,
      page: 1,
      page_size: 200,
    });

    await fixture.whenStable();
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('input[type="file"][data-testid="org-csv-import-input"]')).toBeTruthy();
    expect(comp.supervisorOptionsFor(10).map((r) => r.user_id)).toEqual([11]);

    comp.csvText.set('login,supervisor_login\nalice,bob\nbob,alice\n');
    const importPromise = comp.importPastedCsv();
    const impReq = httpMock.expectOne('/api/v1/admin/org-memberships/import-csv');
    impReq.flush(
      {
        error: 'VALIDATION_ERROR',
        code: 'VALIDATION_ERROR',
        message: 'Cycle detected',
        details: [{ field: 'supervisor', message: 'Cycle detected in reporting hierarchy' }],
      },
      { status: 422, statusText: 'Unprocessable Entity' },
    );
    await importPromise;
    fixture.detectChanges();

    expect(el.querySelector('[data-testid="org-csv-errors"]')?.textContent).toContain('Cycle detected');
  });

  it('retains cross-department supervisors in supervisorOptionsFor when table is filtered', async () => {
    const fixture = TestBed.createComponent(AdminOrgMembershipsComponent);
    fixture.detectChanges();

    const alice = {
      id: 1,
      org_id: 1,
      user_id: 10,
      login: 'alice',
      firstname: 'Alice',
      lastname: 'Chan',
      email: 'alice@local',
      department: 'Eng',
      job_title: 'Dev',
      employee_code: 'E01',
      supervisor_user_id: null,
      supervisor_login: null,
      updated_at: null,
    };
    const carol = {
      id: 3,
      org_id: 1,
      user_id: 12,
      login: 'carol',
      firstname: 'Carol',
      lastname: 'Ng',
      email: 'carol@local',
      department: 'Executive',
      job_title: 'VP',
      employee_code: 'E03',
      supervisor_user_id: null,
      supervisor_login: null,
      updated_at: null,
    };

    const initReq = httpMock.expectOne((r) => r.url === '/api/v1/admin/org-memberships');
    initReq.flush({ items: [alice, carol], total: 2, page: 1, page_size: 200 });
    await fixture.whenStable();

    const comp = fixture.componentInstance;
    comp.deptFilter.set('Eng');
    const loadPromise = comp.loadRows();
    const filteredReq = httpMock.expectOne(
      (r) => r.url === '/api/v1/admin/org-memberships' && r.params.get('department') === 'Eng',
    );
    filteredReq.flush({ items: [alice], total: 1, page: 1, page_size: 200 });
    await loadPromise;

    expect(comp.rows().map((r) => r.user_id)).toEqual([10]);
    expect(comp.supervisorOptionsFor(10).map((r) => r.user_id)).toEqual([12]);
  });
});
