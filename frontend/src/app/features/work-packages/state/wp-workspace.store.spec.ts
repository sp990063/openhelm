import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { MessageService } from '@openng/optimus-ui/api';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../testing/testing-helpers';
import { WpWorkspaceStore } from './wp-workspace.store';

describe('WpWorkspaceStore', () => {
  let httpMock: HttpTestingController;
  let store: WpWorkspaceStore;
  let messages: MessageService;

  beforeEach(() => {
    TestBed.configureTestingModule({
      imports: [provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
        WpWorkspaceStore,
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    store = TestBed.inject(WpWorkspaceStore);
    messages = TestBed.inject(MessageService);
  });

  it('T5-BULK-01: surfaces partial-failure feedback instead of green SAVED_SUCCESS toast', async () => {
    const msgSpy = vi.spyOn(messages, 'add');
    const promise = store.executeBulk({
      action: 'edit',
      work_package_ids: [1, 2],
      updates: { status_id: 5 },
    });

    const bulkReq = httpMock.expectOne({ method: 'POST', url: '/api/v1/work-packages/bulk' });
    bulkReq.flush({
      action: 'edit',
      updated_count: 1,
      deleted_count: 0,
      failed_count: 1,
      results: [
        { work_package_id: 1, ok: true },
        {
          work_package_id: 2,
          ok: false,
          code: 'APPROVAL_GATE_LOCKED',
          error: 'Blocked by Status Gate',
        },
      ],
      work_package_ids: [1, 2],
      work_packages: [],
    });

    await new Promise((r) => setTimeout(r, 0));
    httpMock.expectOne((r) => r.url === '/api/v1/work-packages').flush({
      items: [],
      total: 0,
      has_more: false,
      next_cursor: null,
    });

    const res = await promise;
    expect(res).toBeNull();
    expect(store.bulkError()).toContain('#2: Blocked by Status Gate');
    expect(msgSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        severity: 'warn',
      }),
    );
    expect(msgSpy).not.toHaveBeenCalledWith(
      expect.objectContaining({ severity: 'success' }),
    );
  });

  it('T5-BULK-01: surfaces 403 APPROVAL_GATE_LOCKED bulk rollback error in bulkError', async () => {
    const msgSpy = vi.spyOn(messages, 'add');
    const promise = store.executeBulk({
      action: 'edit',
      work_package_ids: [1, 2],
      updates: { status_id: 5 },
    });

    const bulkReq = httpMock.expectOne({ method: 'POST', url: '/api/v1/work-packages/bulk' });
    bulkReq.flush(
      {
        error: 'APPROVAL_GATE_LOCKED',
        code: 'APPROVAL_GATE_LOCKED',
        message: 'Status transition locked by approval gate',
      },
      { status: 403, statusText: 'Forbidden' },
    );

    const res = await promise;
    expect(res).toBeNull();
    expect(store.bulkError()).toContain('Status transition locked by approval gate');
    expect(msgSpy).toHaveBeenCalledWith(expect.objectContaining({ severity: 'error' }));
  });
});
