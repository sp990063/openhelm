import type { BrowserContext } from '@playwright/test';
import {
  type AdminUserDto,
  type IdParam,
  type NotificationWsSession,
  OpenHelmApiClient,
  type RoleDto,
  type WorkflowApprovalGateDto,
  type WorkflowApprovalStepInput,
  type WorkflowDto,
  type WpStatusDto,
  type WpTypeDto,
} from '../../helpers/api';
import { loginViaApi, loginViaUi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';

interface GateUser {
  user: AdminUserDto;
  password: string;
  client: OpenHelmApiClient;
}

interface GateFixture {
  type: WpTypeDto;
  sOpen: WpStatusDto;
  sApproved: WpStatusDto;
  sRejected: WpStatusDto;
  submitterRole: RoleDto;
  workflows: WorkflowDto[];
  gate: WorkflowApprovalGateDto;
}

async function createGateUser(
  adminApi: OpenHelmApiClient,
  prefix: string,
): Promise<GateUser> {
  const suffix = `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
  const password = 'GateUser123!';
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
  const client = new OpenHelmApiClient();
  await loginViaApi(client, { login: user.login, password });
  return { user, password, client };
}

async function setupStatusGate(
  adminApi: OpenHelmApiClient,
  tag: string,
  steps: WorkflowApprovalStepInput[],
): Promise<GateFixture> {
  let typeId: IdParam | null = null;
  let sOpenId: IdParam | null = null;
  let sApprovedId: IdParam | null = null;
  let sRejectedId: IdParam | null = null;
  let submitterRoleId: IdParam | null = null;
  const workflowIds: IdParam[] = [];
  let gateId: IdParam | null = null;

  try {
    const type = await adminApi.createType({ name: `GateType_${tag}` });
    typeId = type.id;

    const sOpen = await adminApi.createStatus({ name: `Open_${tag}`, is_closed: false });
    sOpenId = sOpen.id;

    const sApproved = await adminApi.createStatus({ name: `Approved_${tag}`, is_closed: true });
    sApprovedId = sApproved.id;

    const sRejected = await adminApi.createStatus({ name: `Rejected_${tag}`, is_closed: false });
    sRejectedId = sRejected.id;

    const submitterRole = await adminApi.createRole({
      name: `Submitter_${tag}`,
      permissions: [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ],
    });
    submitterRoleId = submitterRole.id;

    const wf1 = await adminApi.createWorkflow({
      type_id: type.id,
      role_id: submitterRole.id,
      old_status_id: sOpen.id,
      new_status_id: sApproved.id,
    });
    workflowIds.push(wf1.id);

    const wf2 = await adminApi.createWorkflow({
      type_id: type.id,
      role_id: submitterRole.id,
      old_status_id: sOpen.id,
      new_status_id: sRejected.id,
    });
    workflowIds.push(wf2.id);

    const gate = await adminApi.createWorkflowApprovalGate({
      type_id: type.id,
      from_status_id: sOpen.id,
      to_status_id: sApproved.id,
      reject_to_status_id: sRejected.id,
      steps,
    });
    gateId = gate.id;

    return {
      type,
      sOpen,
      sApproved,
      sRejected,
      submitterRole,
      workflows: [wf1, wf2],
      gate,
    };
  } catch (err) {
    if (gateId !== null) {
      await adminApi.deleteWorkflowApprovalGate(gateId).catch(() => undefined);
    }
    for (let i = workflowIds.length - 1; i >= 0; i -= 1) {
      const wfId = workflowIds[i];
      if (wfId !== undefined) {
        await adminApi.deleteWorkflow(wfId).catch(() => undefined);
      }
    }
    if (submitterRoleId !== null) {
      await adminApi.deleteRole(submitterRoleId).catch(() => undefined);
    }
    if (sRejectedId !== null) {
      await adminApi.deleteStatus(sRejectedId).catch(() => undefined);
    }
    if (sApprovedId !== null) {
      await adminApi.deleteStatus(sApprovedId).catch(() => undefined);
    }
    if (sOpenId !== null) {
      await adminApi.deleteStatus(sOpenId).catch(() => undefined);
    }
    if (typeId !== null) {
      await adminApi.deleteType(typeId).catch(() => undefined);
    }
    throw err;
  }
}

async function teardownStatusGate(
  adminApi: OpenHelmApiClient,
  fix: GateFixture | null,
): Promise<void> {
  if (!fix) return;
  await adminApi.deleteWorkflowApprovalGate(fix.gate.id).catch(() => undefined);
  for (const wf of fix.workflows) {
    await adminApi.deleteWorkflow(wf.id).catch(() => undefined);
  }
  await adminApi.deleteRole(fix.submitterRole.id).catch(() => undefined);
  await adminApi.deleteStatus(fix.sRejected.id).catch(() => undefined);
  await adminApi.deleteStatus(fix.sApproved.id).catch(() => undefined);
  await adminApi.deleteStatus(fix.sOpen.id).catch(() => undefined);
  await adminApi.deleteType(fix.type.id).catch(() => undefined);
}

test.describe('F16: Status Gate Supervisor Approval Engine', () => {
  // =========================================================================
  // @tier1 (6 tests)
  // =========================================================================

  test('single-step submitter_supervisor gate locks target status, notifies My Page & bell, and unlocks on approve @tier1 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16t1');
    const proj = await createTestProject({ name: `GateProj ${tag}` });
    let submitter: GateUser | null = null;
    let supervisor: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;
    let ws: NotificationWsSession | null = null;

    try {
      submitter = await createGateUser(adminApi, 'sub');
      supervisor = await createGateUser(adminApi, 'sup');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      ctx = await browser.newContext();
      ws = await supervisor.client.connectNotificationsWs({
        token: supervisor.client.getBearerToken() ?? undefined,
        queryTokenParam: 'token',
      });

      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);
      await adminApi.createProjectMembership(proj.id, {
        user_id: submitter.user.id,
        role_ids: [gateFix.submitterRole.id],
      });
      await adminApi.createProjectMembership(proj.id, {
        user_id: supervisor.user.id,
        role_ids: [gateFix.submitterRole.id],
      });

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `GateWP ${tag}`,
      });
      wpId = wp.id;

      // Trigger gated transition
      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      const lockedWp = await adminApi.getWorkPackage(wp.id);
      expect(String(lockedWp.status_id)).not.toBe(String(gateFix.sApproved.id));

      const pending = await supervisor.client.listPendingApprovals();
      expect(pending.some((p) => String(p.work_package_id) === String(wp.id))).toBe(true);

      const wsMsg = await ws.waitForMessage(
        (m) => JSON.stringify(m).includes(String(wp.id)),
        10_000,
      );
      expect(JSON.stringify(wsMsg)).toContain(String(wp.id));

      const page = await ctx.newPage();
      await loginViaUi(page, { login: supervisor.user.login, password: supervisor.password });
      await page.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await expect(page.locator('body')).toContainText(wp.subject);
      await expect(page.getByTestId('notification-bell')).toBeVisible();

      await page.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`,
        { waitUntil: 'domcontentloaded' },
      );
      await page.getByTestId('approval-approve-btn').click();

      const approvedStatusId = String(gateFix.sApproved.id);
      await expect
        .poll(
          async () => String((await adminApi.getWorkPackage(wp.id)).status_id),
          { timeout: 10_000 },
        )
        .toBe(approvedStatusId);

      const journals = await adminApi.listJournals(wp.id);
      expect(journals.length).toBeGreaterThan(0);
    } finally {
      if (ws) {
        await ws.close().catch(() => undefined);
      }
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (supervisor) {
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('multi-step sequential gate uses project_supervisor_overrides over org supervisor and unlocks only after final step @tier1 @F16', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16t2');
    const proj = await createTestProject({ name: `GateMulti ${tag}` });
    let submitter: GateUser | null = null;
    let orgSup: GateUser | null = null;
    let projSup: GateUser | null = null;
    let step2User: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;

    try {
      submitter = await createGateUser(adminApi, 'msub');
      orgSup = await createGateUser(adminApi, 'morg');
      projSup = await createGateUser(adminApi, 'mproj');
      step2User = await createGateUser(adminApi, 'ms2');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
        { step_order: 2, approver_type: 'specific_user', specific_user_id: step2User.user.id },
      ]);

      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: orgSup.user.id },
      ]);
      await adminApi.createSupervisorOverride(proj.id, {
        user_id: submitter.user.id,
        supervisor_user_id: projSup.user.id,
      });
      for (const acc of [submitter, orgSup, projSup, step2User]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `MultiGate ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      expect(
        (await projSup.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(true);
      expect(
        (await orgSup.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(false);
      expect(
        (await step2User.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(false);

      await projSup.client.approveWorkPackage(wp.id, { comment: 'Step 1 OK' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(
        String(gateFix.sApproved.id),
      );
      expect(
        (await step2User.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(true);

      await step2User.client.approveWorkPackage(wp.id, { comment: 'Step 2 OK' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(
        String(gateFix.sApproved.id),
      );

      const journals = await adminApi.listJournals(wp.id);
      const serialized = JSON.stringify(journals);
      expect(serialized).toContain('Step 1 OK');
      expect(serialized).toContain('Step 2 OK');
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (step2User) {
        await adminApi.deleteUser(step2User.user.id).catch(() => undefined);
      }
      if (projSup) {
        await adminApi.deleteUser(projSup.user.id).catch(() => undefined);
      }
      if (orgSup) {
        await adminApi.deleteUser(orgSup.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('active approval_delegations allows delegate to approve with on-behalf-of bilingual attribution @tier1 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16t3');
    const proj = await createTestProject({ name: `GateDel ${tag}` });
    let submitter: GateUser | null = null;
    let supervisor: GateUser | null = null;
    let delegate: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let delegationId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      submitter = await createGateUser(adminApi, 'dsub');
      supervisor = await createGateUser(adminApi, 'dsup');
      delegate = await createGateUser(adminApi, 'ddel');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      const now = Date.now();
      const delegation = await adminApi.createApprovalDelegation({
        delegator_id: supervisor.user.id,
        delegate_id: delegate.user.id,
        valid_from: new Date(now - 3600_000).toISOString(),
        valid_until: new Date(now + 86_400_000).toISOString(),
        reason: 'Annual leave coverage',
      });
      delegationId = delegation.id;

      ctx = await browser.newContext();
      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);
      for (const acc of [submitter, supervisor, delegate]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `DelegatedWP ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      const delPending = await delegate.client.listPendingApprovals();
      expect(delPending.some((p) => String(p.work_package_id) === String(wp.id))).toBe(true);

      const page = await ctx.newPage();
      await loginViaUi(page, { login: delegate.user.login, password: delegate.password });
      await page.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`,
        { waitUntil: 'domcontentloaded' },
      );
      await page.getByTestId('approval-approve-btn').click();

      const approvedStatusId = String(gateFix.sApproved.id);
      await expect
        .poll(
          async () => String((await adminApi.getWorkPackage(wp.id)).status_id),
          { timeout: 10_000 },
        )
        .toBe(approvedStatusId);

      await switchLanguage(page, 'en');
      await page.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`,
        { waitUntil: 'domcontentloaded' },
      );
      const paneEn = await page.getByTestId('wp-split-pane').innerText();
      const journalsText = JSON.stringify(await adminApi.listJournals(wp.id));
      expect(
        /Approved by .+ on behalf of .+/i.test(paneEn) ||
          /Approved by .+ on behalf of .+/i.test(journalsText) ||
          /由 .+ 代 .+ 批核/.test(journalsText),
      ).toBe(true);

      await switchLanguage(page, 'zh-HK');
      const paneZh = await page.getByTestId('wp-split-pane').innerText();
      expect(
        /由 .+ 代 .+ 批核/.test(paneZh) || /由 .+ 代 .+ 批核/.test(journalsText),
      ).toBe(true);
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (delegationId !== null) {
        await adminApi.deleteApprovalDelegation(delegationId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (delegate) {
        await adminApi.deleteUser(delegate.user.id).catch(() => undefined);
      }
      if (supervisor) {
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('reject with mandatory reason reverts WP to reject_to_status_id and records audit journal @tier1 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16t4');
    const proj = await createTestProject({ name: `GateRej ${tag}` });
    let submitter: GateUser | null = null;
    let supervisor: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      submitter = await createGateUser(adminApi, 'rsub');
      supervisor = await createGateUser(adminApi, 'rsup');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      ctx = await browser.newContext();
      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);
      for (const acc of [submitter, supervisor]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `RejectWP ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      const page = await ctx.newPage();
      await loginViaUi(page, { login: supervisor.user.login, password: supervisor.password });
      await page.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`,
        { waitUntil: 'domcontentloaded' },
      );

      await page.getByTestId('approval-reason-input').fill('Missing QA evidence');
      await page.getByTestId('approval-reject-btn').click();

      const rejectedStatusId = String(gateFix.sRejected.id);
      await expect
        .poll(
          async () => String((await adminApi.getWorkPackage(wp.id)).status_id),
          { timeout: 10_000 },
        )
        .toBe(rejectedStatusId);

      const supPending = await supervisor.client.listPendingApprovals();
      expect(supPending.some((p) => String(p.work_package_id) === String(wp.id))).toBe(false);

      const journals = await adminApi.listJournals(wp.id);
      expect(JSON.stringify(journals)).toContain('Missing QA evidence');

      const notifs = await submitter.client.listNotifications();
      expect(JSON.stringify(notifs)).toContain(String(wp.id));
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (supervisor) {
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('assignee_supervisor, role (project_role), and user (specific_user) step types route to correct approvers @tier1 @F16', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16t5');
    const proj = await createTestProject({ name: `GateRoute ${tag}` });
    let submitter: GateUser | null = null;
    let assignee: GateUser | null = null;
    let assigneeSup: GateUser | null = null;
    let roleApprover: GateUser | null = null;
    let specificUser: GateUser | null = null;
    let approverRoleId: IdParam | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;

    try {
      submitter = await createGateUser(adminApi, 'asub');
      assignee = await createGateUser(adminApi, 'aasg');
      assigneeSup = await createGateUser(adminApi, 'aasup');
      roleApprover = await createGateUser(adminApi, 'arole');
      specificUser = await createGateUser(adminApi, 'ausr');

      const approverRole = await adminApi.createRole({
        name: `ApproverRole_${tag}`,
        permissions: ['view_project', 'view_work_packages'],
      });
      approverRoleId = approverRole.id;

      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'assignee_supervisor' },
        { step_order: 2, approver_type: 'project_role', role_id: approverRole.id },
        { step_order: 3, approver_type: 'specific_user', specific_user_id: specificUser.user.id },
      ]);

      await adminApi.upsertOrgMemberships([
        { user_id: assignee.user.id, supervisor_user_id: assigneeSup.user.id },
      ]);
      for (const acc of [submitter, assignee, assigneeSup, specificUser]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }
      await adminApi.createProjectMembership(proj.id, {
        user_id: roleApprover.user.id,
        role_ids: [approverRole.id],
      });

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        assigned_to_id: assignee.user.id,
        subject: `AllStepTypes ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      // Step 1: assignee_supervisor
      expect(
        (await assigneeSup.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(true);
      await assigneeSup.client.approveWorkPackage(wp.id, { comment: 'S1' });

      // Step 2: role
      expect(
        (await roleApprover.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(true);
      await roleApprover.client.approveWorkPackage(wp.id, { comment: 'S2' });

      // Step 3: user
      expect(
        (await specificUser.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(true);
      await specificUser.client.approveWorkPackage(wp.id, { comment: 'S3' });

      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(
        String(gateFix.sApproved.id),
      );
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (assignee) {
        await adminApi
          .upsertOrgMemberships([{ user_id: assignee.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (approverRoleId !== null) {
        await adminApi.deleteRole(approverRoleId).catch(() => undefined);
      }
      if (specificUser) {
        await adminApi.deleteUser(specificUser.user.id).catch(() => undefined);
      }
      if (roleApprover) {
        await adminApi.deleteUser(roleApprover.user.id).catch(() => undefined);
      }
      if (assigneeSup) {
        await adminApi.deleteUser(assigneeSup.user.id).catch(() => undefined);
      }
      if (assignee) {
        await adminApi.deleteUser(assignee.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('bilingual zh-HK and en Status Gate UI renders approvals tab and My Page widget cleanly @tier1 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16t6');
    const proj = await createTestProject({ name: `GateI18n ${tag}` });
    let submitter: GateUser | null = null;
    let supervisor: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      submitter = await createGateUser(adminApi, 'isub');
      supervisor = await createGateUser(adminApi, 'isup');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      ctx = await browser.newContext();
      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);
      for (const acc of [submitter, supervisor]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `BilingualGate ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      const page = await ctx.newPage();
      await loginViaUi(page, { login: supervisor.user.login, password: supervisor.password });

      for (const locale of ['zh-HK', 'en'] as const) {
        await page.goto('/my/page', { waitUntil: 'domcontentloaded' });
        await switchLanguage(page, locale);
        await expect(page.locator('body')).toContainText(/Pending\s*My\s*Approval|待我審批/i);
        await assertNoMissingI18nKeys(page);

        await page.goto(
          `/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`,
          { waitUntil: 'domcontentloaded' },
        );
        await expect(page.getByTestId('approval-approve-btn')).toBeVisible();
        await expect(page.getByTestId('approval-reject-btn')).toBeVisible();
        await expect(page.getByTestId('approval-reason-input')).toBeVisible();
        await assertNoMissingI18nKeys(page);
      }
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (supervisor) {
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // @tier2 (6 tests)
  // =========================================================================

  test('direct PATCH bypassing pending Status Gate returns 403 or 422 without changing status @tier2 @F16', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16n1');
    const proj = await createTestProject({ name: `Bypass ${tag}` });
    let submitter: GateUser | null = null;
    let supervisor: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;

    try {
      submitter = await createGateUser(adminApi, 'bsub');
      supervisor = await createGateUser(adminApi, 'bsup');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);
      for (const acc of [submitter, supervisor]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `BypassWP ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      const subBypass = await submitter.client.rawRequest('PATCH', `/api/v1/work-packages/${wp.id}`, {
        body: { status_id: gateFix.sApproved.id },
      });
      expect([403, 409, 422]).toContain(subBypass.status);

      const admBypass = await adminApi.rawRequest('PATCH', `/api/v1/work-packages/${wp.id}`, {
        body: { status_id: gateFix.sApproved.id },
      });
      expect([403, 409, 422]).toContain(admBypass.status);

      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(
        String(gateFix.sApproved.id),
      );
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (supervisor) {
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('reject with empty or whitespace-only reason is rejected with 422 @tier2 @F16', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16n2');
    const proj = await createTestProject({ name: `EmptyRej ${tag}` });
    let submitter: GateUser | null = null;
    let supervisor: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      submitter = await createGateUser(adminApi, 'esub');
      supervisor = await createGateUser(adminApi, 'esup');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      ctx = await browser.newContext();
      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);
      for (const acc of [submitter, supervisor]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `EmptyReason ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      const emptyRes = await supervisor.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/reject`,
        { body: { reason: '' } },
      );
      expect([400, 422]).toContain(emptyRes.status);

      const wsRes = await supervisor.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/reject`,
        { body: { reason: '   \n\t  ' } },
      );
      expect([400, 422]).toContain(wsRes.status);

      const page = await ctx.newPage();
      await loginViaUi(page, { login: supervisor.user.login, password: supervisor.password });
      await page.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`,
        { waitUntil: 'domcontentloaded' },
      );
      const rejectBtn = page.getByTestId('approval-reject-btn');
      if (await rejectBtn.isEnabled().catch(() => false)) {
        await rejectBtn.click();
      }

      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(
        String(gateFix.sRejected.id),
      );
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (supervisor) {
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('expired and future approval_delegations are denied with 403 @tier2 @F16', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16n3');
    const proj = await createTestProject({ name: `TimeDel ${tag}` });
    let submitter: GateUser | null = null;
    let supervisor: GateUser | null = null;
    let expiredDelegate: GateUser | null = null;
    let futureDelegate: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let expDelId: IdParam | null = null;
    let futDelId: IdParam | null = null;
    let wpId: IdParam | null = null;

    try {
      submitter = await createGateUser(adminApi, 'tsub');
      supervisor = await createGateUser(adminApi, 'tsup');
      expiredDelegate = await createGateUser(adminApi, 'texp');
      futureDelegate = await createGateUser(adminApi, 'tfut');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      const now = Date.now();
      const expDel = await adminApi.createApprovalDelegation({
        delegator_id: supervisor.user.id,
        delegate_id: expiredDelegate.user.id,
        valid_from: new Date(now - 48 * 3600_000).toISOString(),
        valid_until: new Date(now - 3600_000).toISOString(),
      });
      expDelId = expDel.id;

      const futDel = await adminApi.createApprovalDelegation({
        delegator_id: supervisor.user.id,
        delegate_id: futureDelegate.user.id,
        valid_from: new Date(now + 24 * 3600_000).toISOString(),
        valid_until: new Date(now + 48 * 3600_000).toISOString(),
      });
      futDelId = futDel.id;

      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);
      for (const acc of [submitter, supervisor, expiredDelegate, futureDelegate]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `DelegWindow ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      const expRes = await expiredDelegate.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/approve`,
        { body: {} },
      );
      expect(expRes.status).toBe(403);

      const futRes = await futureDelegate.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/approve`,
        { body: {} },
      );
      expect(futRes.status).toBe(403);

      expect(
        (await expiredDelegate.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(false);
      expect(
        (await futureDelegate.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(false);
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (futDelId !== null) {
        await adminApi.deleteApprovalDelegation(futDelId).catch(() => undefined);
      }
      if (expDelId !== null) {
        await adminApi.deleteApprovalDelegation(expDelId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (futureDelegate) {
        await adminApi.deleteUser(futureDelegate.user.id).catch(() => undefined);
      }
      if (expiredDelegate) {
        await adminApi.deleteUser(expiredDelegate.user.id).catch(() => undefined);
      }
      if (supervisor) {
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('non-approver and out-of-order Step 2 approver attempting approve or reject receive 403 @tier2 @F16', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16n4');
    const proj = await createTestProject({ name: `OutOfOrder ${tag}` });
    let submitter: GateUser | null = null;
    let step1User: GateUser | null = null;
    let step2User: GateUser | null = null;
    let bystander: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;

    try {
      submitter = await createGateUser(adminApi, 'osub');
      step1User = await createGateUser(adminApi, 'os1');
      step2User = await createGateUser(adminApi, 'os2');
      bystander = await createGateUser(adminApi, 'obyst');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'specific_user', specific_user_id: step1User.user.id },
        { step_order: 2, approver_type: 'specific_user', specific_user_id: step2User.user.id },
      ]);

      for (const acc of [submitter, step1User, step2User, bystander]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `StepOrder ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });

      const byApprove = await bystander.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/approve`,
        { body: {} },
      );
      expect(byApprove.status).toBe(403);

      const byReject = await bystander.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/reject`,
        { body: { reason: 'Nope' } },
      );
      expect(byReject.status).toBe(403);

      const earlyS2 = await step2User.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/approve`,
        { body: {} },
      );
      expect(earlyS2.status).toBe(403);

      expect(
        (await step1User.client.listPendingApprovals()).some(
          (p) => String(p.work_package_id) === String(wp.id),
        ),
      ).toBe(true);
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (bystander) {
        await adminApi.deleteUser(bystander.user.id).catch(() => undefined);
      }
      if (step2User) {
        await adminApi.deleteUser(step2User.user.id).catch(() => undefined);
      }
      if (step1User) {
        await adminApi.deleteUser(step1User.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });

  test('missing supervisor and self-delegation or delegation cycle return structured 4xx errors @tier2 @F16', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16n5');
    const proj = await createTestProject({ name: `NoSup ${tag}` });
    let noSupUser: GateUser | null = null;
    let uA: GateUser | null = null;
    let uB: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let delABId: IdParam | null = null;
    let wpId: IdParam | null = null;

    try {
      noSupUser = await createGateUser(adminApi, 'nosup');
      uA = await createGateUser(adminApi, 'dela');
      uB = await createGateUser(adminApi, 'delb');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      await adminApi.createProjectMembership(proj.id, {
        user_id: noSupUser.user.id,
        role_ids: [gateFix.submitterRole.id],
      });

      const wp = await noSupUser.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `NoSupWP ${tag}`,
      });
      wpId = wp.id;

      const missingSupRes = await noSupUser.client.rawRequest(
        'PATCH',
        `/api/v1/work-packages/${wp.id}`,
        { body: { status_id: gateFix.sApproved.id } },
      );
      expect(missingSupRes.status).toBeLessThan(500);
      expect([400, 422]).toContain(missingSupRes.status);
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(
        String(gateFix.sOpen.id),
      );

      const now = Date.now();
      const selfDel = await adminApi.rawRequest('POST', '/api/v1/admin/approval-delegations', {
        body: {
          delegator_id: uA.user.id,
          delegate_id: uA.user.id,
          valid_from: new Date(now).toISOString(),
          valid_until: new Date(now + 3600_000).toISOString(),
        },
      });
      expect([400, 422]).toContain(selfDel.status);

      const delAB = await adminApi.createApprovalDelegation({
        delegator_id: uA.user.id,
        delegate_id: uB.user.id,
        valid_from: new Date(now - 60_000).toISOString(),
        valid_until: new Date(now + 3600_000).toISOString(),
      });
      delABId = delAB.id;

      const delCycle = await adminApi.rawRequest('POST', '/api/v1/admin/approval-delegations', {
        body: {
          delegator_id: uB.user.id,
          delegate_id: uA.user.id,
          valid_from: new Date(now - 60_000).toISOString(),
          valid_until: new Date(now + 3600_000).toISOString(),
        },
      });
      expect([400, 409, 422]).toContain(delCycle.status);

      const selfSup = await adminApi.rawRequest('PUT', '/api/v1/admin/org-memberships', {
        body: { items: [{ user_id: uA.user.id, supervisor_user_id: uA.user.id }] },
      });
      expect([400, 422]).toContain(selfSup.status);
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (delABId !== null) {
        await adminApi.deleteApprovalDelegation(delABId).catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (uB) {
        await adminApi.deleteUser(uB.user.id).catch(() => undefined);
      }
      if (uA) {
        await adminApi.deleteUser(uA.user.id).catch(() => undefined);
      }
      if (noSupUser) {
        await adminApi.deleteUser(noSupUser.user.id).catch(() => undefined);
      }
    }
  });

  test('double-approve or reject after completion returns 409 or 422 without duplicating audit journals @tier2 @F16', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('f16n6');
    const proj = await createTestProject({ name: `DoubleAct ${tag}` });
    let submitter: GateUser | null = null;
    let supervisor: GateUser | null = null;
    let gateFix: GateFixture | null = null;
    let wpId: IdParam | null = null;

    try {
      submitter = await createGateUser(adminApi, 'dblsub');
      supervisor = await createGateUser(adminApi, 'dblsup');
      gateFix = await setupStatusGate(adminApi, tag, [
        { step_order: 1, approver_type: 'submitter_supervisor' },
      ]);

      await adminApi.upsertOrgMemberships([
        { user_id: submitter.user.id, supervisor_user_id: supervisor.user.id },
      ]);
      for (const acc of [submitter, supervisor]) {
        await adminApi.createProjectMembership(proj.id, {
          user_id: acc.user.id,
          role_ids: [gateFix.submitterRole.id],
        });
      }

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: gateFix.type.id,
        status_id: gateFix.sOpen.id,
        subject: `DoubleApprove ${tag}`,
      });
      wpId = wp.id;

      await submitter.client.updateWorkPackage(wp.id, {
        status_id: gateFix.sApproved.id,
      });
      await supervisor.client.approveWorkPackage(wp.id, { comment: 'First approve' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(
        String(gateFix.sApproved.id),
      );

      const journalCountBefore = (await adminApi.listJournals(wp.id)).length;

      const secondApprove = await supervisor.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/approve`,
        { body: {} },
      );
      expect([400, 404, 409, 422]).toContain(secondApprove.status);

      const postReject = await supervisor.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/approvals/reject`,
        { body: { reason: 'Too late' } },
      );
      expect([400, 404, 409, 422]).toContain(postReject.status);

      const journalCountAfter = (await adminApi.listJournals(wp.id)).length;
      expect(journalCountAfter).toBe(journalCountBefore);
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (submitter) {
        await adminApi
          .upsertOrgMemberships([{ user_id: submitter.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      await teardownStatusGate(adminApi, gateFix);
      if (supervisor) {
        await adminApi.deleteUser(supervisor.user.id).catch(() => undefined);
      }
      if (submitter) {
        await adminApi.deleteUser(submitter.user.id).catch(() => undefined);
      }
    }
  });
});
