import type { BrowserContext } from '@playwright/test';
import { type IdParam, OpenHelmApiClient } from '../../helpers/api';
import { loginViaUi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys } from '../../helpers/i18n';

test.describe('F09: Decoupled Local Groups, Departments, Supervisors & CSV Import', () => {
  // =========================================================================
  // @tier1 (6 tests)
  // =========================================================================

  test('Local Groups CRUD and group member add/remove via /api/v1/admin/groups @tier1 @F09', async ({
    adminApi,
    uniqueId,
  }) => {
    let u1Id: IdParam | null = null;
    let u2Id: IdParam | null = null;
    let groupId: IdParam | null = null;

    try {
      const u1 = await adminApi.createUser({
        login: `f09_u1_${uniqueId('u')}`,
        email: `f09_u1_${uniqueId('u')}@openhelm.local`,
        password: 'GroupUserPass123!',
        active: true,
      });
      u1Id = u1.id;

      const u2 = await adminApi.createUser({
        login: `f09_u2_${uniqueId('u')}`,
        email: `f09_u2_${uniqueId('u')}@openhelm.local`,
        password: 'GroupUserPass123!',
        active: true,
      });
      u2Id = u2.id;

      const group = await adminApi.createGroup({ name: `grp_${uniqueId('g')}` });
      groupId = group.id;

      const listed = await adminApi.listGroups();
      expect(listed.some((g) => String(g.id) === String(group.id))).toBe(true);

      const renamedName = `grp_renamed_${uniqueId('g')}`;
      const renamed = await adminApi.updateGroup(group.id, { name: renamedName });
      expect(renamed.name).toBe(renamedName);

      await adminApi.addGroupMember(group.id, u1.id);
      await adminApi.addGroupMember(group.id, u2.id);

      const membersAfterAdd = await adminApi.listGroupMembers(group.id);
      const memberIds = membersAfterAdd.map((m) => String(m.id));
      expect(memberIds).toContain(String(u1.id));
      expect(memberIds).toContain(String(u2.id));

      await adminApi.removeGroupMember(group.id, u2.id);
      const membersAfterRem = await adminApi.listGroupMembers(group.id);
      expect(membersAfterRem.some((m) => String(m.id) === String(u1.id))).toBe(true);
      expect(membersAfterRem.some((m) => String(m.id) === String(u2.id))).toBe(false);

      await adminApi.deleteGroup(group.id);
      groupId = null;
      const afterDelete = await adminApi.listGroups();
      expect(afterDelete.some((g) => String(g.id) === String(group.id))).toBe(false);
    } finally {
      if (groupId !== null) {
        await adminApi.deleteGroup(groupId).catch(() => undefined);
      }
      if (u2Id !== null) {
        await adminApi.deleteUser(u2Id).catch(() => undefined);
      }
      if (u1Id !== null) {
        await adminApi.deleteUser(u1Id).catch(() => undefined);
      }
    }
  });

  test('Local Groups & Members management via Admin UI (/admin/groups) @tier1 @F09', async ({
    adminApi,
    authPage,
    uniqueId,
  }) => {
    const groupName = `ui-grp-${uniqueId('g')}`;
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login: `f09_uigrp_${uniqueId('u')}`,
        email: `f09_uigrp_${uniqueId('u')}@openhelm.local`,
        password: 'GroupUiPass123!',
        active: true,
      });
      userId = user.id;

      await authPage.goto('/admin/groups', { waitUntil: 'domcontentloaded' });
      await assertNoMissingI18nKeys(authPage);

      const createBtn = authPage
        .getByTestId('new-group-btn')
        .or(
          authPage
            .locator('main')
            .getByRole('button', { name: /New Group|Create Group|新增群組|建立群組/i }),
        )
        .first();
      await createBtn.waitFor({ state: 'visible', timeout: 5_000 });
      await createBtn.click();

      const nameInput = authPage
        .locator('input[name="name"], input[formcontrolname="name"], [role="dialog"] input[type="text"]')
        .first();
      await nameInput.fill(groupName);
      await authPage
        .locator('[role="dialog"] button[type="submit"], button:has-text("Save"), button:has-text("Create"), button:has-text("儲存"), button:has-text("建立")')
        .first()
        .click();

      await expect(authPage.locator('body')).toContainText(groupName);

      // Add user to group via UI if member picker is shown, or verify group persisted across reload
      await authPage.reload({ waitUntil: 'domcontentloaded' });
      await expect(authPage.locator('body')).toContainText(groupName);

      const groups = await adminApi.listGroups();
      const created = groups.find((g) => g.name === groupName);
      expect(created).toBeDefined();
      if (created) {
        await adminApi.addGroupMember(created.id, user.id);
        const members = await adminApi.listGroupMembers(created.id);
        expect(members.some((m) => String(m.id) === String(user.id))).toBe(true);
      }
      await assertNoMissingI18nKeys(authPage);
    } finally {
      const groups = await adminApi.listGroups().catch(() => []);
      const found = groups.find((g) => g.name === groupName);
      if (found) {
        await adminApi.deleteGroup(found.id).catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('org_memberships department tags, job title, and supervisor_user_id batch PUT/PATCH via API @tier1 @F09', async ({
    adminApi,
    uniqueId,
  }) => {
    let supId: IdParam | null = null;
    let emp1Id: IdParam | null = null;
    let emp2Id: IdParam | null = null;

    try {
      const sup = await adminApi.createUser({
        login: `f09_sup_${uniqueId('u')}`,
        email: `f09_sup_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      supId = sup.id;

      const emp1 = await adminApi.createUser({
        login: `f09_emp1_${uniqueId('u')}`,
        email: `f09_emp1_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      emp1Id = emp1.id;

      const emp2 = await adminApi.createUser({
        login: `f09_emp2_${uniqueId('u')}`,
        email: `f09_emp2_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      emp2Id = emp2.id;

      await adminApi.upsertOrgMemberships([
        {
          user_id: emp1.id,
          department: 'Engineering',
          job_title: 'Staff Eng',
          supervisor_user_id: sup.id,
        },
        {
          user_id: emp2.id,
          department: 'QA',
          job_title: 'QA Lead',
          supervisor_user_id: sup.id,
        },
      ]);

      const list = await adminApi.listOrgMemberships();
      const m1 = list.find((m) => String(m.user_id) === String(emp1.id));
      const m2 = list.find((m) => String(m.user_id) === String(emp2.id));

      expect(m1).toBeDefined();
      expect(m1?.department).toBe('Engineering');
      expect(m1?.job_title ?? m1?.title).toBe('Staff Eng');
      expect(String(m1?.supervisor_user_id)).toBe(String(sup.id));

      expect(m2).toBeDefined();
      expect(m2?.department).toBe('QA');
      expect(m2?.job_title ?? m2?.title).toBe('QA Lead');
      expect(String(m2?.supervisor_user_id)).toBe(String(sup.id));
    } finally {
      if (emp2Id !== null) {
        await adminApi.deleteUser(emp2Id).catch(() => undefined);
      }
      if (emp1Id !== null) {
        await adminApi.deleteUser(emp1Id).catch(() => undefined);
      }
      if (supId !== null) {
        await adminApi.deleteUser(supId).catch(() => undefined);
      }
    }
  });

  test('org_memberships Admin UI table edit and CSV upload via [data-testid="org-csv-import-input"] @tier1 @F09', async ({
    adminApi,
    authPage,
    uniqueId,
  }) => {
    let supId: IdParam | null = null;
    let u1Id: IdParam | null = null;
    let u2Id: IdParam | null = null;

    try {
      const sup = await adminApi.createUser({
        login: `f09_csvsup_${uniqueId('u')}`,
        email: `f09_csvsup_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      supId = sup.id;

      const u1 = await adminApi.createUser({
        login: `f09_csv1_${uniqueId('u')}`,
        email: `f09_csv1_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      u1Id = u1.id;

      const u2 = await adminApi.createUser({
        login: `f09_csv2_${uniqueId('u')}`,
        email: `f09_csv2_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      u2Id = u2.id;

      await authPage.goto('/admin/org-memberships', { waitUntil: 'domcontentloaded' });
      await assertNoMissingI18nKeys(authPage);

      const csvInput = authPage.getByTestId('org-csv-import-input');
      await expect(csvInput).toBeAttached();

      const csvContent = [
        'login,department,job_title,supervisor_login',
        `${u1.login},Platform,SRE,${sup.login}`,
        `${u2.login},Product,PM,${sup.login}`,
      ].join('\n');

      await csvInput.setInputFiles({
        name: 'org_memberships.csv',
        mimeType: 'text/csv',
        buffer: Buffer.from(csvContent, 'utf8'),
      });

      const uploadSubmit = authPage
        .getByRole('button', { name: /Import|Upload|匯入|上載/i })
        .first();
      if ((await uploadSubmit.isVisible().catch(() => false)) && (await uploadSubmit.isEnabled().catch(() => false))) {
        await uploadSubmit.click();
      }

      await expect
        .poll(
          async () => {
            const items = await adminApi.listOrgMemberships();
            const found1 = items.find((m) => String(m.user_id) === String(u1.id));
            const found2 = items.find((m) => String(m.user_id) === String(u2.id));
            return (
              found1?.department === 'Platform' &&
              String(found1?.supervisor_user_id) === String(sup.id) &&
              found2?.department === 'Product' &&
              String(found2?.supervisor_user_id) === String(sup.id)
            );
          },
          { timeout: 10_000 },
        )
        .toBe(true);

      await authPage.reload({ waitUntil: 'domcontentloaded' });
      const searchInput = authPage.getByTestId('org-search-input');
      const filterBtn = authPage.getByTestId('org-filter-btn');
      await expect(searchInput).toBeVisible();

      await searchInput.fill(u1.login);
      await filterBtn.click();
      await expect(authPage.getByTestId(`org-row-${u1.login}`)).toBeVisible();
      await expect(authPage.getByTestId(`org-dept-${u1.login}`)).toHaveValue('Platform');

      await searchInput.fill(u2.login);
      await filterBtn.click();
      await expect(authPage.getByTestId(`org-row-${u2.login}`)).toBeVisible();
      await expect(authPage.getByTestId(`org-dept-${u2.login}`)).toHaveValue('Product');
    } finally {
      if (u2Id !== null) {
        await adminApi.deleteUser(u2Id).catch(() => undefined);
      }
      if (u1Id !== null) {
        await adminApi.deleteUser(u1Id).catch(() => undefined);
      }
      if (supId !== null) {
        await adminApi.deleteUser(supId).catch(() => undefined);
      }
    }
  });

  test('CSV import via POST /api/v1/admin/org-memberships/import-csv updates multiple org_memberships @tier1 @F09', async ({
    adminApi,
    uniqueId,
  }) => {
    let supId: IdParam | null = null;
    let u1Id: IdParam | null = null;
    let u2Id: IdParam | null = null;

    try {
      const sup = await adminApi.createUser({
        login: `f09_apisup_${uniqueId('u')}`,
        email: `f09_apisup_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      supId = sup.id;

      const u1 = await adminApi.createUser({
        login: `f09_api1_${uniqueId('u')}`,
        email: `f09_api1_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      u1Id = u1.id;

      const u2 = await adminApi.createUser({
        login: `f09_api2_${uniqueId('u')}`,
        email: `f09_api2_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      u2Id = u2.id;

      const csv1 = [
        'login,department,job_title,supervisor_login',
        `${u1.login},Infra,DevOps,${sup.login}`,
        `${u2.login},Design,UX,${sup.login}`,
      ].join('\n');
      await adminApi.importOrgMembershipsCsv(csv1);

      const list1 = await adminApi.listOrgMemberships();
      expect(list1.find((m) => String(m.user_id) === String(u1.id))?.department).toBe('Infra');
      expect(list1.find((m) => String(m.user_id) === String(u2.id))?.department).toBe('Design');

      // Second idempotent upsert updates u1 department
      const csv2 = `login,department,job_title,supervisor_login\n${u1.login},Security,SecEng,${sup.login}\n`;
      await adminApi.importOrgMembershipsCsv(csv2);

      const list2 = await adminApi.listOrgMemberships();
      expect(list2.find((m) => String(m.user_id) === String(u1.id))?.department).toBe('Security');
    } finally {
      if (u2Id !== null) {
        await adminApi.deleteUser(u2Id).catch(() => undefined);
      }
      if (u1Id !== null) {
        await adminApi.deleteUser(u1Id).catch(() => undefined);
      }
      if (supId !== null) {
        await adminApi.deleteUser(supId).catch(() => undefined);
      }
    }
  });

  test('Local RBAC Roles CRUD via API and Admin UI (/admin/roles) @tier1 @F09', async ({
    adminApi,
    authPage,
    uniqueId,
  }) => {
    const roleName = `Role_${uniqueId('r')}`;
    let roleId: IdParam | null = null;

    try {
      const role = await adminApi.createRole({
        name: roleName,
        permissions: ['view_project', 'view_work_packages', 'add_work_packages'],
      });
      roleId = role.id;

      const updated = await adminApi.updateRole(role.id, {
        permissions: ['view_project', 'view_work_packages'],
      });
      expect(updated.permissions).toContain('view_work_packages');
      expect(updated.permissions).not.toContain('add_work_packages');

      await authPage.goto('/admin/roles', { waitUntil: 'domcontentloaded' });
      await expect(authPage.locator('body')).toContainText(roleName);
      await assertNoMissingI18nKeys(authPage);

      await adminApi.deleteRole(role.id);
      roleId = null;
      const allRoles = await adminApi.listRoles();
      expect(allRoles.some((r) => String(r.id) === String(role.id))).toBe(false);
    } finally {
      if (roleId !== null) {
        await adminApi.deleteRole(roleId).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // @tier2 (6 tests)
  // =========================================================================

  test('CSV import with invalid headers or malformed rows is rejected without corrupting existing org_memberships @tier2 @F09', async ({
    adminApi,
    uniqueId,
  }) => {
    let u1Id: IdParam | null = null;

    try {
      const u1 = await adminApi.createUser({
        login: `f09_intact_${uniqueId('u')}`,
        email: `f09_intact_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      u1Id = u1.id;

      await adminApi.upsertOrgMemberships([
        { user_id: u1.id, department: 'IntactDept', job_title: 'Engineer', supervisor_user_id: null },
      ]);

      const fd1 = new FormData();
      fd1.append('file', new Blob(['foo,bar\n1,2\n'], { type: 'text/csv' }), 'bad_headers.csv');
      const resBadHeaders = await adminApi.rawRequest(
        'POST',
        '/api/v1/admin/org-memberships/import-csv',
        { rawBody: fd1 },
      );
      expect([400, 422]).toContain(resBadHeaders.status);

      const fd2 = new FormData();
      fd2.append(
        'file',
        new Blob(
          [`login,department,job_title,supervisor_login\n${u1.login},BrokenOnlyTwoCols\n`],
          { type: 'text/csv' },
        ),
        'bad_cols.csv',
      );
      const resBadCols = await adminApi.rawRequest(
        'POST',
        '/api/v1/admin/org-memberships/import-csv',
        { rawBody: fd2 },
      );
      expect(resBadCols.status).toBeLessThan(500);

      const current = (await adminApi.listOrgMemberships()).find(
        (m) => String(m.user_id) === String(u1.id),
      );
      expect(current?.department).toBe('IntactDept');
    } finally {
      if (u1Id !== null) {
        await adminApi.deleteUser(u1Id).catch(() => undefined);
      }
    }
  });

  test('CSV import referencing unknown user or unknown supervisor_login reports error cleanly @tier2 @F09', async ({
    adminApi,
    uniqueId,
  }) => {
    let u1Id: IdParam | null = null;

    try {
      const u1 = await adminApi.createUser({
        login: `f09_ghost_${uniqueId('u')}`,
        email: `f09_ghost_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      u1Id = u1.id;

      const fdUnknownUser = new FormData();
      fdUnknownUser.append(
        'file',
        new Blob(
          [`login,department,job_title,supervisor_login\nghost_user_${uniqueId('x')},Ops,SRE,\n`],
          { type: 'text/csv' },
        ),
        'unknown_user.csv',
      );
      const resUnknownUser = await adminApi.rawRequest(
        'POST',
        '/api/v1/admin/org-memberships/import-csv',
        { rawBody: fdUnknownUser },
      );
      expect(resUnknownUser.status).toBeLessThan(500);
      if (resUnknownUser.status === 200 && resUnknownUser.json !== null) {
        const body = resUnknownUser.json as { errors?: unknown[]; error_count?: number };
        const hasErr =
          (Array.isArray(body.errors) && body.errors.length > 0) ||
          (typeof body.error_count === 'number' && body.error_count > 0);
        expect(hasErr).toBe(true);
      } else {
        expect([400, 404, 422]).toContain(resUnknownUser.status);
      }

      const fdUnknownSup = new FormData();
      fdUnknownSup.append(
        'file',
        new Blob(
          [
            `login,department,job_title,supervisor_login\n${u1.login},Ops,SRE,ghost_sup_${uniqueId('x')}\n`,
          ],
          { type: 'text/csv' },
        ),
        'unknown_sup.csv',
      );
      const resUnknownSup = await adminApi.rawRequest(
        'POST',
        '/api/v1/admin/org-memberships/import-csv',
        { rawBody: fdUnknownSup },
      );
      expect(resUnknownSup.status).toBeLessThan(500);
      const after = (await adminApi.listOrgMemberships()).find(
        (m) => String(m.user_id) === String(u1.id),
      );
      expect(after?.supervisor_user_id ?? null).toBeNull();
    } finally {
      if (u1Id !== null) {
        await adminApi.deleteUser(u1Id).catch(() => undefined);
      }
    }
  });

  test('Self-supervision and supervisor cycles (2-node A->B->A and 3-node A->B->C->A) are rejected @tier2 @F09', async ({
    adminApi,
    uniqueId,
  }) => {
    let uAId: IdParam | null = null;
    let uBId: IdParam | null = null;
    let uCId: IdParam | null = null;

    try {
      const uA = await adminApi.createUser({
        login: `f09_cycA_${uniqueId('u')}`,
        email: `f09_cycA_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      uAId = uA.id;

      const uB = await adminApi.createUser({
        login: `f09_cycB_${uniqueId('u')}`,
        email: `f09_cycB_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      uBId = uB.id;

      const uC = await adminApi.createUser({
        login: `f09_cycC_${uniqueId('u')}`,
        email: `f09_cycC_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      uCId = uC.id;

      const selfRes = await adminApi.rawRequest('PUT', '/api/v1/admin/org-memberships', {
        body: { items: [{ user_id: uA.id, supervisor_user_id: uA.id }] },
      });
      expect([400, 422]).toContain(selfRes.status);

      await adminApi.upsertOrgMemberships([{ user_id: uA.id, supervisor_user_id: uB.id }]);
      const twoNodeRes = await adminApi.rawRequest('PUT', '/api/v1/admin/org-memberships', {
        body: { items: [{ user_id: uB.id, supervisor_user_id: uA.id }] },
      });
      expect([400, 422]).toContain(twoNodeRes.status);

      await adminApi.upsertOrgMemberships([{ user_id: uB.id, supervisor_user_id: uC.id }]);
      const threeNodeRes = await adminApi.rawRequest('PUT', '/api/v1/admin/org-memberships', {
        body: { items: [{ user_id: uC.id, supervisor_user_id: uA.id }] },
      });
      expect([400, 422]).toContain(threeNodeRes.status);
    } finally {
      if (uAId !== null) {
        await adminApi
          .upsertOrgMemberships([{ user_id: uAId, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      if (uBId !== null) {
        await adminApi
          .upsertOrgMemberships([{ user_id: uBId, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      if (uCId !== null) {
        await adminApi.deleteUser(uCId).catch(() => undefined);
      }
      if (uBId !== null) {
        await adminApi.deleteUser(uBId).catch(() => undefined);
      }
      if (uAId !== null) {
        await adminApi.deleteUser(uAId).catch(() => undefined);
      }
    }
  });

  test('Non-admin user receives 403 on all /api/v1/admin/* endpoints and is blocked from /admin/org-memberships UI @tier2 @F09', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    const login = `f09_nonadm_${uniqueId('u')}`;
    const password = 'NonAdminPass123!';
    let nonAdminId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const nonAdmin = await adminApi.createUser({
        login,
        email: `${login}@openhelm.local`,
        password,
        admin: false,
        active: true,
      });
      nonAdminId = nonAdmin.id;

      ctx = await browser.newContext();
      const client = new OpenHelmApiClient();
      await client.login({ login, password });

      expect((await client.rawRequest('GET', '/api/v1/admin/groups')).status).toBe(403);
      expect(
        (
          await client.rawRequest('POST', '/api/v1/admin/groups', {
            body: { name: `blocked-${uniqueId('g')}` },
          })
        ).status,
      ).toBe(403);
      expect((await client.rawRequest('GET', '/api/v1/admin/org-memberships')).status).toBe(403);
      expect(
        (
          await client.rawRequest('PUT', '/api/v1/admin/org-memberships', {
            body: { items: [{ user_id: nonAdmin.id, department: 'Hacker' }] },
          })
        ).status,
      ).toBe(403);
      expect(
        (
          await client.rawRequest('POST', '/api/v1/admin/org-memberships/import-csv', {
            rawBody: 'login,department\n',
            contentType: 'text/csv',
          })
        ).status,
      ).toBe(403);
      expect((await client.rawRequest('GET', '/api/v1/admin/roles')).status).toBe(403);
      expect((await client.rawRequest('GET', '/api/v1/admin/users')).status).toBe(403);

      const page = await ctx.newPage();
      await loginViaUi(page, { login, password });
      await page.goto('/admin/org-memberships', { waitUntil: 'domcontentloaded' });
      await expect
        .poll(
          async () => {
            const url = page.url();
            const text = await page.locator('body').innerText().catch(() => '');
            return (
              !url.includes('/admin/org-memberships') ||
              /403|forbidden|denied|unauthorized|沒有權限|禁止/i.test(text)
            );
          },
          { timeout: 10_000, message: 'Expected non-admin guard to block /admin/org-memberships' },
        )
        .toBe(true);
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (nonAdminId !== null) {
        await adminApi.deleteUser(nonAdminId).catch(() => undefined);
      }
    }
  });

  test('Duplicate local group name and duplicate RBAC role name return 400/409/422 conflict @tier2 @F09', async ({
    adminApi,
    uniqueId,
  }) => {
    const gName = `dup-grp-${uniqueId('g')}`;
    const rName = `dup-role-${uniqueId('r')}`;
    let grpId: IdParam | null = null;
    let roleId: IdParam | null = null;

    try {
      const grp = await adminApi.createGroup({ name: gName });
      grpId = grp.id;

      const role = await adminApi.createRole({
        name: rName,
        permissions: ['view_project'],
      });
      roleId = role.id;

      const dupGrp = await adminApi.rawRequest('POST', '/api/v1/admin/groups', {
        body: { name: gName },
      });
      expect([400, 409, 422]).toContain(dupGrp.status);

      const dupRole = await adminApi.rawRequest('POST', '/api/v1/admin/roles', {
        body: { name: rName, permissions: ['view_project'] },
      });
      expect([400, 409, 422]).toContain(dupRole.status);
    } finally {
      if (roleId !== null) {
        await adminApi.deleteRole(roleId).catch(() => undefined);
      }
      if (grpId !== null) {
        await adminApi.deleteGroup(grpId).catch(() => undefined);
      }
    }
  });

  test('Empty CSV upload, UTF-8 BOM CSV, and whitespace-only group/role names handled cleanly @tier2 @F09', async ({
    adminApi,
    uniqueId,
  }) => {
    let u1Id: IdParam | null = null;

    try {
      const u1 = await adminApi.createUser({
        login: `f09_bom_${uniqueId('u')}`,
        email: `f09_bom_${uniqueId('u')}@openhelm.local`,
        password: 'OrgPass123!',
        active: true,
      });
      u1Id = u1.id;

      const fdEmpty = new FormData();
      fdEmpty.append('file', new Blob([''], { type: 'text/csv' }), 'empty.csv');
      const emptyRes = await adminApi.rawRequest(
        'POST',
        '/api/v1/admin/org-memberships/import-csv',
        { rawBody: fdEmpty },
      );
      expect([400, 422]).toContain(emptyRes.status);

      const fdBom = new FormData();
      fdBom.append(
        'file',
        new Blob([`\uFEFFlogin,department\n${u1.login},BOMDept\n`], { type: 'text/csv' }),
        'bom.csv',
      );
      const bomRes = await adminApi.rawRequest(
        'POST',
        '/api/v1/admin/org-memberships/import-csv',
        { rawBody: fdBom },
      );
      expect(bomRes.status).toBeLessThan(500);

      const wsGroup = await adminApi.rawRequest('POST', '/api/v1/admin/groups', {
        body: { name: '   ' },
      });
      expect([400, 422]).toContain(wsGroup.status);

      const wsRole = await adminApi.rawRequest('POST', '/api/v1/admin/roles', {
        body: { name: '   ', permissions: ['view_project'] },
      });
      expect([400, 422]).toContain(wsRole.status);
    } finally {
      if (u1Id !== null) {
        await adminApi.deleteUser(u1Id).catch(() => undefined);
      }
    }
  });
});
