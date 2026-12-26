import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { TranslocoService } from '@jsverse/transloco';
import { ConfirmationService, MessageService } from '@openng/optimus-ui/api';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../testing/testing-helpers';
import { AdminUsersComponent } from './admin-users.component';

describe('AdminUsersComponent', () => {
  let httpMock: HttpTestingController;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [AdminUsersComponent, provideTestTransloco()],
      providers: [
        ...ZONELESS_TEST_PROVIDERS,
        provideHttpClient(),
        provideHttpClientTesting(),
        MessageService,
        ConfirmationService,
      ],
    }).compileComponents();
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
  });

  it('translates status filters, user status tags, and language field reactively when language switches', async () => {
    const fixture = TestBed.createComponent(AdminUsersComponent);
    fixture.detectChanges();

    const req = httpMock.expectOne((r) => r.url === '/api/v1/admin/users');
    req.flush({
      items: [
        {
          id: 1,
          org_id: 1,
          login: 'admin',
          email: 'admin@local',
          firstname: 'System',
          lastname: 'Admin',
          language: 'en',
          status: 'active',
          is_admin: true,
          totp_enabled: false,
          created_at: '2026-01-01T00:00:00Z',
        },
      ],
      total: 1,
      page: 1,
      page_size: 100,
    });

    await fixture.whenStable();
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    const transloco = TestBed.inject(TranslocoService);

    expect(comp.statusFilterOptions().map((o) => o.label)).toEqual([
      'All',
      'Active',
      'Locked',
      'Registered',
      'Invited',
      'Deleted',
    ]);
    expect(comp.userStatusOptions().map((o) => o.label)).toEqual([
      'Active',
      'Registered',
      'Locked',
      'Invited',
    ]);
    expect((fixture.nativeElement as HTMLElement).textContent).toContain('Active');

    transloco.setActiveLang('zh-HK');
    fixture.detectChanges();

    expect(comp.statusFilterOptions().map((o) => o.label)).toEqual([
      '全部',
      '啟用',
      '已鎖定',
      '已註冊',
      '已邀請',
      '已刪除',
    ]);
    expect(comp.userStatusOptions().map((o) => o.label)).toEqual([
      '啟用',
      '已註冊',
      '已鎖定',
      '已邀請',
    ]);
    expect((fixture.nativeElement as HTMLElement).textContent).toContain('啟用');
    expect(transloco.translate('ADMIN.LANGUAGE')).toBe('語言');
  });
});
