import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../../testing/testing-helpers';
import { AdminCustomActionsComponent } from './admin-custom-actions.component';

describe('AdminCustomActionsComponent', () => {
  let httpMock: HttpTestingController;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [AdminCustomActionsComponent, provideTestTransloco()],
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

  afterEach(() => {
    httpMock.verify();
  });

  it('loads custom actions and renders them in table', async () => {
    const fixture = TestBed.createComponent(AdminCustomActionsComponent);
    fixture.detectChanges();

    httpMock.expectOne('/api/v1/admin/custom-actions').flush([
      {
        id: 1,
        org_id: 1,
        name: 'Quick Close',
        description: 'Marks resolved',
        position: 1,
        conditions: { project_ids: [10] },
        actions: { status_id: 3 },
        created_at: '',
        updated_at: '',
      },
    ]);
    httpMock.expectOne('/api/v1/projects').flush([]);
    httpMock.expectOne('/api/v1/admin/roles').flush([]);
    httpMock.expectOne('/api/v1/admin/types').flush([]);
    httpMock.expectOne('/api/v1/admin/statuses').flush([]);
    httpMock.expectOne('/api/v1/admin/priorities').flush([]);
    httpMock.expectOne('/api/v1/admin/users?page=1&page_size=200').flush({
      items: [],
      total: 0,
      page: 1,
      page_size: 200,
    });

    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).toContain('Quick Close');
    expect(el.querySelector('[data-testid="ca-new-btn"]')).toBeTruthy();
  });
});
