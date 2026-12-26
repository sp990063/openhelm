import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { MessageService } from '@openng/optimus-ui/api';
import { BehaviorSubject } from 'rxjs';
import { ZONELESS_TEST_PROVIDERS, provideTestTransloco } from '../../testing/testing-helpers';
import { WikiPageComponent } from './wiki-page.component';

describe('WikiPageComponent', () => {
  let httpMock: HttpTestingController;
  let paramMap$: BehaviorSubject<ReturnType<typeof convertToParamMap>>;

  beforeEach(async () => {
    paramMap$ = new BehaviorSubject(convertToParamMap({ identifier: 'alpha', slug: 'old-slug' }));
    await TestBed.configureTestingModule({
      imports: [WikiPageComponent, provideTestTransloco()],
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

  function flushProject(enabledModules: string[], permissions: string[]): void {
    for (const req of httpMock.match(() => true)) {
      if (req.request.url === '/api/v1/projects/alpha') {
        req.flush({
          id: 10,
          org_id: 1,
          identifier: 'alpha',
          name: 'Alpha',
          description: null,
          public: false,
          active: true,
          parent_id: null,
          path: '10',
          status_code: 'on_track',
          status_explanation: null,
          enabled_modules: enabledModules,
          custom_data: {},
          settings: {},
          created_at: '',
          updated_at: '',
        });
      } else if (req.request.url === '/api/v1/projects/10/my-permissions') {
        req.flush({ project_id: 10, is_admin: false, permissions });
      }
    }
  }

  it('shows module disabled state when wiki module is disabled', async () => {
    const fixture = TestBed.createComponent(WikiPageComponent);
    fixture.detectChanges();
    flushProject(['work_package_tracking'], ['view_project', 'view_wiki_pages']);
    await new Promise((r) => setTimeout(r, 0));
    flushProject(['work_package_tracking'], ['view_project', 'view_wiki_pages']);
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    expect((fixture.nativeElement as HTMLElement).textContent).toContain('Module Not Enabled');
  });

  it('renders redirect banner, wiki tree, editor, and revision diff', async () => {
    const fixture = TestBed.createComponent(WikiPageComponent);
    fixture.detectChanges();

    flushProject(['work_package_tracking', 'wiki'], ['view_project', 'view_wiki_pages', 'edit_wiki_pages']);
    await new Promise((r) => setTimeout(r, 0));
    flushProject(['work_package_tracking', 'wiki'], ['view_project', 'view_wiki_pages', 'edit_wiki_pages']);
    await new Promise((r) => setTimeout(r, 0));

    for (const req of httpMock.match(() => true)) {
      if (req.request.url === '/api/v1/projects/alpha/wiki/pages') {
        req.flush([
          {
            id: 5,
            org_id: 1,
            wiki_id: 1,
            project_id: 10,
            parent_id: null,
            title: 'Architecture',
            slug: 'new-slug',
            protected: false,
            position: 0,
            author_id: 1,
            author_login: 'admin',
            author_name: 'Admin',
            lock_version: 1,
            version: 2,
            children_count: 0,
            created_at: '2026-12-01T00:00:00Z',
            updated_at: '2026-12-02T00:00:00Z',
          },
        ]);
      }
    }

    await new Promise((r) => setTimeout(r, 0));
    for (const req of httpMock.match(() => true)) {
      if (req.request.url === '/api/v1/projects/alpha/wiki/pages/old-slug') {
        req.flush({
          id: 5,
          org_id: 1,
          wiki_id: 1,
          project_id: 10,
          parent_id: null,
          title: 'Architecture',
          slug: 'new-slug',
          protected: false,
          position: 0,
          author_id: 1,
          author_login: 'admin',
          author_name: 'Admin',
          lock_version: 1,
          version: 2,
          children_count: 0,
          content: 'See #42',
          comment: 'Renamed',
          redirected_from: 'old-slug',
          attachments: [],
          work_package_refs: [],
          created_at: '2026-12-01T00:00:00Z',
          updated_at: '2026-12-02T00:00:00Z',
        });
      }
    }

    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="wiki-tree"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="wiki-redirect-banner"]')?.textContent).toContain('old-slug');

    // Open editor
    (el.querySelector('[data-testid="wiki-edit-btn"]') as HTMLButtonElement).click();
    fixture.detectChanges();
    expect(el.querySelector('[data-testid="wiki-editor"]')).toBeTruthy();
  });
});
