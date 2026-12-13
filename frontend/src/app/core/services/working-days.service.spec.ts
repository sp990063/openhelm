import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { ZONELESS_TEST_PROVIDERS } from '../../testing/testing-helpers';
import { WorkingDaysService } from './working-days.service';

describe('WorkingDaysService', () => {
  let svc: WorkingDaysService;
  let httpMock: HttpTestingController;

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    });
    svc = TestBed.inject(WorkingDaysService);
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
  });

  it('caches /api/v1/working-days, evaluates working/holiday dates, and reloads after invalidate()', async () => {
    const p1 = svc.ensureLoaded();
    const req1 = httpMock.expectOne('/api/v1/working-days');
    req1.flush({
      working_days: [1, 2, 3, 4, 5],
      days: [],
      non_working_days: [
        { id: 1, org_id: 1, date: '2026-12-08', name: 'Winter Holiday', created_at: '' },
      ],
    });
    await p1;

    // Second call uses cache
    await svc.ensureLoaded();
    httpMock.expectNone('/api/v1/working-days');

    expect(svc.isWorkingDate('2026-12-07')).toBe(true);
    expect(svc.isWorkingDate('2026-12-08')).toBe(false);
    expect(svc.isWorkingDate('2026-12-08', true)).toBe(true);
    expect(svc.isWorkingDate('2026-12-12')).toBe(false);
    expect(svc.holidayName('2026-12-08')).toBe('Winter Holiday');

    svc.invalidate();
    const p2 = svc.ensureLoaded();
    httpMock.expectOne('/api/v1/working-days').flush({
      working_days: [1, 2, 3, 4, 5, 6],
      days: [],
      non_working_days: [],
    });
    await p2;
    expect(svc.isWorkingDate('2026-12-12')).toBe(true);
  });
});
