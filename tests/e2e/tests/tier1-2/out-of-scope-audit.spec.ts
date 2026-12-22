import { type JsonObject, type RawResponse } from '../../helpers/api';
import { expect, test } from '../../helpers/fixtures';
import { switchLanguage } from '../../helpers/i18n';

const OOS_TEXT_EN_REGEX =
  /\b(Meetings|News|Forums|Documents|Budgets|Cloud\s*Storages?|Storages?|Repositories|GitHub|GitLab|BIM|SVN)\b/i;
const OOS_TEXT_ZH_REGEX = /(會議|新聞|論壇|文件模組|預算|雲端儲存|版本庫)/;
const OOS_HREF_REGEX =
  /\/(meetings|news|forums|documents|budgets|storages|file_links|repositories|changesets|bcf|bim|github|gitlab)\b/i;

async function fetchOpenApiDoc(
  requestFn: (path: string) => Promise<RawResponse>,
): Promise<JsonObject | null> {
  for (const path of ['/api-docs/openapi.json', '/api/v1/openapi.json', '/openapi.json']) {
    const res = await requestFn(path);
    if (res.status === 200 && res.json !== null) {
      return res.json as JsonObject;
    }
  }
  return null;
}

test.describe('OOS: Explicit Out-of-Scope Negative Audit (9 Excluded Modules)', () => {
  // =========================================================================
  // @tier1 (6 tests)
  // =========================================================================

  test('Global and project sidebars expose ZERO out-of-scope module navigation links (en & zh-HK) @tier1 @OOS', async ({
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    const routes = ['/my/page', '/projects', `/projects/${proj.identifier}/overview`];

    for (const locale of ['en', 'zh-HK'] as const) {
      await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await switchLanguage(authPage, locale);

      for (const route of routes) {
        await authPage.goto(route, { waitUntil: 'domcontentloaded' });
        const navContainer = authPage.locator('nav, aside').first();
        await expect(navContainer).toBeVisible();

        const texts = await authPage.locator('nav, aside').allInnerTexts();
        const combined = texts.join(' ');
        expect(combined).not.toMatch(OOS_TEXT_EN_REGEX);
        expect(combined).not.toMatch(OOS_TEXT_ZH_REGEX);

        const hrefs = await authPage
          .locator('nav a[href], aside a[href]')
          .evaluateAll((els) => els.map((el) => el.getAttribute('href') ?? ''));
        for (const href of hrefs) {
          expect(href).not.toMatch(OOS_HREF_REGEX);
        }
      }
    }
  });

  test('Project Settings Modules UI and GET /api/v1/projects/:id/modules contain ZERO excluded modules @tier1 @OOS', async ({
    adminApi,
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    const mods = await adminApi.getProjectModules(proj.id);
    const serialized = JSON.stringify(mods).toLowerCase();

    for (const forbidden of [
      'meetings',
      'news',
      'forums',
      'documents',
      'budgets',
      'storages',
      'github',
      'gitlab',
      'bim',
      'repositories',
    ]) {
      expect(serialized).not.toContain(forbidden);
    }

    await authPage.goto(`/projects/${proj.identifier}/settings/modules`, {
      waitUntil: 'domcontentloaded',
    });
    const bodyText = await authPage.locator('body').innerText();
    expect(bodyText).not.toMatch(OOS_TEXT_EN_REGEX);
    expect(bodyText).not.toMatch(OOS_TEXT_ZH_REGEX);
  });

  test('Top bar quick-add (+), global search, and user menu contain ZERO excluded items or upsell/trial banners @tier1 @OOS', async ({
    authPage,
  }) => {
    await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });

    const quickAdd = authPage.getByTestId('quick-add-btn');
    await expect(quickAdd).toBeVisible();
    await quickAdd.click();
    const quickAddMenu = authPage
      .locator('[role="menu"], [role="dialog"], .p-menu, .p-popover')
      .first();
    await quickAddMenu.waitFor({ state: 'visible', timeout: 2_000 }).catch(() => undefined);
    const quickAddText = (await quickAddMenu.isVisible().catch(() => false))
      ? await quickAddMenu.innerText()
      : await authPage.locator('body').innerText();
    expect(quickAddText).not.toMatch(OOS_TEXT_EN_REGEX);
    expect(quickAddText).not.toMatch(OOS_TEXT_ZH_REGEX);
    expect(quickAddText).not.toMatch(
      /\b(Enterprise\s*Trial|Upgrade\s*to\s*Enterprise|WhatsNew|AI\s*Assistant)\b/i,
    );
    await authPage.keyboard.press('Escape');

    const searchInput = authPage
      .locator(
        'input[data-testid="search"], input[type="search"], header input[placeholder*="Search" i], header input[aria-label*="Search" i]',
      )
      .first();
    await expect(searchInput).toBeVisible();
    await searchInput.fill('Meetings');
    const searchDropdownLinks = await authPage
      .locator('[role="listbox"] a[href], [role="menu"] a[href], .search-results a[href]')
      .evaluateAll((els) => els.map((el) => el.getAttribute('href') ?? ''))
      .catch(() => [] as string[]);
    for (const href of searchDropdownLinks) {
      expect(href).not.toMatch(OOS_HREF_REGEX);
    }
    await searchInput.fill('');
    await authPage.keyboard.press('Escape');

    await authPage.getByTestId('user-menu').click();
    const menuText = await authPage
      .locator('[role="menu"], .p-menu, .p-popover')
      .first()
      .innerText()
      .catch(() => '');
    expect(menuText).not.toMatch(OOS_TEXT_EN_REGEX);
    expect(menuText).not.toMatch(OOS_TEXT_ZH_REGEX);
    expect(menuText).not.toMatch(/\b(Enterprise|Upgrade|Free\s*Trial)\b/i);
  });

  test('Core excluded global API endpoints (meetings, news, forums, documents, budgets) return 404 @tier1 @OOS', async ({
    adminApi,
  }) => {
    const paths = [
      '/api/v1/meetings',
      '/api/v1/news',
      '/api/v1/forums',
      '/api/v1/documents',
      '/api/v1/budgets',
      '/api/v1/cost_objects',
    ];

    for (const path of paths) {
      const getRes = await adminApi.rawRequest('GET', path);
      expect(getRes.status).toBe(404);

      const postRes = await adminApi.rawRequest('POST', path, { body: {} });
      expect(postRes.status).toBe(404);
    }
  });

  test('Extended excluded global API endpoints (storages, file_links, repositories, changesets, bcf/bim, github/gitlab) return 404 @tier1 @OOS', async ({
    adminApi,
  }) => {
    const paths = [
      '/api/v1/storages',
      '/api/v1/file_links',
      '/api/v1/repositories',
      '/api/v1/changesets',
      '/api/v1/bcf',
      '/api/v1/bim',
      '/api/v1/github',
      '/api/v1/gitlab',
    ];

    for (const path of paths) {
      const res = await adminApi.rawRequest('GET', path);
      expect(res.status).toBe(404);
    }
  });

  test('OpenAPI schema publishes ZERO routes or schemas for the 9 excluded modules @tier1 @OOS', async ({
    adminApi,
  }) => {
    const doc = await fetchOpenApiDoc((p) => adminApi.rawRequest('GET', p, { skipAuth: true }));
    expect(doc).not.toBeNull();
    if (!doc) return;

    const pathsObj = (doc.paths ?? {}) as JsonObject;
    for (const pathKey of Object.keys(pathsObj)) {
      expect(pathKey).not.toMatch(OOS_HREF_REGEX);
    }

    const components = (doc.components ?? {}) as JsonObject;
    const schemas = (components.schemas ?? {}) as JsonObject;
    for (const schemaName of Object.keys(schemas)) {
      expect(schemaName).not.toMatch(
        /^(Meeting|News|Forum|Document|Budget|CostObject|Storage|FileLink|Repository|Changeset|Bcf|Bim)/i,
      );
    }
  });

  // =========================================================================
  // @tier2 (6 tests)
  // =========================================================================

  test('Direct SPA navigation to global excluded routes (/meetings, /news, ..., /bim) never renders excluded module UI @tier2 @OOS', async ({
    authPage,
  }) => {
    const routes = [
      '/meetings',
      '/news',
      '/forums',
      '/documents',
      '/budgets',
      '/storages',
      '/repositories',
      '/bim',
      '/github',
    ];

    for (const route of routes) {
      await authPage.goto(route, { waitUntil: 'domcontentloaded' });
      await expect
        .poll(
          async () => {
            const currentUrl = authPage.url();
            const bodyText = await authPage.locator('body').innerText().catch(() => '');
            return (
              !currentUrl.endsWith(route) ||
              /404|not\s*found|找不到/i.test(bodyText)
            );
          },
          {
            timeout: 10_000,
            message: `Expected excluded route ${route} to redirect or render 404 Not Found`,
          },
        )
        .toBe(true);
      const bodyText = await authPage.locator('body').innerText();
      expect(bodyText).not.toMatch(OOS_TEXT_EN_REGEX);
      expect(bodyText).not.toMatch(OOS_TEXT_ZH_REGEX);
    }
  });

  test('Direct SPA navigation to project-scoped excluded routes (/projects/:id/meetings, ..., /bim) fails closed @tier2 @OOS', async ({
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    const suffixes = [
      'meetings',
      'news',
      'forums',
      'documents',
      'budgets',
      'storages',
      'repositories',
      'bim',
    ];

    for (const seg of suffixes) {
      const route = `/projects/${proj.identifier}/${seg}`;
      await authPage.goto(route, { waitUntil: 'domcontentloaded' });
      await expect
        .poll(
          async () => {
            const currentUrl = authPage.url();
            const bodyText = await authPage.locator('body').innerText().catch(() => '');
            return (
              !currentUrl.endsWith(`/${seg}`) ||
              /404|not\s*found|找不到/i.test(bodyText)
            );
          },
          {
            timeout: 10_000,
            message: `Expected project-scoped excluded route ${route} to fail closed`,
          },
        )
        .toBe(true);
      const bodyText = await authPage.locator('body').innerText();
      expect(bodyText).not.toMatch(OOS_TEXT_EN_REGEX);
      expect(bodyText).not.toMatch(OOS_TEXT_ZH_REGEX);
    }
  });

  test('Project-scoped excluded API endpoints (/api/v1/projects/:id/{meetings,news,forums,documents,budgets,storages,repositories,bim}) return 404 @tier2 @OOS', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    const suffixes = [
      'meetings',
      'news',
      'forums',
      'documents',
      'budgets',
      'storages',
      'repositories',
      'bim',
    ];

    for (const seg of suffixes) {
      const getRes = await adminApi.rawRequest('GET', `/api/v1/projects/${proj.id}/${seg}`);
      expect(getRes.status).toBe(404);

      const postRes = await adminApi.rawRequest('POST', `/api/v1/projects/${proj.id}/${seg}`, {
        body: {},
      });
      expect(postRes.status).toBe(404);
    }
  });

  test('PUT /api/v1/projects/:id/modules rejects or strips excluded module names and never persists them @tier2 @OOS', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    const excludedModules = [
      'meetings',
      'news',
      'forums',
      'documents',
      'budgets',
      'storages',
      'github',
      'gitlab',
      'bim',
      'repositories',
    ];
    const putRes = await adminApi.rawRequest('PUT', `/api/v1/projects/${proj.id}/modules`, {
      body: {
        enabled_modules: ['work_package_tracking', ...excludedModules],
      },
    });
    expect(putRes.status).toBeLessThan(500);

    const mods = await adminApi.getProjectModules(proj.id);
    const serialized = JSON.stringify(mods).toLowerCase();
    for (const excluded of excludedModules) {
      expect(serialized).not.toContain(excluded);
    }
  });

  test('Admin excluded routes and APIs (/admin/storages, /api/v1/admin/storages, /bim, /repositories) do not exist @tier2 @OOS', async ({
    adminApi,
    authPage,
  }) => {
    const adminApiPaths = [
      '/api/v1/admin/storages',
      '/api/v1/admin/meetings',
      '/api/v1/admin/bim',
      '/api/v1/admin/repositories',
      '/api/v1/admin/github',
      '/api/v1/admin/budgets',
    ];
    for (const p of adminApiPaths) {
      expect((await adminApi.rawRequest('GET', p)).status).toBe(404);
    }

    for (const uiRoute of ['/admin/storages', '/admin/bim']) {
      await authPage.goto(uiRoute, { waitUntil: 'domcontentloaded' });
      await expect
        .poll(
          async () => {
            const bodyText = await authPage.locator('body').innerText().catch(() => '');
            return (
              !authPage.url().endsWith(uiRoute) || /404|not\s*found|找不到/i.test(bodyText)
            );
          },
          {
            timeout: 10_000,
            message: `Expected excluded admin route ${uiRoute} to redirect or render 404`,
          },
        )
        .toBe(true);
      const bodyText = await authPage.locator('body').innerText();
      expect(bodyText).not.toMatch(OOS_TEXT_EN_REGEX);
      expect(bodyText).not.toMatch(OOS_TEXT_ZH_REGEX);
    }
  });

  test('zh-HK and en Project Overview / Work Package detail tabs exclude Documents/Storages/GitHub tabs and Chinese OOS labels @tier2 @OOS', async ({
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    for (const locale of ['en', 'zh-HK'] as const) {
      await authPage.goto(`/projects/${proj.identifier}/overview`, {
        waitUntil: 'domcontentloaded',
      });
      await switchLanguage(authPage, locale);
      const overviewText = await authPage.locator('body').innerText();
      expect(overviewText).not.toMatch(OOS_TEXT_EN_REGEX);
      expect(overviewText).not.toMatch(OOS_TEXT_ZH_REGEX);

      await authPage.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/overview`,
        { waitUntil: 'domcontentloaded' },
      );
      const paneText = await authPage.getByTestId('wp-split-pane').innerText();
      expect(paneText).not.toMatch(
        /\b(GitHub|GitLab|Nextcloud|Cloud\s*Storage|Meetings|Budgets|BIM)\b/i,
      );
      expect(paneText).not.toMatch(/(雲端儲存|會議|預算)/);
    }
  });
});
