import type { BrowserContext } from '@playwright/test';
import {
  type AdminUserDto,
  type IdParam,
  type JsonObject,
  OpenHelmApiClient,
  type RoleDto,
  type WorkflowApprovalStepInput,
} from '../../helpers/api';
import { loginViaApi, loginViaUi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';

interface ScopedUser {
  user: AdminUserDto;
  password: string;
  client: OpenHelmApiClient;
  roleId: IdParam;
  membershipId: IdParam;
}

async function createUser(
  adminApi: OpenHelmApiClient,
  prefix: string,
): Promise<{ user: AdminUserDto; password: string; client: OpenHelmApiClient }> {
  const suffix = `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
  const password = 'DashUser123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: prefix,
    last_name: 'Dash',
    display_name: `${prefix} ${suffix}`,
    admin: false,
    active: true,
  });
  const client = new OpenHelmApiClient();
  await loginViaApi(client, { login: user.login, password });
  return { user, password, client };
}

async function createMember(
  adminApi: OpenHelmApiClient,
  projectId: IdParam,
  prefix: string,
  permissions: string[],
): Promise<ScopedUser> {
  const base = await createUser(adminApi, prefix);
  const role: RoleDto = await adminApi.createRole({
    name: `DashRole_${base.user.login}`,
    permissions,
  });
  const membership = await adminApi.createProjectMembership(projectId, {
    user_id: base.user.id,
    role_ids: [role.id],
  });
  return {
    ...base,
    roleId: role.id,
    membershipId: membership.id,
  };
}

function makeWidget(
  identifier: string,
  startRow: number,
  endRow: number,
  startCol: number,
  endCol: number,
  options?: JsonObject,
): JsonObject {
  return {
    identifier,
    widget_identifier: identifier,
    start_row: startRow,
    end_row: endRow,
    start_column: startCol,
    end_column: endCol,
    options: options ?? {},
  };
}

test.describe('F23: Project Overview & My Page Dashboards', () => {
  test('My Page (/my/page) and GET /api/v1/dashboards/my-page render "My Work Packages" / "我的任務" widget for assigned WPs @tier1 @F23', async ({
    adminApi,
    browser,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('mypagewp');
    const proj = await createTestProject({ modules: ['overview', 'work_packages'] });
    let assignee: ScopedUser | null = null;
    let wpId: IdParam | null = null;
    let context: BrowserContext | null = null;

    try {
      assignee = await createMember(adminApi, proj.id, `Asg_${tag}`, [
        'view_project',
        'view_work_packages',
      ]);
      const wp = await createTestWp({
        project_id: proj.id,
        assigned_to_id: assignee.user.id,
        subject: `MyAssignedWP_${tag}`,
      });
      wpId = wp.id;

      const dash = await assignee.client.getMyPageDashboard();
      expect(Array.isArray(dash.widgets)).toBe(true);

      context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on('pageerror', (err) => pageErrors.push(err.message));

      await loginViaUi(page, { login: assignee.user.login, password: assignee.password });
      await page.goto('/my/page');
      await expect(page.locator('body')).toContainText(/My Work Packages|我的任務/i);
      await expect(page.locator('body')).toContainText(wp.subject);
      await expect(page.locator('body')).toContainText(`#${wp.id}`);
      expect(pageErrors).toEqual([]);
    } finally {
      if (context) await context.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (assignee) {
        await adminApi.deleteProjectMembership(proj.id, assignee.membershipId).catch(() => undefined);
        await adminApi.deleteRole(assignee.roleId).catch(() => undefined);
        await adminApi.deleteUser(assignee.user.id).catch(() => undefined);
      }
    }
  });

  test('My Page "Pending My Approval" / "待我審批" widget surfaces pending Status Gate requests and clears after approval @tier1 @F23', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('mypageapp');
    const proj = await createTestProject({ modules: ['overview', 'work_packages'] });
    let typeId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sApprovedId: IdParam | null = null;
    let sRejectedId: IdParam | null = null;
    let wfId: IdParam | null = null;
    let gateId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let submitter: ScopedUser | null = null;
    let supervisor: ScopedUser | null = null;
    let context: BrowserContext | null = null;

    try {
      const type = await adminApi.createType({ name: `MpType_${tag}` });
      typeId = type.id;
      const sOpen = await adminApi.createStatus({ name: `MpOpen_${tag}`, is_closed: false });
      sOpenId = sOpen.id;
      const sApproved = await adminApi.createStatus({ name: `MpApproved_${tag}`, is_closed: true });
      sApprovedId = sApproved.id;
      const sRejected = await adminApi.createStatus({ name: `MpRejected_${tag}`, is_closed: false });
      sRejectedId = sRejected.id;

      submitter = await createMember(adminApi, proj.id, `MpSub_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      supervisor = await createMember(adminApi, proj.id, `MpSup_${tag}`, [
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

      const gateSteps: WorkflowApprovalStepInput[] = [
        { step_order: 1, approver_type: 'author_supervisor' },
      ];
      const gate = await adminApi.createWorkflowApprovalGate({
        type_id: type.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: gateSteps,
      });
      gateId = gate.id;

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: type.id,
        status_id: sOpen.id,
        subject: `MpApprovalWP_${tag}`,
      });
      wpId = wp.id;

      const triggerRes = await submitter.client.rawRequest(
        'PATCH',
        `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}`,
        { body: { status_id: sApproved.id } },
      );
      expect([200, 202]).toContain(triggerRes.status);

      const pendingBefore = await supervisor.client.listPendingApprovals();
      expect(pendingBefore.some((p) => String(p.work_package_id) === String(wp.id))).toBe(true);

      context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on('pageerror', (err) => pageErrors.push(err.message));

      await loginViaUi(page, { login: supervisor.user.login, password: supervisor.password });
      await page.goto('/my/page');
      await expect(page.locator('body')).toContainText(/Pending My Approval|待我審批/i);
      await expect(page.locator('body')).toContainText(wp.subject);

      await supervisor.client.approveWorkPackage(wp.id, { comment: 'Approved from My Page check' });

      const pendingAfter = await supervisor.client.listPendingApprovals();
      expect(pendingAfter.some((p) => String(p.work_package_id) === String(wp.id))).toBe(false);

      await page.reload();
      await expect(page.locator(`text=${wp.subject}`)).toHaveCount(0);
      expect(pageErrors).toEqual([]);
    } finally {
      if (context) await context.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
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

  test('My Page customizable widget grid supports adding, resizing, removing, and persisting widgets @tier1 @F23', async ({
    adminApi,
    browser,
    uniqueId,
  }) => {
    const tag = uniqueId('mpgrid');
    let gridUser: Awaited<ReturnType<typeof createUser>> | null = null;
    let context: BrowserContext | null = null;

    try {
      gridUser = await createUser(adminApi, `Grid_${tag}`);
      const initial = await gridUser.client.getMyPageDashboard();
      expect(Array.isArray(initial.widgets)).toBe(true);

      const added = makeWidget('work_packages_assigned', 1, 2, 1, 2, { title: `Assigned_${tag}` });
      const afterAdd = await gridUser.client.updateMyPageDashboard({
        widgets: [added],
      });
      expect(afterAdd.widgets.length).toBe(1);

      const resized = makeWidget('work_packages_assigned', 1, 3, 1, 2, { title: `Assigned_${tag}` });
      const afterResize = await gridUser.client.updateMyPageDashboard({
        widgets: [resized],
      });
      expect(afterResize.widgets[0]?.['end_row']).toBe(3);

      context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on('pageerror', (err) => pageErrors.push(err.message));

      await loginViaUi(page, { login: gridUser.user.login, password: gridUser.password });
      await page.goto('/my/page');
      await expect(page.locator('body')).toBeVisible();
      await page.reload();
      const myWidget = page
        .locator('[data-widget-identifier="work_packages_assigned"], [data-testid*="work_packages_assigned"]')
        .or(page.getByText(`Assigned_${tag}`))
        .or(page.getByText(/My Work Packages|我的任務/i))
        .first();
      await expect(myWidget).toBeVisible();
      const persisted = await gridUser.client.getMyPageDashboard();
      expect(persisted.widgets.length).toBe(1);
      expect(persisted.widgets[0]?.['end_row']).toBe(3);

      const afterRemove = await gridUser.client.updateMyPageDashboard({ widgets: [] });
      expect(afterRemove.widgets.length).toBe(0);

      await page.reload();
      await expect(page.getByText(`Assigned_${tag}`)).toHaveCount(0);
      const persistedAfterRemove = await gridUser.client.getMyPageDashboard();
      expect(persistedAfterRemove.widgets.length).toBe(0);
      expect(pageErrors).toEqual([]);
    } finally {
      if (context) await context.close().catch(() => undefined);
      if (gridUser) await adminApi.deleteUser(gridUser.user.id).catch(() => undefined);
    }
  });

  test('Project Overview (/projects/:id/overview) renders project summary widgets via API and UI @tier1 @F23', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('overview');
    const description = `Overview summary ${tag}`;
    const proj = await createTestProject({
      description,
      modules: ['overview', 'work_packages'],
    });
    await createTestWp({ project_id: proj.id, subject: `OverviewWP_${tag}` });

    const overview = await adminApi.getProjectOverview(proj.id);
    expect(Array.isArray(overview.widgets)).toBe(true);

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto(`/projects/${proj.identifier}/overview`);
    await expect(authPage.locator('body')).toContainText(proj.name);
    await expect(authPage.locator('body')).toContainText(description);
    expect(pageErrors).toEqual([]);
  });

  test('Project Overview customizable widget grid (grids/grid_widgets) adds, resizes, removes, and persists widgets @tier1 @F23', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('ovgrid');
    const proj = await createTestProject({
      modules: ['overview', 'work_packages', 'time_costs'],
    });

    const initial = await adminApi.getProjectOverview(proj.id);
    expect(Array.isArray(initial.widgets)).toBe(true);

    const w1 = makeWidget('project_description', 1, 2, 1, 2, {
      label: `Desc_${tag}`,
      title: `Desc_${tag}`,
    });
    const w2 = makeWidget('work_packages_overview', 1, 2, 2, 3, {
      label: `Wps_${tag}`,
      title: `Wps_${tag}`,
    });

    const added = await adminApi.updateProjectOverview(proj.id, {
      widgets: [w1, w2],
    });
    expect(added.widgets.length).toBe(2);

    const resizedW1 = makeWidget('project_description', 1, 3, 1, 2, {
      label: `Desc_${tag}`,
      title: `Desc_${tag}`,
    });
    const resized = await adminApi.updateProjectOverview(proj.id, {
      widgets: [resizedW1, w2],
    });
    expect(resized.widgets[0]?.['end_row']).toBe(3);

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));
    await authPage.goto(`/projects/${proj.identifier}/overview`);
    await expect(authPage.locator('body')).toBeVisible();
    await authPage.reload();

    const ovWidget1 = authPage
      .locator('[data-widget-identifier="project_description"], [data-testid*="project_description"]')
      .or(authPage.getByText(`Desc_${tag}`))
      .or(authPage.getByText(/Project Description|Description|專案描述/i))
      .first();
    const ovWidget2 = authPage
      .locator('[data-widget-identifier="work_packages_overview"], [data-testid*="work_packages_overview"]')
      .or(authPage.getByText(`Wps_${tag}`))
      .or(authPage.getByText(/Work Packages|工作包/i))
      .first();
    await expect(ovWidget1).toBeVisible();
    await expect(ovWidget2).toBeVisible();

    const persisted = await adminApi.getProjectOverview(proj.id);
    expect(persisted.widgets.length).toBe(2);
    expect(persisted.widgets[0]?.['end_row']).toBe(3);

    const removed = await adminApi.updateProjectOverview(proj.id, { widgets: [resizedW1] });
    expect(removed.widgets.length).toBe(1);

    await authPage.reload();
    await expect(authPage.getByText(`Wps_${tag}`)).toHaveCount(0);
    const afterRemove = await adminApi.getProjectOverview(proj.id);
    expect(afterRemove.widgets.length).toBe(1);
    expect(pageErrors).toEqual([]);
  });

  test('zh-HK and en localization switches My Page and Project Overview widget titles without leaked i18n keys @tier1 @F23', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('i18ndsh');
    const proj = await createTestProject({ modules: ['overview', 'work_packages'] });
    const me = await adminApi.me();
    await createTestWp({
      project_id: proj.id,
      assigned_to_id: me.id,
      subject: `I18nMyWP_${tag}`,
    });

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto('/my/page');
    await switchLanguage(authPage, 'zh-HK');
    await expect(authPage.locator('body')).toContainText(/待我審批|我的任務/);
    await assertNoMissingI18nKeys(authPage);

    await switchLanguage(authPage, 'en');
    await expect(authPage.locator('body')).toContainText(/Pending My Approval|My Work Packages/i);
    await assertNoMissingI18nKeys(authPage);

    await authPage.goto(`/projects/${proj.identifier}/overview`);
    await switchLanguage(authPage, 'zh-HK');
    await assertNoMissingI18nKeys(authPage);

    await switchLanguage(authPage, 'en');
    await assertNoMissingI18nKeys(authPage);
    expect(pageErrors).toEqual([]);
  });

  test('invalid grid bounds (start_row > end_row or out-of-bounds column_count) return 422 @tier2 @F23', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('badbounds');
    const proj = await createTestProject({ modules: ['overview'] });
    let user: Awaited<ReturnType<typeof createUser>> | null = null;

    try {
      user = await createUser(adminApi, `Bounds_${tag}`);
      const origMyPage = await user.client.getMyPageDashboard();
      const origOverview = await adminApi.getProjectOverview(proj.id);

      const invalidPayloads = [
        [makeWidget('work_packages_assigned', 3, 1, 1, 2)],
        [makeWidget('work_packages_assigned', 1, 2, 1, 99)],
        [makeWidget('work_packages_assigned', 0, 1, 1, 2)],
      ];

      for (const widgets of invalidPayloads) {
        const mpRes = await user.client.rawRequest('PUT', '/api/v1/dashboards/my-page', {
          body: { widgets },
        });
        expect([400, 422]).toContain(mpRes.status);

        const ovRes = await adminApi.rawRequest(
          'PUT',
          `/api/v1/projects/${encodeURIComponent(String(proj.id))}/overview`,
          { body: { widgets } },
        );
        expect([400, 422]).toContain(ovRes.status);
      }

      expect((await user.client.getMyPageDashboard()).widgets).toEqual(origMyPage.widgets);
      expect((await adminApi.getProjectOverview(proj.id)).widgets).toEqual(origOverview.widgets);
    } finally {
      if (user) await adminApi.deleteUser(user.user.id).catch(() => undefined);
    }
  });

  test('user without :manage_dashboards permission receives 403 when mutating Project Overview @tier2 @F23', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('ov403');
    const proj = await createTestProject({ modules: ['overview', 'work_packages'] });
    const origOverview = await adminApi.getProjectOverview(proj.id);
    let viewer: ScopedUser | null = null;

    try {
      viewer = await createMember(adminApi, proj.id, `OvView_${tag}`, [
        'view_project',
        'view_work_packages',
      ]);

      const readRes = await viewer.client.getProjectOverview(proj.id);
      expect(Array.isArray(readRes.widgets)).toBe(true);

      const mutRes = await viewer.client.rawRequest(
        'PUT',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/overview`,
        { body: { widgets: [makeWidget('project_description', 1, 2, 1, 2)] } },
      );
      expect(mutRes.status).toBe(403);

      const afterOverview = await adminApi.getProjectOverview(proj.id);
      expect(afterOverview.widgets).toEqual(origOverview.widgets);
    } finally {
      if (viewer) {
        await adminApi.deleteProjectMembership(proj.id, viewer.membershipId).catch(() => undefined);
        await adminApi.deleteRole(viewer.roleId).catch(() => undefined);
        await adminApi.deleteUser(viewer.user.id).catch(() => undefined);
      }
    }
  });

  test('cross-user My Page mutation is rejected (403) and isolated per user @tier2 @F23', async ({
    adminApi,
    uniqueId,
  }) => {
    const tag = uniqueId('mpiso');
    let userA: Awaited<ReturnType<typeof createUser>> | null = null;
    let userB: Awaited<ReturnType<typeof createUser>> | null = null;

    try {
      userA = await createUser(adminApi, `IsoA_${tag}`);
      userB = await createUser(adminApi, `IsoB_${tag}`);

      const marker = makeWidget('work_packages_assigned', 1, 2, 1, 2, {
        marker: `SecretB_${tag}`,
      });
      const bSaved = await userB.client.updateMyPageDashboard({ widgets: [marker] });

      const aDash = await userA.client.getMyPageDashboard();
      expect(JSON.stringify(aDash)).not.toContain(`SecretB_${tag}`);

      if (bSaved.id !== undefined) {
        const directPut = await userA.client.rawRequest(
          'PUT',
          `/api/v1/dashboards/${encodeURIComponent(String(bSaved.id))}`,
          { body: { widgets: [] } },
        );
        expect([403, 404]).toContain(directPut.status);
      }

      const crossPut = await userA.client.rawRequest('PUT', '/api/v1/dashboards/my-page', {
        body: { user_id: userB.user.id, widgets: [] },
      });
      if (crossPut.ok) {
        const bAfter = await userB.client.getMyPageDashboard();
        expect(JSON.stringify(bAfter)).toContain(`SecretB_${tag}`);
      } else {
        expect([403, 422]).toContain(crossPut.status);
      }
    } finally {
      if (userB) await adminApi.deleteUser(userB.user.id).catch(() => undefined);
      if (userA) await adminApi.deleteUser(userA.user.id).catch(() => undefined);
    }
  });

  test('unknown widget identifier in My Page or Project Overview returns 422 @tier2 @F23', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('badwid');
    const proj = await createTestProject({ modules: ['overview'] });
    let user: Awaited<ReturnType<typeof createUser>> | null = null;

    try {
      user = await createUser(adminApi, `BadWid_${tag}`);
      const unknownWidgets = [makeWidget('invalid_unknown_widget_xyz', 1, 2, 1, 2)];

      const mpRes = await user.client.rawRequest('PUT', '/api/v1/dashboards/my-page', {
        body: { widgets: unknownWidgets },
      });
      expect([400, 422]).toContain(mpRes.status);

      const ovRes = await adminApi.rawRequest(
        'PUT',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/overview`,
        { body: { widgets: unknownWidgets } },
      );
      expect([400, 422]).toContain(ovRes.status);
    } finally {
      if (user) await adminApi.deleteUser(user.user.id).catch(() => undefined);
    }
  });

  test('overlapping widget coordinates in the same grid return 422 @tier2 @F23', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('overlap');
    const proj = await createTestProject({ modules: ['overview', 'work_packages'] });
    let user: Awaited<ReturnType<typeof createUser>> | null = null;

    try {
      user = await createUser(adminApi, `Overlap_${tag}`);
      const overlapping = [
        makeWidget('work_packages_assigned', 1, 3, 1, 3),
        makeWidget('work_packages_overview', 2, 4, 2, 4),
      ];

      const ovRes = await adminApi.rawRequest(
        'PUT',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/overview`,
        { body: { widgets: overlapping } },
      );
      expect([400, 422]).toContain(ovRes.status);

      const mpRes = await user.client.rawRequest('PUT', '/api/v1/dashboards/my-page', {
        body: { widgets: overlapping },
      });
      expect([400, 422]).toContain(mpRes.status);
    } finally {
      if (user) await adminApi.deleteUser(user.user.id).catch(() => undefined);
    }
  });

  test('empty dashboard widgets and bilingual empty-state rendering produce zero console/page errors @tier2 @F23', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('emptygrid');
    const proj = await createTestProject({ modules: ['overview', 'work_packages'] });
    let emptyUser: ScopedUser | null = null;
    let context: BrowserContext | null = null;

    try {
      emptyUser = await createMember(adminApi, proj.id, `Empty_${tag}`, [
        'view_project',
        'view_work_packages',
        'manage_dashboards',
      ]);
      await emptyUser.client.updateMyPageDashboard({ widgets: [] });
      await adminApi.updateProjectOverview(proj.id, { widgets: [] });

      context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on('pageerror', (err) => pageErrors.push(err.message));

      await loginViaUi(page, { login: emptyUser.user.login, password: emptyUser.password });

      await page.goto('/my/page');
      await switchLanguage(page, 'zh-HK');
      await assertNoMissingI18nKeys(page);
      await switchLanguage(page, 'en');
      await assertNoMissingI18nKeys(page);

      await page.goto(`/projects/${proj.identifier}/overview`);
      await switchLanguage(page, 'zh-HK');
      await assertNoMissingI18nKeys(page);
      await switchLanguage(page, 'en');
      await assertNoMissingI18nKeys(page);

      expect(pageErrors).toEqual([]);
    } finally {
      if (context) await context.close().catch(() => undefined);
      if (emptyUser) {
        await adminApi.deleteProjectMembership(proj.id, emptyUser.membershipId).catch(() => undefined);
        await adminApi.deleteRole(emptyUser.roleId).catch(() => undefined);
        await adminApi.deleteUser(emptyUser.user.id).catch(() => undefined);
      }
    }
  });
});
