import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { MyPageComponent } from './my-page.component';

describe('MyPageComponent', () => {
  let httpMock: HttpTestingController;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [MyPageComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
  });

  it('renders Pending My Approval and My Work Packages widgets without M2.2 placeholder notice', async () => {
    const fixture = TestBed.createComponent(MyPageComponent);
    fixture.detectChanges();

    for (const req of httpMock.match(() => true)) {
      if (req.request.url.includes('/notifications')) {
        req.flush({ items: [], unread_count: 0 });
      } else if (req.request.url.includes('/approvals/pending')) {
        req.flush([
          {
            request_id: 1,
            work_package_id: 701,
            work_package_subject: 'Release Signoff',
            project_id: 10,
            project_identifier: 'core',
            project_name: 'Core',
            gate_id: 1,
            gate_name: 'Gate 1',
            from_status_id: 1,
            from_status_name: 'Review',
            target_status_id: 2,
            target_status_name: 'Approved',
            current_step_order: 1,
            total_steps: 1,
            approver_type: 'submitter_supervisor',
            expected_approver_id: 2,
            delegated_for_user_id: null,
            delegated_for_login: null,
            created_at: '2026-12-01T00:00:00Z',
          },
        ]);
      } else if (req.request.url.includes('/dashboards/my-page')) {
        req.flush({
          id: null,
          org_id: 1,
          dashboard_type: 'my_page',
          project_id: null,
          user_id: 2,
          name: 'My Page',
          row_count: 6,
          column_count: 4,
          widgets: [
            { id: 'pending_my_approval', identifier: 'pending_my_approval' },
            { id: 'my_work_packages', identifier: 'my_work_packages' },
          ],
          updated_at: null,
        });
      } else if (req.request.url.includes('/work-packages')) {
        req.flush({
          items: [
            {
              id: 808,
              project_identifier: 'core',
              project_name: 'Core',
              type_name: 'Task',
              status_name: 'In Progress',
              status_color: '#1A67A3',
              subject: 'Assigned Task 808',
            },
          ],
          total: 1,
          has_more: false,
          next_cursor: null,
        });
      }
    }

    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-widget-identifier="pending_my_approval"]')).toBeTruthy();
    expect(el.querySelector('[data-widget-identifier="my_work_packages"]')).toBeTruthy();
    expect(el.textContent).toContain('#701 Release Signoff');
    expect(el.textContent).toContain('#808');
    expect(el.textContent).toContain('Assigned Task 808');
    expect(el.textContent).not.toContain('Milestone M2.2');
  });

  it('supports live Approve/Reject with mandatory reason and persists grid changes via PUT', async () => {
    const fixture = TestBed.createComponent(MyPageComponent);
    fixture.detectChanges();

    for (const req of httpMock.match(() => true)) {
      if (req.request.url.includes('/notifications')) {
        req.flush({ items: [], unread_count: 0 });
      } else if (req.request.url.includes('/approvals/pending')) {
        req.flush([
          {
            request_id: 11,
            work_package_id: 702,
            work_package_subject: 'Deploy Prod',
            project_id: 10,
            project_identifier: 'core',
            project_name: 'Core',
            gate_id: 1,
            gate_name: 'Gate 1',
            from_status_id: 1,
            from_status_name: 'Review',
            target_status_id: 2,
            target_status_name: 'Approved',
            current_step_order: 1,
            total_steps: 1,
            approver_type: 'submitter_supervisor',
            expected_approver_id: 2,
            delegated_for_user_id: null,
            delegated_for_login: null,
            created_at: '2026-12-01T00:00:00Z',
          },
        ]);
      } else if (req.request.url.includes('/dashboards/my-page')) {
        req.flush({
          id: null,
          org_id: 1,
          dashboard_type: 'my_page',
          project_id: null,
          user_id: 2,
          name: 'My Page',
          row_count: 6,
          column_count: 4,
          widgets: [
            { id: 'pending_my_approval', identifier: 'pending_my_approval' },
            { id: 'my_work_packages', identifier: 'my_work_packages' },
          ],
          updated_at: null,
        });
      } else {
        req.flush({ items: [], total: 0, has_more: false, next_cursor: null });
      }
    }

    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const rejectBtn = el.querySelector('[data-testid="approval-reject-btn"]') as HTMLButtonElement;
    expect(rejectBtn.disabled).toBe(true);

    fixture.componentInstance.setApprovalReason(11, 'Needs more tests');
    fixture.detectChanges();
    expect(rejectBtn.disabled).toBe(false);

    rejectBtn.click();
    const rejReq = httpMock.expectOne({ method: 'POST', url: '/api/v1/work-packages/702/approvals/reject' });
    expect(rejReq.request.body).toEqual({ reason: 'Needs more tests' });
    rejReq.flush({ approval: {}, new_wp_status_id: 1, journal_id: 99 });
    await new Promise((r) => setTimeout(r, 0));
    for (const req of httpMock.match(() => true)) {
      req.flush([]);
    }

    const savePromise = fixture.componentInstance.saveGrid({
      row_count: 6,
      column_count: 4,
      widgets: [{ id: 'custom_1', identifier: 'custom_text', start_row: 1, end_row: 3, start_column: 1, end_column: 3, options: { markdown: 'Hi' } }],
    });
    const putReq = httpMock.expectOne({ method: 'PUT', url: '/api/v1/dashboards/my-page' });
    putReq.flush({
      id: 1,
      org_id: 1,
      dashboard_type: 'my_page',
      project_id: null,
      user_id: 2,
      name: 'My Page',
      row_count: 6,
      column_count: 4,
      widgets: putReq.request.body.widgets,
      updated_at: null,
    });
    await savePromise;
    expect(fixture.componentInstance.widgets()[0].identifier).toBe('custom_text');
  });
});
