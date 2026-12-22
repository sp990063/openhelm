import type { BrowserContext } from '@playwright/test';
import {
  type AdminUserDto,
  type CustomActionDto,
  type IdParam,
  type JsonObject,
  OpenHelmApiClient,
  type PriorityDto,
  type RoleDto,
  type WorkflowApprovalStepInput,
  type WpStatusDto,
  type WpTypeDto,
} from '../../helpers/api';
import { loginViaApi, loginViaUi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';

interface ScopedMember {
  user: AdminUserDto;
  password: string;
  client: OpenHelmApiClient;
  roleId: IdParam;
  membershipId: IdParam;
}

async function getDefaultMeta(adminApi: OpenHelmApiClient): Promise<{
  type: WpTypeDto;
  types: WpTypeDto[];
  status: WpStatusDto;
  statuses: WpStatusDto[];
  priority: PriorityDto;
  priorities: PriorityDto[];
}> {
  const [types, statuses, priorities] = await Promise.all([
    adminApi.listTypes(),
    adminApi.listStatuses(),
    adminApi.listPriorities(),
  ]);
  const type = types[0];
  const status = statuses[0];
  const priority = priorities[0];
  if (!type || !status || !priority) {
    throw new Error('Expected at least one seeded WP type, status, and priority');
  }
  return { type, types, status, statuses, priority, priorities };
}

async function createMemberWithRole(
  adminApi: OpenHelmApiClient,
  projectId: IdParam,
  prefix: string,
  permissions: string[],
): Promise<ScopedMember> {
  const suffix = `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
  const password = 'CaMember123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: prefix,
    last_name: 'Tester',
    display_name: `${prefix} ${suffix}`,
    admin: false,
    active: true,
  });
  const role: RoleDto = await adminApi.createRole({
    name: `Role_${suffix}`,
    permissions,
  });
  const membership = await adminApi.createProjectMembership(projectId, {
    user_id: user.id,
    role_ids: [role.id],
  });
  const client = new OpenHelmApiClient();
  await loginViaApi(client, { login: user.login, password });
  return { user, password, client, roleId: role.id, membershipId: membership.id };
}

function buildCustomActionPayload(opts: {
  name: string;
  description?: string;
  conditions?: JsonObject;
  actions: JsonObject;
}): Omit<CustomActionDto, 'id'> {
  return {
    name: opts.name,
    description: opts.description ?? 'Automated custom action',
    conditions: opts.conditions ?? {},
    actions: opts.actions,
  };
}

test.describe('F15: Custom Actions & Bulk Edit', () => {
  test('admin CRUD for Custom Actions via /api/v1/admin/custom-actions and /admin/custom-actions UI in en and zh-HK @tier1 @F15', async ({
    adminApi,
    authPage,
    uniqueId,
  }) => {
    const tag = uniqueId('ca');
    const name = `CA_${tag}`;
    const updatedName = `CA_Updated_${tag}`;
    let caId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const created = await adminApi.createCustomAction(
        buildCustomActionPayload({
          name,
          description: `Initial description ${tag}`,
          actions: { comment: `Executed ${tag}` },
        }),
      );
      caId = created.id;
      expect(created.id).toBeDefined();
      expect(created.name).toBe(name);

      const list = await adminApi.listCustomActions();
      expect(list.some((item) => String(item.id) === String(created.id))).toBe(true);

      const updated = await adminApi.updateCustomAction(created.id, {
        name: updatedName,
        description: `Updated description ${tag}`,
      });
      expect(updated.name).toBe(updatedName);
      expect(updated.description).toBe(`Updated description ${tag}`);

      await authPage.goto('/admin/custom-actions');
      await switchLanguage(authPage, 'en');
      await expect(authPage.locator('body')).toContainText(updatedName);
      await assertNoMissingI18nKeys(authPage);

      await switchLanguage(authPage, 'zh-HK');
      await expect(authPage.locator('body')).toContainText(updatedName);
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');

      await adminApi.deleteCustomAction(created.id);
      caId = null;

      const listAfter = await adminApi.listCustomActions();
      expect(listAfter.some((item) => String(item.id) === String(created.id))).toBe(false);
      const getDeleted = await adminApi.rawRequest(
        'GET',
        `/api/v1/admin/custom-actions/${encodeURIComponent(String(created.id))}`,
      );
      expect([404, 405]).toContain(getDeleted.status);
      expect(pageErrors).toEqual([]);
    } finally {
      if (caId !== null) {
        await adminApi.deleteCustomAction(caId).catch(() => undefined);
      }
    }
  });

  test('one-click Custom Action execution mutates status, assignee, custom field, and adds Journal comment @tier1 @F15', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('caexec');
    const meta = await getDefaultMeta(adminApi);
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    let wpId: IdParam | null = null;
    let caId: IdParam | null = null;
    let cfId: IdParam | null = null;
    let sDoneId: IdParam | null = null;
    let wfId: IdParam | null = null;
    let assignee: ScopedMember | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const sDone = await adminApi.createStatus({ name: `Done_${tag}`, is_closed: true });
      sDoneId = sDone.id;

      assignee = await createMemberWithRole(adminApi, proj.id, `Assignee_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
      ]);

      const wf = await adminApi.createWorkflow({
        type_id: meta.type.id,
        role_id: assignee.roleId,
        old_status_id: meta.status.id,
        new_status_id: sDone.id,
      });
      wfId = wf.id;

      const cf = await adminApi.createCustomField({
        name: `CAField_${tag}`,
        field_format: 'text',
        is_for_all: true,
      });
      cfId = cf.id;
      const cfKey = `cf_${String(cf.id)}`;

      const wp = await adminApi.createWorkPackage({
        project_id: proj.id,
        type_id: meta.type.id,
        status_id: meta.status.id,
        subject: `CA Target WP ${tag}`,
      });
      wpId = wp.id;

      const caName = `CompleteAction_${tag}`;
      const ca = await adminApi.createCustomAction(
        buildCustomActionPayload({
          name: caName,
          conditions: { project_ids: [proj.id] },
          actions: {
            status_id: sDone.id,
            assigned_to_id: assignee.user.id,
            custom_data: { [cfKey]: `CA-Applied-${tag}` },
            comment: `Executed via one-click ${tag}`,
          },
        }),
      );
      caId = ca.id;

      await authPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/overview`);
      const splitPane = authPage.getByTestId('wp-split-pane');
      await expect(splitPane).toBeVisible();

      const actionBtn = splitPane
        .locator(`[data-testid="custom-action-${ca.id}"], button`)
        .filter({ hasText: caName })
        .first();
      await expect(actionBtn).toBeVisible();
      const [execResponse] = await Promise.all([
        authPage.waitForResponse(
          (res) =>
            res.request().method() === 'POST' &&
            res.url().includes(
              `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}/custom-actions/${encodeURIComponent(String(ca.id))}/execute`,
            ),
          { timeout: 10_000 },
        ),
        actionBtn.click(),
      ]);
      expect(execResponse.ok()).toBe(true);

      await expect
        .poll(
          async () => {
            const current = await adminApi.getWorkPackage(wp.id);
            return (
              String(current.status_id) === String(sDone.id) &&
              String(current.assigned_to_id) === String(assignee?.user.id)
            );
          },
          { timeout: 10_000, message: 'Expected Custom Action to update status and assignee' },
        )
        .toBe(true);

      const updatedWp = await adminApi.getWorkPackage(wp.id);
      expect(String(updatedWp.status_id)).toBe(String(sDone.id));
      expect(String(updatedWp.assigned_to_id)).toBe(String(assignee.user.id));
      expect(JSON.stringify(updatedWp.custom_data ?? {})).toContain(`CA-Applied-${tag}`);

      const journals = await adminApi.listJournals(wp.id);
      const hasComment = journals.some((j) =>
        (j.notes ?? '').includes(`Executed via one-click ${tag}`),
      );
      expect(hasComment).toBe(true);

      await authPage.reload();
      await expect(authPage.getByTestId('wp-split-pane')).toBeVisible();
      await expect(authPage.getByTestId('wp-split-pane')).toContainText(sDone.name);
      expect(pageErrors).toEqual([]);
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (caId !== null) {
        await adminApi.deleteCustomAction(caId).catch(() => undefined);
      }
      if (cfId !== null) {
        await adminApi.deleteCustomField(cfId).catch(() => undefined);
      }
      if (wfId !== null) {
        await adminApi.deleteWorkflow(wfId).catch(() => undefined);
      }
      if (sDoneId !== null) {
        await adminApi.deleteStatus(sDoneId).catch(() => undefined);
      }
      if (assignee) {
        await adminApi.deleteProjectMembership(proj.id, assignee.membershipId).catch(() => undefined);
        await adminApi.deleteRole(assignee.roleId).catch(() => undefined);
        await adminApi.deleteUser(assignee.user.id).catch(() => undefined);
      }
    }
  });

  test('Custom Action condition matching restricts visibility and allows execution only when project, role, type, and status match @tier1 @F15', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('cacond');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    let typeMatchId: IdParam | null = null;
    let sReadyId: IdParam | null = null;
    let sNextId: IdParam | null = null;
    let wfId: IdParam | null = null;
    let caId: IdParam | null = null;
    let wp1Id: IdParam | null = null;
    let wp2Id: IdParam | null = null;
    let member: ScopedMember | null = null;
    let context: BrowserContext | null = null;

    try {
      const typeMatch = await adminApi.createType({ name: `TypeMatch_${tag}` });
      typeMatchId = typeMatch.id;
      const sReady = await adminApi.createStatus({ name: `Ready_${tag}`, is_closed: false });
      sReadyId = sReady.id;
      const sNext = await adminApi.createStatus({ name: `Next_${tag}`, is_closed: false });
      sNextId = sNext.id;

      member = await createMemberWithRole(adminApi, proj.id, `CondUser_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
        'add_work_package_notes',
      ]);

      const wf = await adminApi.createWorkflow({
        type_id: typeMatch.id,
        role_id: member.roleId,
        old_status_id: sReady.id,
        new_status_id: sNext.id,
      });
      wfId = wf.id;

      const caName = `ScopedAction_${tag}`;
      const ca = await adminApi.createCustomAction(
        buildCustomActionPayload({
          name: caName,
          conditions: {
            project_ids: [proj.id],
            role_ids: [member.roleId],
            type_ids: [typeMatch.id],
            status_ids: [sReady.id],
          },
          actions: { status_id: sNext.id, comment: `Matched ${tag}` },
        }),
      );
      caId = ca.id;

      const wp1 = await adminApi.createWorkPackage({
        project_id: proj.id,
        type_id: typeMatch.id,
        status_id: sReady.id,
        subject: `MatchWP1_${tag}`,
      });
      wp1Id = wp1.id;

      const wp2 = await adminApi.createWorkPackage({
        project_id: proj.id,
        type_id: typeMatch.id,
        status_id: sReady.id,
        subject: `MatchWP2_${tag}`,
      });
      wp2Id = wp2.id;

      await member.client.executeCustomAction(wp1.id, ca.id);
      const afterWp1 = await adminApi.getWorkPackage(wp1.id);
      expect(String(afterWp1.status_id)).toBe(String(sNext.id));

      context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on('pageerror', (err) => pageErrors.push(err.message));

      await loginViaUi(page, { login: member.user.login, password: member.password });
      await page.goto(`/projects/${proj.identifier}/work-packages/details/${wp2.id}/overview`);
      const splitPane = page.getByTestId('wp-split-pane');
      await expect(splitPane).toBeVisible();
      await expect(
        splitPane
          .locator(`[data-testid="custom-action-${ca.id}"], button`)
          .filter({ hasText: caName })
          .first(),
      ).toBeVisible();
      expect(pageErrors).toEqual([]);
    } finally {
      if (context) {
        await context.close().catch(() => undefined);
      }
      if (wp2Id !== null) {
        await adminApi.deleteWorkPackage(wp2Id).catch(() => undefined);
      }
      if (wp1Id !== null) {
        await adminApi.deleteWorkPackage(wp1Id).catch(() => undefined);
      }
      if (caId !== null) {
        await adminApi.deleteCustomAction(caId).catch(() => undefined);
      }
      if (wfId !== null) {
        await adminApi.deleteWorkflow(wfId).catch(() => undefined);
      }
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
      if (sNextId !== null) {
        await adminApi.deleteStatus(sNextId).catch(() => undefined);
      }
      if (sReadyId !== null) {
        await adminApi.deleteStatus(sReadyId).catch(() => undefined);
      }
      if (typeMatchId !== null) {
        await adminApi.deleteType(typeMatchId).catch(() => undefined);
      }
    }
  });

  test('bulk edit via POST /api/v1/work-packages/bulk updates status, assignee, priority, and custom_data across multiple WPs @tier1 @F15', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('bulkedit');
    const meta = await getDefaultMeta(adminApi);
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    let targetStatusId: IdParam | null = null;
    let targetPriorityId: IdParam | null = null;
    let cfId: IdParam | null = null;
    let assignee: ScopedMember | null = null;
    const wpIds: IdParam[] = [];

    try {
      const targetStatus = await adminApi.createStatus({ name: `BulkSt_${tag}`, is_closed: false });
      targetStatusId = targetStatus.id;
      const targetPriority = await adminApi.createPriority({
        name: `BulkPri_${tag}`,
        position: 99,
      });
      targetPriorityId = targetPriority.id;
      const cf = await adminApi.createCustomField({
        name: `BulkCF_${tag}`,
        field_format: 'text',
        is_for_all: true,
      });
      cfId = cf.id;
      const cfKey = `cf_${String(cf.id)}`;

      assignee = await createMemberWithRole(adminApi, proj.id, `BulkUser_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
      ]);

      for (const idx of [1, 2, 3]) {
        const wp = await adminApi.createWorkPackage({
          project_id: proj.id,
          type_id: meta.type.id,
          status_id: meta.status.id,
          priority_id: meta.priority.id,
          subject: `BulkItem_${idx}_${tag}`,
        });
        wpIds.push(wp.id);
      }

      await adminApi.bulkWorkPackages({
        action: 'edit',
        work_package_ids: wpIds,
        updates: {
          status_id: targetStatus.id,
          assigned_to_id: assignee.user.id,
          priority_id: targetPriority.id,
          custom_data: { [cfKey]: `BulkVal_${tag}` },
        },
      });

      for (const id of wpIds) {
        const fetched = await adminApi.getWorkPackage(id);
        expect(String(fetched.status_id)).toBe(String(targetStatus.id));
        expect(String(fetched.assigned_to_id)).toBe(String(assignee.user.id));
        expect(String(fetched.priority_id)).toBe(String(targetPriority.id));
        expect(JSON.stringify(fetched.custom_data ?? {})).toContain(`BulkVal_${tag}`);
      }

      const firstId = wpIds[0];
      expect(firstId).toBeDefined();
      if (firstId !== undefined) {
        const journals = await adminApi.listJournals(firstId);
        expect(journals.length).toBeGreaterThanOrEqual(1);
      }
    } finally {
      for (const id of wpIds) {
        await adminApi.deleteWorkPackage(id).catch(() => undefined);
      }
      if (cfId !== null) {
        await adminApi.deleteCustomField(cfId).catch(() => undefined);
      }
      if (targetPriorityId !== null) {
        await adminApi.deletePriority(targetPriorityId).catch(() => undefined);
      }
      if (targetStatusId !== null) {
        await adminApi.deleteStatus(targetStatusId).catch(() => undefined);
      }
      if (assignee) {
        await adminApi.deleteProjectMembership(proj.id, assignee.membershipId).catch(() => undefined);
        await adminApi.deleteRole(assignee.roleId).catch(() => undefined);
        await adminApi.deleteUser(assignee.user.id).catch(() => undefined);
      }
    }
  });

  test('bulk move and bulk delete via POST /api/v1/work-packages/bulk relocate WPs across projects and delete targets cleanly @tier1 @F15', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('bulkmv');
    const srcProj = await createTestProject({ modules: ['work_package_tracking'] });
    const dstProj = await createTestProject({ modules: ['work_package_tracking'] });
    const createdIds: IdParam[] = [];

    try {
      const m1 = await adminApi.createWorkPackage({
        project_id: srcProj.id,
        subject: `Move1_${tag}`,
      });
      const m2 = await adminApi.createWorkPackage({
        project_id: srcProj.id,
        subject: `Move2_${tag}`,
      });
      const d1 = await adminApi.createWorkPackage({
        project_id: srcProj.id,
        subject: `Del1_${tag}`,
      });
      const d2 = await adminApi.createWorkPackage({
        project_id: srcProj.id,
        subject: `Del2_${tag}`,
      });
      createdIds.push(m1.id, m2.id, d1.id, d2.id);

      await adminApi.bulkWorkPackages({
        action: 'move',
        work_package_ids: [m1.id, m2.id],
        target_project_id: dstProj.id,
      });

      const fetchedM1 = await adminApi.getWorkPackage(m1.id);
      const fetchedM2 = await adminApi.getWorkPackage(m2.id);
      expect(String(fetchedM1.project_id)).toBe(String(dstProj.id));
      expect(String(fetchedM2.project_id)).toBe(String(dstProj.id));

      const dstList = await adminApi.listWorkPackages({ project_id: dstProj.id });
      expect(dstList.some((w) => String(w.id) === String(m1.id))).toBe(true);
      expect(dstList.some((w) => String(w.id) === String(m2.id))).toBe(true);

      const srcListAfterMove = await adminApi.listWorkPackages({ project_id: srcProj.id });
      expect(srcListAfterMove.some((w) => String(w.id) === String(m1.id))).toBe(false);
      expect(srcListAfterMove.some((w) => String(w.id) === String(m2.id))).toBe(false);

      await adminApi.bulkWorkPackages({
        action: 'delete',
        work_package_ids: [d1.id, d2.id],
      });

      const getD1 = await adminApi.rawRequest(
        'GET',
        `/api/v1/work-packages/${encodeURIComponent(String(d1.id))}`,
      );
      const getD2 = await adminApi.rawRequest(
        'GET',
        `/api/v1/work-packages/${encodeURIComponent(String(d2.id))}`,
      );
      expect(getD1.status).toBe(404);
      expect(getD2.status).toBe(404);
    } finally {
      for (const id of createdIds) {
        await adminApi.deleteWorkPackage(id).catch(() => undefined);
      }
    }
  });

  test('UI multi-select checkboxes in wp-tree-table open bulk toolbar and apply bulk edit in en and zh-HK @tier1 @F15', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('uibulk');
    const meta = await getDefaultMeta(adminApi);
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    const w1 = await createTestWp({
      project_id: proj.id,
      status_id: meta.status.id,
      subject: `UiBulkA_${tag}`,
    });
    const w2 = await createTestWp({
      project_id: proj.id,
      status_id: meta.status.id,
      subject: `UiBulkB_${tag}`,
    });
    let targetStatusId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const targetStatus = await adminApi.createStatus({
        name: `UiBulkTarget_${tag}`,
        is_closed: false,
      });
      targetStatusId = targetStatus.id;

      await authPage.goto(`/projects/${proj.identifier}/work-packages`);
      const table = authPage.getByTestId('wp-tree-table');
      await expect(table).toBeVisible();
      await expect(table).toContainText(w1.subject);
      await expect(table).toContainText(w2.subject);

      const cb1 = table
        .locator(`tr:has-text("${w1.subject}") input[type="checkbox"], [role="row"]:has-text("${w1.subject}") [role="checkbox"], [role="row"]:has-text("${w1.subject}") input[type="checkbox"]`)
        .first();
      const cb2 = table
        .locator(`tr:has-text("${w2.subject}") input[type="checkbox"], [role="row"]:has-text("${w2.subject}") [role="checkbox"], [role="row"]:has-text("${w2.subject}") input[type="checkbox"]`)
        .first();
      await cb1.click();
      await cb2.click();

      const toolbar = authPage
        .locator('[data-testid="wp-bulk-toolbar"], [data-testid*="bulk"]')
        .first();
      await expect(toolbar).toBeVisible();

      await switchLanguage(authPage, 'zh-HK');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');
      await assertNoMissingI18nKeys(authPage);

      const bulkEditBtn = toolbar
        .locator('button')
        .filter({ hasText: /Bulk Edit|Edit|批量編輯|編輯/i })
        .first();
      await expect(bulkEditBtn).toBeVisible();
      await bulkEditBtn.click();

      const exactStatusSelect = authPage.getByTestId('bulk-status-select');
      const dialogScope = authPage.locator('[role="dialog"], .p-dialog');
      const bulkScope = authPage.locator('[data-testid*="bulk"]');
      const dialogStatusSelect = dialogScope.locator(
        '[data-testid="bulk-status-select"], [data-testid="wp-status-select"], select[name="status_id"]',
      );
      const bulkScopedStatusSelect = bulkScope.locator(
        '[data-testid="bulk-status-select"], [data-testid="wp-status-select"], select[name="status_id"]',
      );
      await expect(
        exactStatusSelect.or(dialogStatusSelect).or(bulkScopedStatusSelect).first(),
      ).toBeVisible();
      const statusSelect =
        (await exactStatusSelect.count()) > 0
          ? exactStatusSelect.first()
          : (await dialogStatusSelect.count()) > 0
            ? dialogStatusSelect.first()
            : bulkScopedStatusSelect.first();
      await expect(statusSelect).toBeVisible();
      const tagName = await statusSelect.evaluate((el) => el.tagName.toLowerCase());
      if (tagName === 'select') {
        await statusSelect.selectOption({ label: targetStatus.name });
      } else {
        await statusSelect.click();
        await authPage
          .locator('[role="option"], [role="listbox"] li, .p-select-option')
          .filter({ hasText: targetStatus.name })
          .first()
          .click();
      }
      const exactApplyBtn = authPage.getByTestId('bulk-apply-btn');
      const dialogSubmitBtn = dialogScope.locator('button[type="submit"]');
      const dialogNamedApplyBtn = dialogScope
        .locator('button')
        .filter({ hasText: /Apply|Save|Submit|套用|儲存/i });
      const bulkSubmitBtn = bulkScope.locator('button[type="submit"]');
      const bulkNamedApplyBtn = bulkScope
        .locator('button')
        .filter({ hasText: /Apply|Save|Submit|套用|儲存/i });

      await expect(
        exactApplyBtn
          .or(dialogSubmitBtn)
          .or(dialogNamedApplyBtn)
          .or(bulkSubmitBtn)
          .or(bulkNamedApplyBtn)
          .first(),
      ).toBeVisible();

      const applyBtn =
        (await exactApplyBtn.count()) > 0
          ? exactApplyBtn.first()
          : (await dialogSubmitBtn.count()) > 0
            ? dialogSubmitBtn.first()
            : (await dialogNamedApplyBtn.count()) > 0
              ? dialogNamedApplyBtn.first()
              : (await bulkSubmitBtn.count()) > 0
                ? bulkSubmitBtn.first()
                : bulkNamedApplyBtn.first();
      await expect(applyBtn).toBeVisible();
      const [bulkResponse] = await Promise.all([
        authPage.waitForResponse(
          (res) =>
            res.request().method() === 'POST' &&
            res.url().includes('/api/v1/work-packages/bulk'),
          { timeout: 10_000 },
        ),
        applyBtn.click(),
      ]);
      expect(bulkResponse.ok()).toBe(true);

      await expect
        .poll(
          async () => {
            const [a, b] = await Promise.all([
              adminApi.getWorkPackage(w1.id),
              adminApi.getWorkPackage(w2.id),
            ]);
            return (
              String(a.status_id) === String(targetStatus.id) &&
              String(b.status_id) === String(targetStatus.id)
            );
          },
          { timeout: 10_000 },
        )
        .toBe(true);
      expect(pageErrors).toEqual([]);
    } finally {
      await adminApi.deleteWorkPackage(w1.id).catch(() => undefined);
      await adminApi.deleteWorkPackage(w2.id).catch(() => undefined);
      if (targetStatusId !== null) {
        await adminApi.deleteStatus(targetStatusId).catch(() => undefined);
      }
    }
  });

  test('Custom Action condition mismatch (project, role, type, or status) returns 403 or 422 without mutating WP @tier2 @F15', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('camis');
    const projA = await createTestProject({ modules: ['work_package_tracking'] });
    const projB = await createTestProject({ modules: ['work_package_tracking'] });

    let t1Id: IdParam | null = null;
    let t2Id: IdParam | null = null;
    let s1Id: IdParam | null = null;
    let s2Id: IdParam | null = null;
    let sTargetId: IdParam | null = null;
    let caId: IdParam | null = null;
    let m1: ScopedMember | null = null;
    let m2: ScopedMember | null = null;
    const wpIds: IdParam[] = [];
    const wfIds: IdParam[] = [];

    try {
      const t1 = await adminApi.createType({ name: `T1_${tag}` });
      t1Id = t1.id;
      const t2 = await adminApi.createType({ name: `T2_${tag}` });
      t2Id = t2.id;
      const s1 = await adminApi.createStatus({ name: `S1_${tag}`, is_closed: false });
      s1Id = s1.id;
      const s2 = await adminApi.createStatus({ name: `S2_${tag}`, is_closed: false });
      s2Id = s2.id;
      const sTarget = await adminApi.createStatus({ name: `STarget_${tag}`, is_closed: false });
      sTargetId = sTarget.id;

      m1 = await createMemberWithRole(adminApi, projA.id, `M1_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
      ]);
      const m1ProjBMembership = await adminApi.createProjectMembership(projB.id, {
        user_id: m1.user.id,
        role_ids: [m1.roleId],
      });
      m2 = await createMemberWithRole(adminApi, projA.id, `M2_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
      ]);

      for (const roleId of [m1.roleId, m2.roleId]) {
        for (const typeId of [t1.id, t2.id]) {
          for (const oldStatusId of [s1.id, s2.id]) {
            const wf = await adminApi.createWorkflow({
              type_id: typeId,
              role_id: roleId,
              old_status_id: oldStatusId,
              new_status_id: sTarget.id,
            });
            wfIds.push(wf.id);
          }
        }
      }

      const ca = await adminApi.createCustomAction(
        buildCustomActionPayload({
          name: `StrictCA_${tag}`,
          conditions: {
            project_ids: [projA.id],
            role_ids: [m1.roleId],
            type_ids: [t1.id],
            status_ids: [s1.id],
          },
          actions: { status_id: sTarget.id },
        }),
      );
      caId = ca.id;

      const wpWrongProj = await adminApi.createWorkPackage({
        project_id: projB.id,
        type_id: t1.id,
        status_id: s1.id,
        subject: `WrongProj_${tag}`,
      });
      const wpMatch = await adminApi.createWorkPackage({
        project_id: projA.id,
        type_id: t1.id,
        status_id: s1.id,
        subject: `Match_${tag}`,
      });
      const wpWrongType = await adminApi.createWorkPackage({
        project_id: projA.id,
        type_id: t2.id,
        status_id: s1.id,
        subject: `WrongType_${tag}`,
      });
      const wpWrongStatus = await adminApi.createWorkPackage({
        project_id: projA.id,
        type_id: t1.id,
        status_id: s2.id,
        subject: `WrongStatus_${tag}`,
      });
      wpIds.push(wpWrongProj.id, wpMatch.id, wpWrongType.id, wpWrongStatus.id);

      const resProj = await m1.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${encodeURIComponent(String(wpWrongProj.id))}/custom-actions/${encodeURIComponent(String(ca.id))}/execute`,
        { body: {} },
      );
      expect([403, 422]).toContain(resProj.status);

      const resRole = await m2.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${encodeURIComponent(String(wpMatch.id))}/custom-actions/${encodeURIComponent(String(ca.id))}/execute`,
        { body: {} },
      );
      expect([403, 422]).toContain(resRole.status);

      const resType = await m1.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${encodeURIComponent(String(wpWrongType.id))}/custom-actions/${encodeURIComponent(String(ca.id))}/execute`,
        { body: {} },
      );
      expect([403, 422]).toContain(resType.status);

      const resStatus = await m1.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${encodeURIComponent(String(wpWrongStatus.id))}/custom-actions/${encodeURIComponent(String(ca.id))}/execute`,
        { body: {} },
      );
      expect([403, 422]).toContain(resStatus.status);

      expect(String((await adminApi.getWorkPackage(wpWrongProj.id)).status_id)).toBe(String(s1.id));
      expect(String((await adminApi.getWorkPackage(wpMatch.id)).status_id)).toBe(String(s1.id));
      expect(String((await adminApi.getWorkPackage(wpWrongType.id)).status_id)).toBe(String(s1.id));
      expect(String((await adminApi.getWorkPackage(wpWrongStatus.id)).status_id)).toBe(
        String(s2.id),
      );

      await adminApi.deleteProjectMembership(projB.id, m1ProjBMembership.id).catch(() => undefined);
    } finally {
      for (const id of wpIds) {
        await adminApi.deleteWorkPackage(id).catch(() => undefined);
      }
      if (caId !== null) {
        await adminApi.deleteCustomAction(caId).catch(() => undefined);
      }
      for (const wfId of wfIds) {
        await adminApi.deleteWorkflow(wfId).catch(() => undefined);
      }
      if (m2) {
        await adminApi.deleteProjectMembership(projA.id, m2.membershipId).catch(() => undefined);
        await adminApi.deleteRole(m2.roleId).catch(() => undefined);
        await adminApi.deleteUser(m2.user.id).catch(() => undefined);
      }
      if (m1) {
        await adminApi.deleteProjectMembership(projA.id, m1.membershipId).catch(() => undefined);
        await adminApi.deleteRole(m1.roleId).catch(() => undefined);
        await adminApi.deleteUser(m1.user.id).catch(() => undefined);
      }
      if (sTargetId !== null) await adminApi.deleteStatus(sTargetId).catch(() => undefined);
      if (s2Id !== null) await adminApi.deleteStatus(s2Id).catch(() => undefined);
      if (s1Id !== null) await adminApi.deleteStatus(s1Id).catch(() => undefined);
      if (t2Id !== null) await adminApi.deleteType(t2Id).catch(() => undefined);
      if (t1Id !== null) await adminApi.deleteType(t1Id).catch(() => undefined);
    }
  });

  test('Status Gate lock blocks Custom Action from bypassing approval into gated target status @tier2 @F15', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('cagate');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    let typeId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sApprovedId: IdParam | null = null;
    let sRejectedId: IdParam | null = null;
    let gateId: IdParam | null = null;
    let caId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let submitter: ScopedMember | null = null;
    let supervisor: ScopedMember | null = null;
    const wfIds: IdParam[] = [];

    try {
      const type = await adminApi.createType({ name: `GateType_${tag}` });
      typeId = type.id;
      const sOpen = await adminApi.createStatus({ name: `Open_${tag}`, is_closed: false });
      sOpenId = sOpen.id;
      const sApproved = await adminApi.createStatus({ name: `Approved_${tag}`, is_closed: true });
      sApprovedId = sApproved.id;
      const sRejected = await adminApi.createStatus({ name: `Rejected_${tag}`, is_closed: false });
      sRejectedId = sRejected.id;

      submitter = await createMemberWithRole(adminApi, proj.id, `Sub_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      supervisor = await createMemberWithRole(adminApi, proj.id, `Sup_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
      ]);

      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);

      const wf1 = await adminApi.createWorkflow({
        type_id: type.id,
        role_id: submitter.roleId,
        old_status_id: sOpen.id,
        new_status_id: sApproved.id,
      });
      wfIds.push(wf1.id);

      const caGateSteps: WorkflowApprovalStepInput[] = [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ];
      const gate = await adminApi.createWorkflowApprovalGate({
        type_id: type.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: caGateSteps,
      });
      gateId = gate.id;

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: type.id,
        status_id: sOpen.id,
        subject: `GatedCA_${tag}`,
      });
      wpId = wp.id;

      const triggerRes = await submitter.client.rawRequest(
        'PATCH',
        `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}`,
        { body: { status_id: sApproved.id } },
      );
      expect([200, 202]).toContain(triggerRes.status);

      const ca = await adminApi.createCustomAction(
        buildCustomActionPayload({
          name: `BypassGate_${tag}`,
          conditions: { project_ids: [proj.id] },
          actions: { status_id: sApproved.id },
        }),
      );
      caId = ca.id;

      const execRes = await submitter.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}/custom-actions/${encodeURIComponent(String(ca.id))}/execute`,
        { body: {} },
      );
      expect([403, 409, 422]).toContain(execRes.status);

      const wpAfter = await adminApi.getWorkPackage(wp.id);
      expect(String(wpAfter.status_id)).not.toBe(String(sApproved.id));
      const pending = await supervisor.client.listPendingApprovals();
      expect(pending.some((p) => String(p.work_package_id) === String(wp.id))).toBe(true);
    } finally {
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (caId !== null) await adminApi.deleteCustomAction(caId).catch(() => undefined);
      if (gateId !== null) await adminApi.deleteWorkflowApprovalGate(gateId).catch(() => undefined);
      for (const wfId of wfIds) {
        await adminApi.deleteWorkflow(wfId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteProjectMembership(proj.id, submitter.membershipId).catch(() => undefined);
        await adminApi.deleteRole(submitter.roleId).catch(() => undefined);
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
      if (supervisor) {
        await adminApi.deleteProjectMembership(proj.id, supervisor.membershipId).catch(() => undefined);
        await adminApi.deleteRole(supervisor.roleId).catch(() => undefined);
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (sRejectedId !== null) await adminApi.deleteStatus(sRejectedId).catch(() => undefined);
      if (sApprovedId !== null) await adminApi.deleteStatus(sApprovedId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
      if (typeId !== null) await adminApi.deleteType(typeId).catch(() => undefined);
    }
  });

  test('Status Gate lock blocks Bulk Edit from bypassing approval into gated target status @tier2 @F15', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('bulkgate');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    let typeId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sApprovedId: IdParam | null = null;
    let sRejectedId: IdParam | null = null;
    let gateId: IdParam | null = null;
    let wfId: IdParam | null = null;
    let wp1Id: IdParam | null = null;
    let wp2Id: IdParam | null = null;
    let submitter: ScopedMember | null = null;
    let supervisor: ScopedMember | null = null;

    try {
      const type = await adminApi.createType({ name: `BulkGateType_${tag}` });
      typeId = type.id;
      const sOpen = await adminApi.createStatus({ name: `Open_${tag}`, is_closed: false });
      sOpenId = sOpen.id;
      const sApproved = await adminApi.createStatus({ name: `Approved_${tag}`, is_closed: true });
      sApprovedId = sApproved.id;
      const sRejected = await adminApi.createStatus({ name: `Rejected_${tag}`, is_closed: false });
      sRejectedId = sRejected.id;

      submitter = await createMemberWithRole(adminApi, proj.id, `BulkSub_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      supervisor = await createMemberWithRole(adminApi, proj.id, `BulkSup_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
      ]);

      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);

      const wf = await adminApi.createWorkflow({
        type_id: type.id,
        role_id: submitter.roleId,
        old_status_id: sOpen.id,
        new_status_id: sApproved.id,
      });
      wfId = wf.id;

      const bulkGateSteps: WorkflowApprovalStepInput[] = [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ];
      const gate = await adminApi.createWorkflowApprovalGate({
        type_id: type.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: bulkGateSteps,
      });
      gateId = gate.id;

      const wp1 = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: type.id,
        status_id: sOpen.id,
        subject: `BulkGate1_${tag}`,
      });
      wp1Id = wp1.id;
      const wp2 = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: type.id,
        status_id: sOpen.id,
        subject: `BulkGate2_${tag}`,
      });
      wp2Id = wp2.id;

      const triggerRes = await submitter.client.rawRequest(
        'PATCH',
        `/api/v1/work-packages/${encodeURIComponent(String(wp1.id))}`,
        { body: { status_id: sApproved.id } },
      );
      expect([200, 202]).toContain(triggerRes.status);

      const bulkRes = await submitter.client.rawRequest('POST', '/api/v1/work-packages/bulk', {
        body: {
          action: 'edit',
          work_package_ids: [wp1.id, wp2.id],
          updates: { status_id: sApproved.id },
        },
      });
      expect([403, 409, 422]).toContain(bulkRes.status);

      const wp1After = await adminApi.getWorkPackage(wp1.id);
      const wp2After = await adminApi.getWorkPackage(wp2.id);
      expect(String(wp1After.status_id)).not.toBe(String(sApproved.id));
      expect(String(wp2After.status_id)).not.toBe(String(sApproved.id));
    } finally {
      if (wp2Id !== null) await adminApi.deleteWorkPackage(wp2Id).catch(() => undefined);
      if (wp1Id !== null) await adminApi.deleteWorkPackage(wp1Id).catch(() => undefined);
      if (gateId !== null) await adminApi.deleteWorkflowApprovalGate(gateId).catch(() => undefined);
      if (wfId !== null) await adminApi.deleteWorkflow(wfId).catch(() => undefined);
      if (submitter) {
        await adminApi.deleteProjectMembership(proj.id, submitter.membershipId).catch(() => undefined);
        await adminApi.deleteRole(submitter.roleId).catch(() => undefined);
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
      if (supervisor) {
        await adminApi.deleteProjectMembership(proj.id, supervisor.membershipId).catch(() => undefined);
        await adminApi.deleteRole(supervisor.roleId).catch(() => undefined);
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (sRejectedId !== null) await adminApi.deleteStatus(sRejectedId).catch(() => undefined);
      if (sApprovedId !== null) await adminApi.deleteStatus(sApprovedId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
      if (typeId !== null) await adminApi.deleteType(typeId).catch(() => undefined);
    }
  });

  test('bulk endpoint rejects empty work_package_ids, nonexistent IDs, invalid action, and missing target_project_id with 400/422 @tier2 @F15', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('bulkinv');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    const origSubject = `ValidWP_${tag}`;
    const wp = await createTestWp({ project_id: proj.id, subject: origSubject });

    const emptyIdsRes = await adminApi.rawRequest('POST', '/api/v1/work-packages/bulk', {
      body: { action: 'edit', work_package_ids: [], updates: { subject: 'Nope' } },
    });
    expect([400, 422]).toContain(emptyIdsRes.status);

    const missingWpRes = await adminApi.rawRequest('POST', '/api/v1/work-packages/bulk', {
      body: { action: 'edit', work_package_ids: [999999999], updates: { subject: 'Nope' } },
    });
    expect([400, 404, 422]).toContain(missingWpRes.status);

    const badActionRes = await adminApi.rawRequest('POST', '/api/v1/work-packages/bulk', {
      body: { action: 'invalid_op', work_package_ids: [wp.id] },
    });
    expect([400, 422]).toContain(badActionRes.status);

    const missingTargetProjRes = await adminApi.rawRequest('POST', '/api/v1/work-packages/bulk', {
      body: { action: 'move', work_package_ids: [wp.id] },
    });
    expect([400, 422]).toContain(missingTargetProjRes.status);

    const nonexistentProjRes = await adminApi.rawRequest('POST', '/api/v1/work-packages/bulk', {
      body: { action: 'move', work_package_ids: [wp.id], target_project_id: 999999999 },
    });
    expect([400, 404, 422]).toContain(nonexistentProjRes.status);

    const wpAfter = await adminApi.getWorkPackage(wp.id);
    expect(wpAfter.subject).toBe(origSubject);
    expect(String(wpAfter.project_id)).toBe(String(proj.id));
  });

  test('non-admin user is forbidden (403) from managing Custom Actions via API and /admin/custom-actions @tier2 @F15', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    const tag = uniqueId('canoadmin');
    const password = 'NonAdmin123!';
    let userId: IdParam | null = null;
    let caId: IdParam | null = null;
    let context: BrowserContext | null = null;

    try {
      const ca = await adminApi.createCustomAction(
        buildCustomActionPayload({
          name: `AdminOnlyCA_${tag}`,
          actions: { comment: 'Admin only' },
        }),
      );
      caId = ca.id;

      const user = await adminApi.createUser({
        login: `user_${tag}`,
        email: `user_${tag}@openhelm.local`,
        password,
        first_name: 'Regular',
        last_name: 'User',
        admin: false,
        active: true,
      });
      userId = user.id;

      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login: user.login, password });

      const createRes = await userClient.rawRequest('POST', '/api/v1/admin/custom-actions', {
        body: buildCustomActionPayload({ name: `Hack_${tag}`, actions: { comment: 'x' } }),
      });
      expect(createRes.status).toBe(403);

      const patchRes = await userClient.rawRequest(
        'PATCH',
        `/api/v1/admin/custom-actions/${encodeURIComponent(String(ca.id))}`,
        { body: { name: `Tampered_${tag}` } },
      );
      expect(patchRes.status).toBe(403);

      const delRes = await userClient.rawRequest(
        'DELETE',
        `/api/v1/admin/custom-actions/${encodeURIComponent(String(ca.id))}`,
      );
      expect(delRes.status).toBe(403);

      context = await browser.newContext();
      const page = await context.newPage();
      await loginViaUi(page, { login: user.login, password });
      await page.goto('/admin/custom-actions');
      await expect(page.locator('body')).toBeVisible();
      await page.waitForLoadState('networkidle').catch(() => undefined);
      await expect
        .poll(
          async () => {
            const url = new URL(page.url());
            if (!url.pathname.startsWith('/admin/custom-actions')) {
              return 'redirected';
            }
            const bodyText = await page.locator('body').innerText().catch(() => '');
            if (/403|forbidden|unauthorized|access denied|permission|權限|禁止/i.test(bodyText)) {
              return 'forbidden';
            }
            return 'still-on-admin';
          },
          { timeout: 5_000, message: 'Expected non-admin guard to redirect or show forbidden UI' },
        )
        .toMatch(/^(redirected|forbidden)$/);
      await expect(page.locator(`text=AdminOnlyCA_${tag}`)).toHaveCount(0);

      const stillExists = await adminApi.listCustomActions();
      expect(stillExists.some((item) => String(item.id) === String(ca.id))).toBe(true);
    } finally {
      if (context) await context.close().catch(() => undefined);
      if (caId !== null) await adminApi.deleteCustomAction(caId).catch(() => undefined);
      if (userId !== null) await adminApi.deleteUser(userId).catch(() => undefined);
    }
  });

  test('partial unauthorized work package in bulk edit or bulk delete is rejected cleanly without mutating unauthorized WP @tier2 @F15', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('bulkauth');
    const projA = await createTestProject({ modules: ['work_package_tracking'] });
    const projB = await createTestProject({ modules: ['work_package_tracking'], public: false });

    let member: ScopedMember | null = null;
    let wpAId: IdParam | null = null;
    let wpBId: IdParam | null = null;

    try {
      member = await createMemberWithRole(adminApi, projA.id, `Partial_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
        'delete_work_packages',
      ]);

      const origASubject = `AllowedA_${tag}`;
      const origBSubject = `ForbiddenB_${tag}`;
      const wpA = await adminApi.createWorkPackage({
        project_id: projA.id,
        subject: origASubject,
      });
      wpAId = wpA.id;
      const wpB = await adminApi.createWorkPackage({
        project_id: projB.id,
        subject: origBSubject,
      });
      wpBId = wpB.id;

      const editRes = await member.client.rawRequest('POST', '/api/v1/work-packages/bulk', {
        body: {
          action: 'edit',
          work_package_ids: [wpA.id, wpB.id],
          updates: { subject: `UnauthorizedBulk_${tag}` },
        },
      });
      expect([403, 422]).toContain(editRes.status);

      const wpBAfterEdit = await adminApi.getWorkPackage(wpB.id);
      const wpAAfterEdit = await adminApi.getWorkPackage(wpA.id);
      expect(wpBAfterEdit.subject).toBe(origBSubject);
      expect(wpAAfterEdit.subject).toBe(origASubject);

      const delRes = await member.client.rawRequest('POST', '/api/v1/work-packages/bulk', {
        body: {
          action: 'delete',
          work_package_ids: [wpA.id, wpB.id],
        },
      });
      expect([403, 422]).toContain(delRes.status);

      const getB = await adminApi.rawRequest(
        'GET',
        `/api/v1/work-packages/${encodeURIComponent(String(wpB.id))}`,
      );
      expect(getB.status).toBe(200);
    } finally {
      if (wpBId !== null) await adminApi.deleteWorkPackage(wpBId).catch(() => undefined);
      if (wpAId !== null) await adminApi.deleteWorkPackage(wpAId).catch(() => undefined);
      if (member) {
        await adminApi.deleteProjectMembership(projA.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });
});
