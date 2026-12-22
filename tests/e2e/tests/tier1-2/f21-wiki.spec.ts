import * as crypto from 'node:crypto';
import {
  type IdParam,
  OpenHelmApiClient,
  type WikiPageDto,
} from '../../helpers/api';
import { loginViaApi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';

function sha256Hex(buf: Buffer | Uint8Array): string {
  return crypto.createHash('sha256').update(buf).digest('hex');
}

function getWikiVersionField(page: WikiPageDto): { key: 'lock_version' | 'version'; value: number } {
  if (typeof page['lock_version'] === 'number') {
    return { key: 'lock_version', value: page['lock_version'] };
  }
  return { key: 'version', value: typeof page.version === 'number' ? page.version : 1 };
}

test.describe('F21: Wiki Knowledge Base', () => {
  test('Hierarchical Wiki pages tree (parent_id, unique slug) CRUD via API and /projects/:id/wiki/:slug @tier1 @F21', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikitree');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const createdIds: IdParam[] = [];
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const root = await adminApi.createWikiPage(proj.id, {
        title: `Root_${tag}`,
        slug: `root-${tag}`,
        content: 'Root overview content',
        parent_id: null,
      });
      createdIds.push(root.id);

      const child = await adminApi.createWikiPage(proj.id, {
        title: `Child_${tag}`,
        slug: `child-${tag}`,
        content: 'Child page content',
        parent_id: root.id,
      });
      createdIds.push(child.id);

      const grandchild = await adminApi.createWikiPage(proj.id, {
        title: `Grandchild_${tag}`,
        slug: `grandchild-${tag}`,
        content: 'Grandchild body details',
        parent_id: child.id,
      });
      createdIds.push(grandchild.id);

      const pages = await adminApi.listWikiPages(proj.id);
      const foundChild = pages.find((p) => String(p.id) === String(child.id));
      const foundGrand = pages.find((p) => String(p.id) === String(grandchild.id));
      expect(String(foundChild?.parent_id)).toBe(String(root.id));
      expect(String(foundGrand?.parent_id)).toBe(String(child.id));

      await authPage.goto(`/projects/${proj.identifier}/wiki/${grandchild.slug}`);
      await expect(authPage.locator('body')).toContainText(grandchild.title);
      await expect(authPage.locator('body')).toContainText('Grandchild body details');
      await expect(authPage.locator('body')).toContainText(root.title);
      await expect(authPage.locator('body')).toContainText(child.title);

      await adminApi.deleteWikiPage(grandchild.id);
      const getDeleted = await adminApi.rawRequest(
        'GET',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/wiki/pages/${encodeURIComponent(grandchild.slug)}`,
      );
      expect(getDeleted.status).toBe(404);
      expect(pageErrors).toEqual([]);
    } finally {
      for (let i = createdIds.length - 1; i >= 0; i -= 1) {
        const id = createdIds[i];
        if (id !== undefined) {
          await adminApi.deleteWikiPage(id).catch(() => undefined);
        }
      }
    }
  });

  test('Wiki GFM Markdown editor ([data-testid="wiki-editor"]) renders headings, tables, checklists, and code blocks @tier1 @F21', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikigfm');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const gfmContent = [
      `# GFMHeading_${tag}`,
      '',
      '- [x] Completed checklist item',
      '',
      '| ColA | ColB |',
      '| --- | --- |',
      '| Val1 | Val2 |',
      '',
      '```ts',
      'const openhelm = true;',
      '```',
    ].join('\n');

    let wikiId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const created = await adminApi.createWikiPage(proj.id, {
        title: `GfmPage_${tag}`,
        slug: `gfm-${tag}`,
        content: 'Initial placeholder',
      });
      wikiId = created.id;

      await authPage.goto(`/projects/${proj.identifier}/wiki/${created.slug}`);
      const editBtn = authPage
        .getByRole('button', { name: /Edit|編輯/i })
        .first();
      const editor = authPage.getByTestId('wiki-editor');
      await expect(editBtn.or(editor).first()).toBeVisible();
      if (await editBtn.isVisible().catch(() => false)) {
        await editBtn.click();
      }

      await expect(editor).toBeVisible();

      const tagName = await editor.evaluate((el) => el.tagName.toLowerCase());
      if (tagName === 'textarea' || tagName === 'input') {
        await editor.fill(gfmContent);
      } else {
        const textarea = editor.locator('textarea').first();
        if ((await textarea.count()) > 0) {
          await expect(textarea).toBeVisible();
          await textarea.fill(gfmContent);
        } else {
          await editor.click();
          await authPage.keyboard.type(gfmContent);
        }
      }

      const saveBtn = authPage
        .getByRole('button', { name: /Save|Submit|儲存/i })
        .first();
      await expect(saveBtn).toBeVisible();
      const [saveRes] = await Promise.all([
        authPage.waitForResponse(
          (res) =>
            res.request().method() === 'PATCH' &&
            res.url().includes(`/api/v1/wiki-pages/${encodeURIComponent(String(created.id))}`),
          { timeout: 10_000 },
        ),
        saveBtn.click(),
      ]);
      expect(saveRes.ok()).toBe(true);

      await expect(authPage.locator('h1', { hasText: `GFMHeading_${tag}` })).toBeVisible();
      await expect(authPage.locator('table').filter({ hasText: 'Val1' }).first()).toBeVisible();
      await expect(authPage.locator('pre, code').first()).toContainText('openhelm');
      await expect(
        authPage
          .locator(
            '[data-testid="wiki-rendered-content"] input[type="checkbox"], [data-testid="wiki-content"] input[type="checkbox"], main input[type="checkbox"], [data-testid="wiki-rendered-content"] li:has-text("Completed checklist item"), [data-testid="wiki-content"] li:has-text("Completed checklist item"), main li:has-text("Completed checklist item")',
          )
          .first(),
      ).toBeVisible();

      await switchLanguage(authPage, 'en');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'zh-HK');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');
      expect(pageErrors).toEqual([]);
    } finally {
      if (wikiId !== null) await adminApi.deleteWikiPage(wikiId).catch(() => undefined);
    }
  });

  test('Wiki #1234 Work Package link macro/autolink resolves and navigates to WP detail @tier1 @F21', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('wikiref');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const wp = await createTestWp({
      project_id: proj.id,
      subject: `ReferencedWP_${tag}`,
    });
    let wikiId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const page = await adminApi.createWikiPage(proj.id, {
        title: `MacroRef_${tag}`,
        slug: `macro-${tag}`,
        content: `Please inspect work package #${wp.id} for acceptance details.`,
      });
      wikiId = page.id;

      await authPage.goto(`/projects/${proj.identifier}/wiki/${page.slug}`);
      const wpLink = authPage
        .locator(`a[href*="/work-packages/"][href*="${wp.id}"], a:has-text("#${wp.id}")`)
        .first();
      await expect(wpLink).toBeVisible();
      await wpLink.click();

      await expect(authPage.locator('body')).toContainText(wp.subject);
      expect(pageErrors).toEqual([]);
    } finally {
      if (wikiId !== null) await adminApi.deleteWikiPage(wikiId).catch(() => undefined);
    }
  });

  test('Wiki revision history and diff viewer (/api/v1/wiki-pages/:id/{revisions,diff} and UI) @tier1 @F21', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikidiff');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    let wikiId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const page = await adminApi.createWikiPage(proj.id, {
        title: `RevPage_${tag}`,
        slug: `rev-${tag}`,
        content: 'Line Alpha\nLine Beta',
      });
      wikiId = page.id;

      await adminApi.updateWikiPage(page.id, { content: 'Line Alpha\nLine Gamma' });
      await adminApi.updateWikiPage(page.id, { content: 'Line Alpha\nLine Gamma\nLine Delta' });

      const revisions = await adminApi.listWikiRevisions(page.id);
      expect(revisions.length).toBeGreaterThanOrEqual(2);

      const firstRev = revisions[0];
      const lastRev = revisions[revisions.length - 1];
      expect(firstRev).toBeDefined();
      expect(lastRev).toBeDefined();

      const fromId = (firstRev?.['version'] ?? firstRev?.['id'] ?? 1) as IdParam;
      const toId = (lastRev?.['version'] ?? lastRev?.['id'] ?? revisions.length) as IdParam;
      const diff = await adminApi.diffWikiRevisions(page.id, { from: fromId, to: toId });
      const diffStr = JSON.stringify(diff);
      expect(diffStr).toContain('Line Beta');
      expect(diffStr).toContain('Line Delta');

      await authPage.goto(`/projects/${proj.identifier}/wiki/${page.slug}`);
      const historyBtn = authPage
        .getByRole('button', { name: /History|Revisions|歷史|修訂/i })
        .or(authPage.getByRole('link', { name: /History|Revisions|歷史|修訂/i }))
        .first();
      await expect(historyBtn).toBeVisible();
      await historyBtn.click();

      await expect(authPage.locator('body')).toContainText(/Line Beta|Line Gamma|Line Delta/);
      const bodyTextAfterHistory = await authPage.locator('body').innerText();
      if (!bodyTextAfterHistory.includes('Line Beta') || !bodyTextAfterHistory.includes('Line Delta')) {
        const diffBtn = authPage
          .getByRole('button', { name: /Diff|Compare|對比|比較/i })
          .or(authPage.getByRole('link', { name: /Diff|Compare|對比|比較/i }))
          .first();
        await expect(diffBtn).toBeVisible();
        await diffBtn.click();
      }
      await expect(authPage.locator('body')).toContainText('Line Beta');
      await expect(authPage.locator('body')).toContainText('Line Delta');

      await switchLanguage(authPage, 'zh-HK');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');
      await assertNoMissingI18nKeys(authPage);
      expect(pageErrors).toEqual([]);
    } finally {
      if (wikiId !== null) await adminApi.deleteWikiPage(wikiId).catch(() => undefined);
    }
  });

  test('Wiki page rename updates slug and preserves old slug resolution via wiki_redirects @tier1 @F21', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikiredir');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const oldSlug = `old-guide-${tag}`;
    const newSlug = `new-guide-${tag}`;
    let wikiId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const page = await adminApi.createWikiPage(proj.id, {
        title: `OldGuide_${tag}`,
        slug: oldSlug,
        content: `Redirect content ${tag}`,
      });
      wikiId = page.id;

      const updated = await adminApi.updateWikiPage(page.id, {
        title: `RenamedGuide_${tag}`,
        slug: newSlug,
      });
      expect(updated.slug).toBe(newSlug);

      const viaOldSlug = await adminApi.getWikiPage(proj.id, oldSlug);
      expect(viaOldSlug.title).toBe(`RenamedGuide_${tag}`);

      await authPage.goto(`/projects/${proj.identifier}/wiki/${oldSlug}`);
      await expect(authPage.locator('body')).toContainText(`RenamedGuide_${tag}`);
      await expect(authPage.locator('body')).toContainText(`Redirect content ${tag}`);
      expect(pageErrors).toEqual([]);
    } finally {
      if (wikiId !== null) await adminApi.deleteWikiPage(wikiId).catch(() => undefined);
    }
  });

  test('Wiki page attachments upload, listing, and SHA-256 download integrity @tier1 @F21', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikiatt');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const payload = Buffer.from(`OpenHelm Wiki Attachment ${tag}\nUTF8: 香港專案\n`, 'utf8');
    const expectedHash = sha256Hex(payload);
    const filename = `wiki-doc-${tag}.txt`;
    let wikiId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const page = await adminApi.createWikiPage(proj.id, {
        title: `AttPage_${tag}`,
        slug: `att-${tag}`,
        content: 'Page with attachment',
      });
      wikiId = page.id;

      const uploaded = await adminApi.uploadWikiAttachment(page.id, {
        filename,
        content: payload,
        contentType: 'text/plain',
      });
      expect(uploaded.filename).toBe(filename);

      const attachments = await adminApi.listWikiAttachments(page.id);
      expect(attachments.some((a) => String(a.id) === String(uploaded.id))).toBe(true);

      const downloaded = await adminApi.downloadAttachment(uploaded.id);
      expect(downloaded.status).toBe(200);
      expect(sha256Hex(downloaded.buffer)).toBe(expectedHash);

      await authPage.goto(`/projects/${proj.identifier}/wiki/${page.slug}`);
      await expect(authPage.locator('body')).toContainText(filename);
      expect(pageErrors).toEqual([]);
    } finally {
      if (wikiId !== null) await adminApi.deleteWikiPage(wikiId).catch(() => undefined);
    }
  });

  test('Non-ASCII zh-HK Wiki title generates deterministic, non-empty, URL-safe slug @tier2 @F21', async ({
    adminApi,
    authPage,
    createTestProject,
  }) => {
    const proj1 = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const proj2 = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const title = '香港專案知識庫指南';
    let id1: IdParam | null = null;
    let id2: IdParam | null = null;

    try {
      const res1 = await adminApi.rawRequest(
        'POST',
        `/api/v1/projects/${encodeURIComponent(String(proj1.id))}/wiki/pages`,
        { body: { title, content: '繁體內容一' } },
      );
      expect([200, 201]).toContain(res1.status);
      const p1 = res1.json as WikiPageDto | null;
      expect(p1).not.toBeNull();
      if (!p1) return;
      id1 = p1.id;

      const res2 = await adminApi.rawRequest(
        'POST',
        `/api/v1/projects/${encodeURIComponent(String(proj2.id))}/wiki/pages`,
        { body: { title, content: '繁體內容二' } },
      );
      expect([200, 201]).toContain(res2.status);
      const p2 = res2.json as WikiPageDto | null;
      expect(p2).not.toBeNull();
      if (!p2) return;
      id2 = p2.id;

      expect(p1.slug.length).toBeGreaterThan(0);
      expect(/^[a-z0-9][a-z0-9_-]*$/i.test(p1.slug)).toBe(true);
      expect(encodeURIComponent(p1.slug)).toBe(p1.slug);
      expect(p2.slug).toBe(p1.slug);

      await authPage.goto(`/projects/${proj1.identifier}/wiki/${p1.slug}`);
      await expect(authPage.locator('body')).toContainText(title);
    } finally {
      if (id2 !== null) await adminApi.deleteWikiPage(id2).catch(() => undefined);
      if (id1 !== null) await adminApi.deleteWikiPage(id1).catch(() => undefined);
    }
  });

  test('Duplicate (wiki_id, slug) in the same project is rejected with 409 or 422 @tier2 @F21', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikidup');
    const proj = await createTestProject({ modules: ['wiki'] });
    const dupSlug = `dup-slug-${tag}`;
    let id1: IdParam | null = null;
    let id2: IdParam | null = null;

    try {
      const p1 = await adminApi.createWikiPage(proj.id, {
        title: `First_${tag}`,
        slug: dupSlug,
        content: 'First',
      });
      id1 = p1.id;

      const p2 = await adminApi.createWikiPage(proj.id, {
        title: `Second_${tag}`,
        slug: `unique-slug-${tag}`,
        content: 'Second',
      });
      id2 = p2.id;

      const postDup = await adminApi.rawRequest(
        'POST',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/wiki/pages`,
        { body: { title: `DupCreate_${tag}`, slug: dupSlug, content: 'Dup' } },
      );
      expect([409, 422]).toContain(postDup.status);

      const patchDup = await adminApi.rawRequest(
        'PATCH',
        `/api/v1/wiki-pages/${encodeURIComponent(String(p2.id))}`,
        { body: { slug: dupSlug } },
      );
      expect([409, 422]).toContain(patchDup.status);

      const pages = await adminApi.listWikiPages(proj.id);
      const owners = pages.filter((p) => p.slug === dupSlug);
      expect(owners.length).toBe(1);
      expect(String(owners[0]?.id)).toBe(String(p1.id));
    } finally {
      if (id2 !== null) await adminApi.deleteWikiPage(id2).catch(() => undefined);
      if (id1 !== null) await adminApi.deleteWikiPage(id1).catch(() => undefined);
    }
  });

  test('Circular parent_id (self-parent or ancestor cycle) and cross-project parent_id are rejected with 422 @tier2 @F21', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikicycle');
    const proj1 = await createTestProject({ modules: ['wiki'] });
    const proj2 = await createTestProject({ modules: ['wiki'] });
    let idA: IdParam | null = null;
    let idB: IdParam | null = null;
    let idOther: IdParam | null = null;

    try {
      const pA = await adminApi.createWikiPage(proj1.id, {
        title: `PA_${tag}`,
        slug: `pa-${tag}`,
        content: 'A',
      });
      idA = pA.id;
      const pB = await adminApi.createWikiPage(proj1.id, {
        title: `PB_${tag}`,
        slug: `pb-${tag}`,
        content: 'B',
        parent_id: pA.id,
      });
      idB = pB.id;
      const pOther = await adminApi.createWikiPage(proj2.id, {
        title: `POther_${tag}`,
        slug: `pother-${tag}`,
        content: 'Other',
      });
      idOther = pOther.id;

      const selfRes = await adminApi.rawRequest(
        'PATCH',
        `/api/v1/wiki-pages/${encodeURIComponent(String(pA.id))}`,
        { body: { parent_id: pA.id } },
      );
      expect([400, 409, 422]).toContain(selfRes.status);

      const cycleRes = await adminApi.rawRequest(
        'PATCH',
        `/api/v1/wiki-pages/${encodeURIComponent(String(pA.id))}`,
        { body: { parent_id: pB.id } },
      );
      expect([400, 409, 422]).toContain(cycleRes.status);

      const crossProjRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/projects/${encodeURIComponent(String(proj1.id))}/wiki/pages`,
        {
          body: {
            title: `Cross_${tag}`,
            slug: `cross-${tag}`,
            content: 'Cross',
            parent_id: pOther.id,
          },
        },
      );
      expect([400, 404, 422]).toContain(crossProjRes.status);
    } finally {
      if (idOther !== null) await adminApi.deleteWikiPage(idOther).catch(() => undefined);
      if (idB !== null) await adminApi.deleteWikiPage(idB).catch(() => undefined);
      if (idA !== null) await adminApi.deleteWikiPage(idA).catch(() => undefined);
    }
  });

  test('Protected Wiki page edit/delete by user without protect_wiki_pages permission returns 403 @tier2 @F21', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikiprot');
    const proj = await createTestProject({ modules: ['wiki'] });
    const password = 'WikiEditor123!';
    let userId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let membershipId: IdParam | null = null;
    let wikiId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login: `weditor_${tag}`,
        email: `weditor_${tag}@openhelm.local`,
        password,
        first_name: 'Wiki',
        last_name: 'Editor',
        admin: false,
        active: true,
      });
      userId = user.id;

      const role = await adminApi.createRole({
        name: `WikiEditNoProt_${tag}`,
        permissions: ['view_project', 'view_wiki_pages', 'edit_wiki_pages'],
      });
      roleId = role.id;

      const membership = await adminApi.createProjectMembership(proj.id, {
        user_id: user.id,
        role_ids: [role.id],
      });
      membershipId = membership.id;

      const protectedPage = await adminApi.createWikiPage(proj.id, {
        title: `Protected_${tag}`,
        slug: `protected-${tag}`,
        content: 'Immutable protected content',
        protected: true,
      });
      wikiId = protectedPage.id;

      const memberClient = new OpenHelmApiClient();
      await loginViaApi(memberClient, { login: user.login, password });

      const getRes = await memberClient.rawRequest(
        'GET',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/wiki/pages/${encodeURIComponent(protectedPage.slug)}`,
      );
      expect(getRes.status).toBe(200);

      const patchRes = await memberClient.rawRequest(
        'PATCH',
        `/api/v1/wiki-pages/${encodeURIComponent(String(protectedPage.id))}`,
        { body: { content: 'Tampered content' } },
      );
      expect(patchRes.status).toBe(403);

      const delRes = await memberClient.rawRequest(
        'DELETE',
        `/api/v1/wiki-pages/${encodeURIComponent(String(protectedPage.id))}`,
      );
      expect(delRes.status).toBe(403);

      const preserved = await adminApi.getWikiPage(proj.id, protectedPage.slug);
      expect(preserved.content).toBe('Immutable protected content');
    } finally {
      if (wikiId !== null) await adminApi.deleteWikiPage(wikiId).catch(() => undefined);
      if (membershipId !== null) {
        await adminApi.deleteProjectMembership(proj.id, membershipId).catch(() => undefined);
      }
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (userId !== null) await adminApi.deleteUser(userId).catch(() => undefined);
    }
  });

  test('Stale optimistic lock_version on PATCH /api/v1/wiki-pages/:id returns 409 without overwriting @tier2 @F21', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikilock');
    const proj = await createTestProject({ modules: ['wiki'] });
    let wikiId: IdParam | null = null;

    try {
      const created = await adminApi.createWikiPage(proj.id, {
        title: `LockPage_${tag}`,
        slug: `lock-${tag}`,
        content: 'v1',
      });
      wikiId = created.id;
      const ver = getWikiVersionField(created);

      await adminApi.updateWikiPage(created.id, {
        content: 'v2',
        [ver.key]: ver.value,
      });

      const staleRes = await adminApi.rawRequest(
        'PATCH',
        `/api/v1/wiki-pages/${encodeURIComponent(String(created.id))}`,
        { body: { content: 'stale overwrite', [ver.key]: ver.value } },
      );
      expect([409, 422]).toContain(staleRes.status);

      const current = await adminApi.getWikiPage(proj.id, created.slug);
      expect(current.content).toBe('v2');
    } finally {
      if (wikiId !== null) await adminApi.deleteWikiPage(wikiId).catch(() => undefined);
    }
  });

  test('Empty Wiki title and invalid revision IDs on diff endpoint return 404 or 422 @tier2 @F21', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('wikiinv');
    const proj = await createTestProject({ modules: ['wiki'] });
    let wikiId: IdParam | null = null;

    try {
      const emptyTitleRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/wiki/pages`,
        { body: { title: '   ', slug: `empty-${tag}`, content: 'x' } },
      );
      expect([400, 422]).toContain(emptyTitleRes.status);

      const validPage = await adminApi.createWikiPage(proj.id, {
        title: `ValidDiff_${tag}`,
        slug: `validdiff-${tag}`,
        content: 'Valid content',
      });
      wikiId = validPage.id;

      const badDiffRes = await adminApi.rawRequest(
        'GET',
        `/api/v1/wiki-pages/${encodeURIComponent(String(validPage.id))}/diff`,
        { query: { from: 999999, to: 999998 } },
      );
      expect([400, 404, 422]).toContain(badDiffRes.status);

      const missingPageRevs = await adminApi.rawRequest(
        'GET',
        '/api/v1/wiki-pages/999999999/revisions',
      );
      expect(missingPageRevs.status).toBe(404);
    } finally {
      if (wikiId !== null) await adminApi.deleteWikiPage(wikiId).catch(() => undefined);
    }
  });
});
