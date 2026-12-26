import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { MessageService } from '@openng/optimus-ui/api';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../testing/testing-helpers';
import { AdminWorkingDaysComponent } from './admin-working-days.component';

describe('AdminWorkingDaysComponent', () => {
  let httpMock: HttpTestingController;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [AdminWorkingDaysComponent, provideTestTransloco()],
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

  it('loads working days + holidays, blocks saving 0 weekdays, and adds/deletes holiday', async () => {
    const fixture = TestBed.createComponent(AdminWorkingDaysComponent);
    fixture.detectChanges();

    httpMock
      .expectOne('/api/v1/admin/working-days')
      .flush({ working_days: [1, 2, 3, 4, 5], days: [] });
    httpMock
      .expectOne('/api/v1/admin/non-working-days')
      .flush([
        { id: 10, org_id: 1, date: '2026-12-25', name: 'Christmas', created_at: '' },
      ]);

    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    expect(comp.selectedDays()).toEqual([1, 2, 3, 4, 5]);
    expect(comp.holidays().length).toBe(1);

    // Unchecking all days blocks save
    for (const d of [1, 2, 3, 4, 5]) {
      comp.toggleDay(d, false);
    }
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="working-days-min-error"]')).toBeTruthy();

    // Select Mon-Sat and save
    for (const d of [1, 2, 3, 4, 5, 6]) {
      comp.toggleDay(d, true);
    }
    const savePromise = comp.saveWorkingDays();
    const putReq = httpMock.expectOne('/api/v1/admin/working-days');
    expect(putReq.request.method).toBe('PUT');
    expect(putReq.request.body.working_days).toEqual([1, 2, 3, 4, 5, 6]);
    putReq.flush({ working_days: [1, 2, 3, 4, 5, 6], days: [], rescheduled_work_package_ids: [] });
    await new Promise((r) => setTimeout(r, 0));
    httpMock.expectOne('/api/v1/working-days').flush({
      working_days: [1, 2, 3, 4, 5, 6],
      days: [],
      non_working_days: [],
    });
    await savePromise;

    // Add duplicate holiday -> shows 409 error banner
    comp.newHolidayDate.set('2026-12-25');
    comp.newHolidayName.set('Dup');
    const dupPromise = comp.addHoliday();
    const postReq = httpMock.expectOne('/api/v1/admin/non-working-days');
    postReq.flush({ message: 'Non-working day already exists for this date' }, { status: 409, statusText: 'Conflict' });
    await dupPromise;
    fixture.detectChanges();
    expect(comp.holidayError()).toContain('already exists');

    // Delete holiday
    const delPromise = comp.deleteHoliday(comp.holidays()[0]);
    const delReq = httpMock.expectOne('/api/v1/admin/non-working-days/10?reschedule_affected=true');
    expect(delReq.request.method).toBe('DELETE');
    delReq.flush(null);
    await new Promise((r) => setTimeout(r, 0));
    httpMock.expectOne('/api/v1/working-days').flush({
      working_days: [1, 2, 3, 4, 5, 6],
      days: [],
      non_working_days: [],
    });
    await delPromise;
    expect(comp.holidays().length).toBe(0);
  });
});
