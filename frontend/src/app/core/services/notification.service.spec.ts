import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { vi } from 'vitest';
import { ZONELESS_TEST_PROVIDERS } from '../../testing/testing-helpers';
import { NotificationService } from './notification.service';

class MockWebSocket {
  static OPEN = 1;
  static CONNECTING = 0;
  static instances: MockWebSocket[] = [];
  readyState = MockWebSocket.CONNECTING;
  onopen: (() => void) | null = null;
  onmessage: ((evt: { data: string }) => void) | null = null;
  onerror: (() => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(public url: string) {
    MockWebSocket.instances.push(this);
  }
  close(): void {
    this.readyState = 3;
  }
  triggerOpen(): void {
    this.readyState = MockWebSocket.OPEN;
    this.onopen?.();
  }
  triggerMessage(data: unknown): void {
    this.onmessage?.({ data: JSON.stringify(data) });
  }
  triggerClose(): void {
    this.readyState = 3;
    this.onclose?.();
  }
}

describe('NotificationService', () => {
  let service: NotificationService;
  let httpMock: HttpTestingController;
  let origWs: typeof WebSocket | undefined;

  beforeEach(() => {
    vi.useFakeTimers();
    MockWebSocket.instances = [];
    origWs = globalThis.WebSocket;
    (globalThis as unknown as { WebSocket: unknown }).WebSocket = MockWebSocket;

    TestBed.configureTestingModule({
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    });
    service = TestBed.inject(NotificationService);
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    service.disconnect();
    (globalThis as unknown as { WebSocket: unknown }).WebSocket = origWs;
    vi.useRealTimers();
  });

  it('reconnects with exponential backoff on unexpected close and stops after disconnect()', () => {
    service.connectWs('tok-ws');
    expect(MockWebSocket.instances.length).toBe(1);
    MockWebSocket.instances[0].triggerOpen();
    expect(service.wsConnected()).toBe(true);

    // Unexpected close -> schedules 2s reconnect
    MockWebSocket.instances[0].triggerClose();
    expect(service.wsConnected()).toBe(false);
    vi.advanceTimersByTime(1999);
    expect(MockWebSocket.instances.length).toBe(1);
    vi.advanceTimersByTime(1);
    expect(MockWebSocket.instances.length).toBe(2);

    // Second unexpected close -> schedules 4s reconnect
    MockWebSocket.instances[1].triggerClose();
    vi.advanceTimersByTime(3999);
    expect(MockWebSocket.instances.length).toBe(2);
    vi.advanceTimersByTime(1);
    expect(MockWebSocket.instances.length).toBe(3);

    // Explicit disconnect cancels any further reconnect
    service.disconnect();
    vi.advanceTimersByTime(60000);
    expect(MockWebSocket.instances.length).toBe(3);
  });

  it('refreshes pendingApprovals on approval_* WS push and keeps unreadCount accurate', async () => {
    const loadPromise = service.loadInitial();
    httpMock.expectOne((r) => r.url.includes('/api/v1/notifications')).flush({
      items: [
        {
          id: 1,
          org_id: 1,
          recipient_id: 2,
          actor_id: 3,
          resource_type: 'WorkPackage',
          resource_id: 101,
          journal_id: null,
          reason: 'assigned',
          payload: { project_id: 7 },
          read_at: null,
          created_at: '2026-12-01T00:00:00Z',
        },
      ],
      unread_count: 5, // > 1 item in current slice
    });
    httpMock.expectOne('/api/v1/approvals/pending').flush([]);
    await loadPromise;
    expect(service.unreadCount()).toBe(5);

    service.connectWs('tok-ws');
    MockWebSocket.instances[0].triggerOpen();

    // Duplicate frame for already-unread id=1 must NOT inflate unreadCount
    MockWebSocket.instances[0].triggerMessage({
      id: 1,
      org_id: 1,
      recipient_id: 2,
      actor_id: 3,
      resource_type: 'WorkPackage',
      resource_id: 101,
      journal_id: null,
      reason: 'assigned',
      payload: {},
      read_at: null,
      created_at: '2026-12-01T00:00:00Z',
    });
    expect(service.unreadCount()).toBe(5);

    // New approval_requested frame increments unreadCount AND refreshes pending approvals
    MockWebSocket.instances[0].triggerMessage({
      id: 2,
      org_id: 1,
      recipient_id: 2,
      actor_id: 3,
      resource_type: 'WorkPackage',
      resource_id: 202,
      journal_id: null,
      reason: 'approval_requested',
      payload: { project_id: 7 },
      read_at: null,
      created_at: '2026-12-01T00:01:00Z',
    });
    expect(service.unreadCount()).toBe(6);

    const pendingReq = httpMock.expectOne('/api/v1/approvals/pending');
    pendingReq.flush([
      {
        request_id: 9,
        work_package_id: 202,
        work_package_subject: 'Need Signoff',
        project_id: 7,
        project_identifier: 'core',
        project_name: 'Core',
        gate_id: 1,
        gate_name: 'L1 Gate',
        from_status_id: 1,
        from_status_name: 'New',
        target_status_id: 2,
        target_status_name: 'Done',
        current_step_order: 1,
        total_steps: 1,
        approver_type: 'submitter_supervisor',
        expected_approver_id: 2,
        delegated_for_user_id: null,
        delegated_for_login: null,
        created_at: '2026-12-01T00:01:00Z',
      },
    ]);
    await Promise.resolve();
    expect(service.pendingApprovals().length).toBe(1);

    // Marking one read decrements unreadCount (6 -> 5), not clamped to slice size
    const markPromise = service.markRead(1);
    httpMock.expectOne('/api/v1/notifications/1/read').flush({
      id: 1,
      org_id: 1,
      recipient_id: 2,
      actor_id: 3,
      resource_type: 'WorkPackage',
      resource_id: 101,
      journal_id: null,
      reason: 'assigned',
      payload: {},
      read_at: '2026-12-01T00:02:00Z',
      created_at: '2026-12-01T00:00:00Z',
    });
    await markPromise;
    expect(service.unreadCount()).toBe(5);
  });

  it('resolves deep-link routes to approvals for approval_* reasons and overview otherwise', () => {
    const projects = [
      {
        id: 7,
        org_id: 1,
        identifier: 'alpha',
        name: 'Alpha',
        description: null,
        public: true,
        active: true,
        parent_id: null,
        path: '7',
        status_code: null,
        status_explanation: null,
        enabled_modules: [],
        custom_data: {},
        settings: {},
        created_at: '',
        updated_at: '',
      },
    ];
    const approvalRoute = service.resolveNotificationRoute(
      {
        id: 10,
        org_id: 1,
        recipient_id: 2,
        actor_id: 3,
        resource_type: 'WorkPackage',
        resource_id: 1234,
        journal_id: null,
        reason: 'approval_requested',
        payload: { project_id: 7 },
        read_at: null,
        created_at: '',
      },
      projects,
    );
    expect(approvalRoute).toEqual(['/projects', 'alpha', 'work-packages', 'details', '1234', 'approvals']);

    const commentRoute = service.resolveNotificationRoute(
      {
        id: 11,
        org_id: 1,
        recipient_id: 2,
        actor_id: 3,
        resource_type: 'WorkPackage',
        resource_id: 1234,
        journal_id: null,
        reason: 'commented',
        payload: { project_id: 7 },
        read_at: null,
        created_at: '',
      },
      projects,
    );
    expect(commentRoute).toEqual(['/projects', 'alpha', 'work-packages', 'details', '1234', 'overview']);
  });
});
