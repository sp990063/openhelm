import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { MessageService } from '@openng/optimus-ui/api';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../testing/testing-helpers';
import { AdminWorkflowsComponent } from './admin-workflows.component';

describe('AdminWorkflowsComponent', () => {
  let httpMock: HttpTestingController;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [AdminWorkflowsComponent, provideTestTransloco()],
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

  it('maintains sequential 1..N approval steps and excludes target status from rejectStatusOptions', async () => {
    const fixture = TestBed.createComponent(AdminWorkflowsComponent);
    fixture.detectChanges();

    httpMock.expectOne('/api/v1/admin/types').flush([{ id: 1, name: 'Task', position: 1 }]);
    httpMock.expectOne('/api/v1/admin/statuses').flush([
      { id: 10, name: 'New', position: 1 },
      { id: 11, name: 'Approved', position: 2 },
      { id: 12, name: 'Rejected', position: 3 },
    ]);
    httpMock.expectOne('/api/v1/admin/roles').flush([{ id: 5, name: 'Member', position: 1 }]);
    httpMock.expectOne((r) => r.url === '/api/v1/admin/users').flush({ items: [], total: 0, page: 1, page_size: 200 });

    await new Promise((r) => setTimeout(r, 0));
    httpMock.expectOne((r) => r.url === '/api/v1/admin/workflows').flush([]);
    httpMock.expectOne((r) => r.url === '/api/v1/admin/workflow-approval-gates').flush([]);
    await new Promise((r) => setTimeout(r, 0));

    const comp = fixture.componentInstance;
    comp.openCreateGate();
    comp.gateToStatusId.set(11);
    expect(comp.rejectStatusOptions().map((s) => s.id)).toEqual([10, 12]);

    comp.addGateStep();
    comp.addGateStep();
    expect(comp.gateSteps().map((s) => s.step_order)).toEqual([1, 2, 3]);

    comp.removeGateStep(1);
    expect(comp.gateSteps().map((s) => s.step_order)).toEqual([1, 2]);
  });

  it('selects sorted first type/role and toggles assignee_only and author_only in matrix cells', async () => {
    const fixture = TestBed.createComponent(AdminWorkflowsComponent);
    fixture.detectChanges();

    // Return types & roles intentionally unsorted by position
    httpMock.expectOne('/api/v1/admin/types').flush([
      { id: 2, name: 'Bug', position: 2 },
      { id: 1, name: 'Task', position: 1 },
    ]);
    httpMock.expectOne('/api/v1/admin/statuses').flush([
      { id: 10, name: 'New', position: 1 },
      { id: 11, name: 'In Progress', position: 2 },
    ]);
    httpMock.expectOne('/api/v1/admin/roles').flush([
      { id: 9, name: 'Viewer', position: 3 },
      { id: 5, name: 'Member', position: 1 },
    ]);
    httpMock.expectOne((r) => r.url === '/api/v1/admin/users').flush({ items: [], total: 0, page: 1, page_size: 200 });

    await new Promise((r) => setTimeout(r, 0));
    const wfReq = httpMock.expectOne((r) => r.url === '/api/v1/admin/workflows');
    expect(wfReq.request.params.get('type_id')).toBe('1');
    expect(wfReq.request.params.get('role_id')).toBe('5');
    wfReq.flush([]);
    httpMock.expectOne((r) => r.url === '/api/v1/admin/workflow-approval-gates').flush([]);
    await fixture.whenStable();
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    expect(comp.selectedTypeId()).toBe(1);
    expect(comp.selectedRoleId()).toBe(5);

    // Enable transition 10 -> 11, then toggle assignee_only & author_only checkboxes via DOM
    comp.toggleCell(10, 11, true);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const asgInputs = el.querySelectorAll<HTMLInputElement>('input[data-testid="wf-assignee-only"]');
    const autInputs = el.querySelectorAll<HTMLInputElement>('input[data-testid="wf-author-only"]');
    expect(asgInputs.length).toBe(1);
    expect(autInputs.length).toBe(1);

    asgInputs[0].click();
    autInputs[0].click();
    fixture.detectChanges();

    expect(comp.getCell(10, 11)).toEqual({ allowed: true, assignee_only: true, author_only: true });

    const savePromise = comp.saveMatrix();
    const saveReq = httpMock.expectOne({ method: 'POST', url: '/api/v1/admin/workflows' });
    expect(saveReq.request.body).toEqual({
      type_id: 1,
      role_id: 5,
      transitions: [
        {
          old_status_id: 10,
          new_status_id: 11,
          assignee_only: true,
          author_only: true,
        },
      ],
    });
    saveReq.flush([]);
    await savePromise;
  });
});
