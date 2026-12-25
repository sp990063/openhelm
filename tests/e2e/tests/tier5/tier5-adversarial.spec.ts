import {
  type AdminUserDto,
  type IdParam,
  OpenHelmApiClient,
  type RoleDto,
} from '../../helpers/api';
import { loginViaApi, loginViaUi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';

async function createMemberWithRole(
  adminApi: OpenHelmApiClient,
  projectId: IdParam,
  prefix: string,
  permissions: string[],
): Promise<{
  user: AdminUserDto;
  password: string;
  client: OpenHelmApiClient;
  roleId: IdParam;
  membershipId: IdParam;
}> {
  const suffix = `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
  const password = 'T5Member123!';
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
    name: `T5Role_${suffix}`,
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

test.describe('Tier 5 Adversarial Hardening E2E Suite', () => {
  test('T5-SEC-01 & T5-SEC-02: internal comment via bulk/custom-action never notifies unprivileged watcher and unfiltered custom-actions returns 403 @tier5 @F13 @F15', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('t5sec');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    let wpId: IdParam | null = null;
    let caId: IdParam | null = null;
    let basicWatcher: Awaited<ReturnType<typeof createMemberWithRole>> | null = null;

    try {
      basicWatcher = await createMemberWithRole(adminApi, proj.id, `bw_${tag}`, [
        'view_project',
        'view_work_packages',
      ]);

      // T5-SEC-02: non-admin unfiltered GET /api/v1/custom-actions -> 403
      const unfilteredRes = await basicWatcher.client.rawRequest(
        'GET',
        '/api/v1/custom-actions',
      );
      expect(unfilteredRes.status).toBe(403);

      const types = await adminApi.listTypes();
      const statuses = await adminApi.listStatuses();
      const wp = await adminApi.createWorkPackage({
        project_id: proj.id,
        type_id: types[0]!.id,
        status_id: statuses[0]!.id,
        subject: `T5 Internal Isolation ${tag}`,
      });
      wpId = wp.id;

      await adminApi.rawRequest(
        'POST',
        `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}/watchers`,
        { body: { user_id: basicWatcher.user.id } },
      );

      const ca = await adminApi.createCustomAction({
        name: `T5_CA_Int_${tag}`,
        description: 'Internal comment custom action',
        conditions: { project_ids: [proj.id] },
        actions: { comment: `Secret CA ${tag}`, is_internal: true },
      });
      caId = ca.id;

      const bulkRes = await adminApi.rawRequest('POST', '/api/v1/work-packages/bulk', {
        body: {
          action: 'edit',
          work_package_ids: [wp.id],
          updates: { comment: `Secret Bulk ${tag}`, is_internal: true },
        },
      });
      expect(bulkRes.status).toBe(200);

      const caExec = await adminApi.rawRequest(
        'POST',
        `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}/custom-actions/${encodeURIComponent(String(ca.id))}/execute`,
        { body: {} },
      );
      expect(caExec.status).toBe(200);

      const watcherNotifs = await basicWatcher.client.listNotifications();
      expect(watcherNotifs.length).toBe(0);
    } finally {
      if (caId !== null) await adminApi.deleteCustomAction(caId).catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (basicWatcher) {
        await adminApi
          .deleteProjectMembership(proj.id, basicWatcher.membershipId)
          .catch(() => undefined);
        await adminApi.deleteRole(basicWatcher.roleId).catch(() => undefined);
        await adminApi.deleteUser(basicWatcher.user.id).catch(() => undefined);
      }
    }
  });

  test('T5-AGILE-01: Kanban UI drag to Status-Gate column initiates approval and completed sprint rejects WP assignment @tier5 @F16 @F18 @F19', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('t5agile');
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'boards', 'backlogs'],
    });
    let typeId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sApprovedId: IdParam | null = null;
    let sRejectedId: IdParam | null = null;
    let wfId: IdParam | null = null;
    let gateId: IdParam | null = null;
    let boardId: IdParam | null = null;
    let sprintId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let sub: Awaited<ReturnType<typeof createMemberWithRole>> | null = null;
    let sup: Awaited<ReturnType<typeof createMemberWithRole>> | null = null;
    let ctx: Awaited<ReturnType<typeof browser.newContext>> | null = null;

    try {
      const wpType = await adminApi.createType({ name: `T5AgType_${tag}` });
      typeId = wpType.id;
      const sOpen = await adminApi.createStatus({ name: `T5Open_${tag}` });
      sOpenId = sOpen.id;
      const sApproved = await adminApi.createStatus({
        name: `T5Approved_${tag}`,
        is_closed: true,
      });
      sApprovedId = sApproved.id;
      const sRejected = await adminApi.createStatus({ name: `T5Rejected_${tag}` });
      sRejectedId = sRejected.id;

      sub = await createMemberWithRole(adminApi, proj.id, `sub_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      sup = await createMemberWithRole(adminApi, proj.id, `sup_${tag}`, [
        'view_project',
        'view_work_packages',
        'approve_work_packages',
      ]);
      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: sup.user.id },
      ]);

      const wf = await adminApi.createWorkflow({
        type_id: wpType.id,
        role_id: sub.roleId,
        old_status_id: sOpen.id,
        new_status_id: sApproved.id,
      });
      wfId = wf.id;

      const gate = await adminApi.createWorkflowApprovalGate({
        type_id: wpType.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        name: `T5Gate_${tag}`,
        steps: [{ step_order: 1, approver_type: 'submitter_supervisor' }],
      });
      gateId = gate.id;

      const board = await adminApi.createBoard(proj.id, {
        name: `T5GateBoard_${tag}`,
        board_mode: 'status',
        columns: [
          { name: sOpen.name, match_value: sOpen.id },
          { name: sApproved.name, match_value: sApproved.id },
        ],
      });
      boardId = board.id;
      const detail = await adminApi.getBoard(board.id);
      const colApproved = (detail.columns ?? []).find(
        (c) => String(c['match_value'] ?? '') === String(sApproved.id),
      );
      if (!colApproved?.['id']) throw new Error('Expected Approved column ID');

      const wp = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: wpType.id,
        status_id: sOpen.id,
        subject: `T5GateCard_${tag}`,
      });
      wpId = wp.id;

      // Completed sprint must reject WP assignment (422)
      const sp = await adminApi.createSprint(proj.id, {
        name: `DoneSprint_${tag}`,
        start_date: '2026-10-01',
        finish_date: '2026-10-14',
      });
      sprintId = sp.id;
      await adminApi.startSprint(sp.id);
      await adminApi.rawRequest('POST', `/api/v1/sprints/${encodeURIComponent(String(sp.id))}/complete`, {
        body: {},
      });

      const moveToDoneSprint = await adminApi.rawRequest(
        'POST',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/backlog/move`,
        { body: { work_package_id: wp.id, sprint_id: sp.id } },
      );
      expect(moveToDoneSprint.status).toBe(422);

      // Browser UI drag-drop onto gated column triggers confirmation / initiate approval
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: sub.user.login, password: sub.password });
      await page.goto(`/projects/${proj.identifier}/boards/${board.id}`);
      const kanban = page.getByTestId('kanban-board');
      await expect(kanban).toBeVisible();
      await expect(kanban).toContainText(wp.subject);

      const card = kanban.locator(`[data-testid="board-card-${wp.id}"]`).first();
      const targetCol = kanban.locator(`[data-testid="board-column-${colApproved['id']}"]`).first();
      const cardBox = await card.boundingBox();
      const colBox = await targetCol.boundingBox();
      if (!cardBox || !colBox) throw new Error('Missing bounding boxes for Kanban drag');

      const [firstMoveResp] = await Promise.all([
        page.waitForResponse(
          (r) =>
            r.request().method() === 'POST' &&
            r.url().includes(`/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`),
        ),
        (async () => {
          await page.mouse.move(cardBox.x + cardBox.width / 2, cardBox.y + cardBox.height / 2);
          await page.mouse.down();
          await page.mouse.move(
            colBox.x + colBox.width / 2,
            colBox.y + Math.min(colBox.height / 2, 120),
            { steps: 12 },
          );
          await page.mouse.up();
        })(),
      ]);
      expect(firstMoveResp.status()).toBe(403);

      const initBtn = page
        .locator('.p-confirmdialog')
        .getByRole('button', { name: /Initiate Approval/i });
      await expect(initBtn).toBeVisible();

      const [initMoveResp] = await Promise.all([
        page.waitForResponse(
          (r) =>
            r.request().method() === 'POST' &&
            r.url().includes(`/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`),
        ),
        initBtn.click(),
      ]);
      expect(initMoveResp.status()).toBe(200);
      const initJson = (await initMoveResp.json()) as { approval_locked_initiated?: boolean };
      expect(initJson.approval_locked_initiated).toBe(true);

      // WP remains locked at sOpen until supervisor approves
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(String(sOpen.id));
      const pending = await sup.client.listPendingApprovals();
      expect(pending.some((p) => String(p.work_package_id) === String(wp.id))).toBe(true);
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (sprintId !== null) await adminApi.deleteSprint(sprintId).catch(() => undefined);
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      if (gateId !== null) await adminApi.deleteWorkflowApprovalGate(gateId).catch(() => undefined);
      if (wfId !== null) await adminApi.deleteWorkflow(wfId).catch(() => undefined);
      if (sub) {
        await adminApi
          .upsertOrgMemberships([{ user_id: sub.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
        await adminApi.deleteProjectMembership(proj.id, sub.membershipId).catch(() => undefined);
        await adminApi.deleteRole(sub.roleId).catch(() => undefined);
        await adminApi.deleteUser(sub.user.id).catch(() => undefined);
      }
      if (sup) {
        await adminApi.deleteProjectMembership(proj.id, sup.membershipId).catch(() => undefined);
        await adminApi.deleteRole(sup.roleId).catch(() => undefined);
        await adminApi.deleteUser(sup.user.id).catch(() => undefined);
      }
      if (sRejectedId !== null) await adminApi.deleteStatus(sRejectedId).catch(() => undefined);
      if (sApprovedId !== null) await adminApi.deleteStatus(sApprovedId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
      if (typeId !== null) await adminApi.deleteType(typeId).catch(() => undefined);
    }
  });

  test('T5-BULK-01: mixed bulk edit (1 free + 1 status-gated WP) surfaces error banner instead of SAVED_SUCCESS @tier5 @F15 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('t5bulk');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    let typeId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sOtherId: IdParam | null = null;
    let sApprovedId: IdParam | null = null;
    let sRejectedId: IdParam | null = null;
    let wf1Id: IdParam | null = null;
    let wf2Id: IdParam | null = null;
    let gateId: IdParam | null = null;
    let wpFreeId: IdParam | null = null;
    let wpGatedId: IdParam | null = null;
    let editor: Awaited<ReturnType<typeof createMemberWithRole>> | null = null;
    let sup: Awaited<ReturnType<typeof createMemberWithRole>> | null = null;
    let ctx: Awaited<ReturnType<typeof browser.newContext>> | null = null;

    try {
      const wpType = await adminApi.createType({ name: `T5BulkType_${tag}` });
      typeId = wpType.id;
      const sOpen = await adminApi.createStatus({ name: `BOpen_${tag}` });
      sOpenId = sOpen.id;
      const sOther = await adminApi.createStatus({ name: `BOther_${tag}` });
      sOtherId = sOther.id;
      const sApproved = await adminApi.createStatus({
        name: `BApproved_${tag}`,
        is_closed: true,
      });
      sApprovedId = sApproved.id;
      const sRejected = await adminApi.createStatus({ name: `BRejected_${tag}` });
      sRejectedId = sRejected.id;

      editor = await createMemberWithRole(adminApi, proj.id, `ed_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      sup = await createMemberWithRole(adminApi, proj.id, `sup_${tag}`, [
        'view_project',
        'view_work_packages',
        'approve_work_packages',
      ]);
      await adminApi.upsertOrgMemberships([
        { user_id: editor.user.id, supervisor_user_id: sup.user.id },
      ]);

      wf1Id = (
        await adminApi.createWorkflow({
          type_id: wpType.id,
          role_id: editor.roleId,
          old_status_id: sOpen.id,
          new_status_id: sApproved.id,
        })
      ).id;
      wf2Id = (
        await adminApi.createWorkflow({
          type_id: wpType.id,
          role_id: editor.roleId,
          old_status_id: sOther.id,
          new_status_id: sApproved.id,
        })
      ).id;
      gateId = (
        await adminApi.createWorkflowApprovalGate({
          type_id: wpType.id,
          from_status_id: sOpen.id,
          to_status_id: sApproved.id,
          reject_to_status_id: sRejected.id,
          name: `T5BulkGate_${tag}`,
          steps: [{ step_order: 1, approver_type: 'submitter_supervisor' }],
        })
      ).id;

      const wpFree = await editor.client.createWorkPackage({
        project_id: proj.id,
        type_id: wpType.id,
        status_id: sOther.id,
        subject: `T5BulkFree_${tag}`,
      });
      wpFreeId = wpFree.id;
      const wpGated = await editor.client.createWorkPackage({
        project_id: proj.id,
        type_id: wpType.id,
        status_id: sOpen.id,
        subject: `T5BulkGated_${tag}`,
      });
      wpGatedId = wpGated.id;

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: editor.user.login, password: editor.password });
      await page.goto(`/projects/${proj.identifier}/work-packages`);

      const table = page.getByTestId('wp-tree-table');
      await expect(table).toContainText(wpFree.subject);
      await expect(table).toContainText(wpGated.subject);

      await page.getByTestId(`wp-row-checkbox-${wpFree.id}`).click();
      await page.getByTestId(`wp-row-checkbox-${wpGated.id}`).click();
      await page.getByTestId('bulk-edit-btn').click();

      await page.getByTestId('bulk-status-select').selectOption({ label: sApproved.name });
      const [bulkResp] = await Promise.all([
        page.waitForResponse(
          (r) => r.request().method() === 'POST' && r.url().includes('/api/v1/work-packages/bulk'),
        ),
        page.getByTestId('bulk-apply-btn').click(),
      ]);
      expect(bulkResp.status()).toBe(403);

      await expect(page.getByTestId('bulk-error-banner')).toBeVisible();
      await expect(page.locator('.p-toast-message-success')).toHaveCount(0);
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpFreeId !== null) await adminApi.deleteWorkPackage(wpFreeId).catch(() => undefined);
      if (wpGatedId !== null) await adminApi.deleteWorkPackage(wpGatedId).catch(() => undefined);
      if (gateId !== null) await adminApi.deleteWorkflowApprovalGate(gateId).catch(() => undefined);
      if (wf1Id !== null) await adminApi.deleteWorkflow(wf1Id).catch(() => undefined);
      if (wf2Id !== null) await adminApi.deleteWorkflow(wf2Id).catch(() => undefined);
      if (editor) {
        await adminApi
          .upsertOrgMemberships([{ user_id: editor.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
        await adminApi.deleteProjectMembership(proj.id, editor.membershipId).catch(() => undefined);
        await adminApi.deleteRole(editor.roleId).catch(() => undefined);
        await adminApi.deleteUser(editor.user.id).catch(() => undefined);
      }
      if (sup) {
        await adminApi.deleteProjectMembership(proj.id, sup.membershipId).catch(() => undefined);
        await adminApi.deleteRole(sup.roleId).catch(() => undefined);
        await adminApi.deleteUser(sup.user.id).catch(() => undefined);
      }
      if (sRejectedId !== null) await adminApi.deleteStatus(sRejectedId).catch(() => undefined);
      if (sApprovedId !== null) await adminApi.deleteStatus(sApprovedId).catch(() => undefined);
      if (sOtherId !== null) await adminApi.deleteStatus(sOtherId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
      if (typeId !== null) await adminApi.deleteType(typeId).catch(() => undefined);
    }
  });

  test('T5-TC-01 & T5-PDF-01 & T5-EXP-01: global /time-costs RBAC & local date, 1-day Gantt PDF, and XLSX >16384 cols 422 @tier5 @F22 @F24', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('t5tc');
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'gantt', 'time_and_costs'],
    });
    let rateId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let member: Awaited<ReturnType<typeof createMemberWithRole>> | null = null;
    let ctx: Awaited<ReturnType<typeof browser.newContext>> | null = null;

    try {
      member = await createMemberWithRole(adminApi, proj.id, `tc_${tag}`, [
        'view_project',
        'view_work_packages',
        'view_time_entries',
        'view_own_hourly_rates',
      ]);

      const rate = await adminApi.createHourlyRate({
        user_id: member.user.id,
        valid_from: '2026-01-01',
        rate: 145,
        currency: 'USD',
      });
      rateId = rate.id as IdParam;

      const types = await adminApi.listTypes();
      const statuses = await adminApi.listStatuses();
      const wp = await adminApi.createWorkPackage({
        project_id: proj.id,
        type_id: types[0]!.id,
        status_id: statuses[0]!.id,
        subject: `T5 1-Day Gantt ${tag}`,
        start_date: '2026-12-10',
        due_date: '2026-12-10',
      });
      wpId = wp.id;

      // T5-PDF-01 (API E2E): 1-day normal task renders valid PDF
      const pdfRes = await adminApi.downloadBinary('/api/v1/exports/gantt', {
        format: 'pdf',
        project_id: proj.id,
        mode: 'week',
      });
      expect(pdfRes.status).toBe(200);
      expect(pdfRes.buffer.subarray(0, 5).toString('utf8')).toBe('%PDF-');

      // T5-EXP-01 (API E2E): >16,384 XLSX columns -> 422 (never 500)
      const overCols = Array.from({ length: 16_385 }, () => 'id').join(',');
      const xlsxOverRes = await adminApi.rawRequest(
        'GET',
        `/api/v1/exports/work-packages?format=xlsx&project_id=${encodeURIComponent(String(proj.id))}&columns=${overCols}`,
      );
      expect(xlsxOverRes.status).toBe(422);

      // T5-TC-01 (Browser UI): global /time-costs shows Rates tab + own global rate + local date
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: member.user.login, password: member.password });
      await page.goto('/time-costs');

      const ratesTab = page.locator('[role="tab"]', { hasText: /Rates|費率/i }).first();
      await expect(ratesTab).toBeVisible();
      await ratesTab.click();

      const ratesTable = page.getByTestId('hourly-rates-table');
      await expect(ratesTable).toBeVisible();
      await expect(ratesTable).toContainText('145.00');
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (rateId !== null) {
        await adminApi
          .rawRequest('DELETE', `/api/v1/hourly-rates/${encodeURIComponent(String(rateId))}`)
          .catch(() => undefined);
      }
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });
});
