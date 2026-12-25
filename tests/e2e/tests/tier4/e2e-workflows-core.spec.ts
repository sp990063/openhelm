import * as crypto from 'node:crypto';
import type { BrowserContext, Page } from '@playwright/test';
import {
  type AdminUserDto,
  type IdParam,
  type JsonObject,
  type NotificationWsSession,
  OpenHelmApiClient,
  type RoleDto,
  type WorkflowApprovalGateDto,
  type WorkflowDto,
  type WpStatusDto,
  type WpTypeDto,
  unwrapList,
} from '../../helpers/api';
import {
  createPatViaApi,
  generateTotpCode,
  loginViaApi,
  loginViaUi,
  patAuthHeaders,
  uniqueIdentifier,
} from '../../helpers/auth';
import { parseCsvBuffer, parseXlsxBuffer } from '../../helpers/exports';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';
import { PgHelper, sha256Buffer } from '../../helpers/migrator';

const ADMIN_USER = process.env.OPENHELM_ADMIN_USER || 'admin';
const ADMIN_PASS = process.env.OPENHELM_ADMIN_PASSWORD || 'admin1234';
const BCRYPT_HASH_LEGACY_PW = '$2b$10$6FOrsQhmiZnGswf8L01vKO6.DbCnFO.85CPAFCVZLW8yGTjrDV01u';

function getDatabaseUrl(): string {
  return (
    process.env.OPENHELM_DATABASE_URL ||
    process.env.DATABASE_URL ||
    'postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm'
  );
}

interface WorkflowActor {
  user: AdminUserDto;
  password: string;
  client: OpenHelmApiClient;
  roleId?: IdParam;
  membershipId?: IdParam;
}

async function createActor(
  adminApi: OpenHelmApiClient,
  prefix: string,
  opts?: { projectId?: IdParam; permissions?: string[]; language?: 'en' | 'zh-HK' },
): Promise<WorkflowActor> {
  const suffix = `${prefix}_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`;
  const password = 'WorkflowPass123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: prefix,
    last_name: 'Workflow',
    display_name: `${prefix} ${suffix}`,
    admin: false,
    active: true,
    language: opts?.language ?? 'en',
  });
  const client = new OpenHelmApiClient();
  await loginViaApi(client, { login: user.login, password });

  if (opts?.projectId !== undefined && opts.permissions) {
    const role: RoleDto = await adminApi.createRole({
      name: `WfRole_${suffix}`,
      permissions: opts.permissions,
    });
    const mem = await adminApi.createProjectMembership(opts.projectId, {
      user_id: user.id,
      role_ids: [role.id],
    });
    return { user, password, client, roleId: role.id, membershipId: mem.id };
  }
  return { user, password, client };
}

async function ensureActivityId(
  adminApi: OpenHelmApiClient,
  projectId: IdParam,
  name: string,
): Promise<IdParam> {
  for (const p of [
    `/api/v1/projects/${encodeURIComponent(String(projectId))}/activities`,
    '/api/v1/activities',
    '/api/v1/admin/activities',
  ]) {
    const res = await adminApi.rawRequest('GET', p);
    if (res.ok && res.json) {
      const items = unwrapList<JsonObject>(res.json as JsonObject[]);
      const found = items.find((a) => a['active'] !== false && a['id'] !== undefined) ?? items[0];
      const id = found?.['id'];
      if (typeof id === 'number' || typeof id === 'string') return id;
    }
  }
  for (const p of [
    `/api/v1/projects/${encodeURIComponent(String(projectId))}/activities`,
    '/api/v1/admin/activities',
  ]) {
    const res = await adminApi.rawRequest('POST', p, { body: { name, active: true } });
    if (res.ok && res.json && typeof res.json === 'object') {
      const id = (res.json as JsonObject)['id'];
      if (typeof id === 'number' || typeof id === 'string') return id;
    }
  }
  throw new Error('Unable to discover or create a time entry activity');
}

function extractBurndownPoints(series: unknown): number[] {
  if (!Array.isArray(series)) return [];
  const values: number[] = [];
  for (const item of series) {
    if (typeof item === 'number' && !Number.isNaN(item)) {
      values.push(item);
    } else if (item && typeof item === 'object' && !Array.isArray(item)) {
      const rec = item as Record<string, unknown>;
      for (const k of ['remaining', 'points', 'story_points', 'value', 'y', 'actual']) {
        const v = rec[k];
        if (typeof v === 'number' && !Number.isNaN(v)) {
          values.push(v);
          break;
        }
      }
    }
  }
  return values;
}

function localIsoDateOffset(base: Date, offsetDays: number): string {
  const d = new Date(base.getFullYear(), base.getMonth(), base.getDate() + offsetDays);
  return `${String(d.getFullYear()).padStart(4, '0')}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

function pickSameWeekPair(base: Date = new Date()): { dayA: string; dayB: string } {
  const isoWd = base.getDay() === 0 ? 7 : base.getDay(); // 1=Mon..7=Sun
  const mondayOffset = -(isoWd - 1);
  const weekDays = Array.from({ length: 7 }, (_, i) => localIsoDateOffset(base, mondayOffset + i));
  const localMonthPrefix = `${String(base.getFullYear()).padStart(4, '0')}-${String(base.getMonth() + 1).padStart(2, '0')}`;
  const sameMonthWeekdays = weekDays.slice(0, 5).filter((d) => d.startsWith(localMonthPrefix));
  if (sameMonthWeekdays.length >= 2) {
    return { dayA: sameMonthWeekdays[0]!, dayB: sameMonthWeekdays[1]! };
  }
  const sameMonthDays = weekDays.filter((d) => d.startsWith(localMonthPrefix));
  if (sameMonthDays.length >= 2) {
    return { dayA: sameMonthDays[0]!, dayB: sameMonthDays[1]! };
  }
  return { dayA: weekDays[0]!, dayB: weekDays[1]! };
}

async function selectPrimeOrNativeOption(
  page: Page,
  selector: string,
  optionLabel: string,
): Promise<void> {
  const el = page.locator(selector).first();
  await expect(el).toBeVisible();
  const tagName = await el.evaluate((node) => node.tagName.toLowerCase());
  if (tagName === 'select') {
    await el.selectOption({ label: optionLabel });
  } else {
    await el.click();
    await page
      .locator('[role="option"], .p-select-option, [role="menuitem"]')
      .filter({ hasText: optionLabel })
      .first()
      .click();
  }
}

test.describe('Tier 4 E2E Workflows: Core Enterprise, Status Gate, Agile, Wiki & Multi-Tenancy', () => {
  // =========================================================================
  // Scenario 1: Bilingual (zh-HK/en) Enterprise Onboarding & Org Governance
  // =========================================================================
  test('Scenario 1: Bilingual (zh-HK/en) Enterprise Onboarding & Org Governance (CSV import + Groups + RBAC + 2FA/PAT) @tier4 @F03 @F05 @F06 @F09 @F10 @F11', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('sc1');

    let sup: WorkflowActor | null = null;
    let emp: WorkflowActor | null = null;
    let groupId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let createdWpId: IdParam | null = null;
    let adminCtx: BrowserContext | null = null;
    let empCtx: BrowserContext | null = null;

    try {
      sup = await createActor(adminApi, `s1sup_${tag}`);
      emp = await createActor(adminApi, `s1emp_${tag}`, { language: 'zh-HK' });

      const parentProj = await createTestProject({
        name: `OnboardRoot_${tag}`,
        public: false,
        modules: ['work_package_tracking', 'wiki'],
      });
      const childProj = await createTestProject({
        name: `OnboardSub_${tag}`,
        parent_id: parentProj.id,
        public: false,
        modules: ['work_package_tracking'],
      });

      const grp = await adminApi.createGroup({ name: `hk-eng-${tag}` });
      groupId = grp.id;
      await adminApi.addGroupMember(grp.id, emp.user.id);

      const role = await adminApi.createRole({
        name: `OnboardContributor_${tag}`,
        permissions: ['view_project', 'view_work_packages', 'add_work_packages', 'edit_work_packages'],
      });
      roleId = role.id;

      await adminApi.createProjectMembership(parentProj.id, {
        group_id: grp.id,
        role_ids: [role.id],
      });

      // 1. Admin logs in via UI, switches to zh-HK, imports org_memberships CSV in Admin UI
      adminCtx = await browser.newContext();
      const adminPage = await adminCtx.newPage();
      await loginViaUi(adminPage, { login: ADMIN_USER, password: ADMIN_PASS });
      await adminPage.goto('/admin/org-memberships', { waitUntil: 'domcontentloaded' });
      await switchLanguage(adminPage, 'zh-HK');
      await assertNoMissingI18nKeys(adminPage);

      const csvBody = [
        'login,department,job_title,supervisor_login',
        `${emp.user.login},核心工程部,Senior Engineer,${sup.user.login}`,
      ].join('\n');
      await adminPage.getByTestId('org-csv-import-input').setInputFiles({
        name: 'onboard.csv',
        mimeType: 'text/csv',
        buffer: Buffer.from(csvBody, 'utf8'),
      });

      const importBtn = adminPage.getByRole('button', { name: /Import|Upload|匯入|上載/i }).first();
      if ((await importBtn.isVisible().catch(() => false)) && (await importBtn.isEnabled().catch(() => false))) {
        await importBtn.click();
      }

      await expect
        .poll(
          async () => {
            const mems = await adminApi.listOrgMemberships();
            const found = mems.find((m) => String(m.user_id) === String(emp?.user.id));
            return (
              found?.department === '核心工程部' &&
              String(found?.supervisor_user_id) === String(sup?.user.id)
            );
          },
          { timeout: 10_000 },
        )
        .toBe(true);

      // 2. Employee enrolls TOTP 2FA, creates PAT, logs in via UI with 2FA, verifies bilingual shell & RBAC
      const setup = await emp.client.setupTotp();
      const secret = setup.secret_base32 || setup.secret;
      await emp.client.verifyTotp({ code: generateTotpCode(secret) });

      const pat = await createPatViaApi(emp.client, { name: `emp-pat-${tag}`, scopes: ['api'] });
      const patClient = new OpenHelmApiClient({ defaultHeaders: patAuthHeaders(pat.token) });
      const wp = await patClient.createWorkPackage({
        project_id: parentProj.id,
        subject: `OnboardTask_${tag}`,
      });
      createdWpId = wp.id;

      // Employee lacks membership on private childProj and lacks admin permissions
      expect((await patClient.rawRequest('GET', `/api/v1/projects/${childProj.id}`)).status).toBe(403);
      expect((await patClient.rawRequest('GET', '/api/v1/admin/users')).status).toBe(403);

      const stepWaitMs = 30_000 - (Date.now() % 30_000) + 500;
      await new Promise((resolve) => setTimeout(resolve, Math.min(stepWaitMs, 31_000)));

      empCtx = await browser.newContext();
      const empPage = await empCtx.newPage();
      await loginViaUi(empPage, {
        login: emp.user.login,
        password: emp.password,
        totpSecret: secret,
      });

      await empPage.goto(`/projects/${parentProj.identifier}/overview`, { waitUntil: 'domcontentloaded' });
      await switchLanguage(empPage, 'zh-HK');
      await assertNoMissingI18nKeys(empPage);
      await switchLanguage(empPage, 'en');
      await assertNoMissingI18nKeys(empPage);
    } finally {
      if (empCtx) await empCtx.close().catch(() => undefined);
      if (adminCtx) await adminCtx.close().catch(() => undefined);
      if (createdWpId !== null) await adminApi.deleteWorkPackage(createdWpId).catch(() => undefined);
      if (emp) {
        await adminApi
          .upsertOrgMemberships([{ user_id: emp.user.id, department: null, job_title: null, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      if (groupId !== null) await adminApi.deleteGroup(groupId).catch(() => undefined);
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (emp) await adminApi.deleteUser(emp.user.id).catch(() => undefined);
      if (sup) await adminApi.deleteUser(sup.user.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // Scenario 2: Multi-Level Status Gate with Project Override & Leave Delegation
  // =========================================================================
  test('Scenario 2: Multi-Level Status Gate Workflow with Project Override & Leave Delegation (My Page + WS + "由 X 代 Y 批核") @tier4 @F09 @F11 @F12 @F13 @F16 @F23', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('sc2');
    const proj = await createTestProject({ name: `GateMultiSc2_${tag}` });

    let sub: WorkflowActor | null = null;
    let orgSup: WorkflowActor | null = null;
    let projSupY: WorkflowActor | null = null;
    let delX: WorkflowActor | null = null;
    let finalApprover: WorkflowActor | null = null;
    let typeObj: WpTypeDto | null = null;
    let sOpen: WpStatusDto | null = null;
    let sApproved: WpStatusDto | null = null;
    let sRejected: WpStatusDto | null = null;
    let wf: WorkflowDto | null = null;
    let gate: WorkflowApprovalGateDto | null = null;
    let delegationId: IdParam | null = null;
    let wpId: IdParam | null = null;

    let wsDel: NotificationWsSession | null = null;
    let wsFinal: NotificationWsSession | null = null;
    let subCtx: BrowserContext | null = null;
    let delCtx: BrowserContext | null = null;
    let finalCtx: BrowserContext | null = null;

    try {
      typeObj = await adminApi.createType({ name: `Sc2Type_${tag}` });
      sOpen = await adminApi.createStatus({ name: `Sc2Open_${tag}`, is_closed: false });
      sApproved = await adminApi.createStatus({ name: `Sc2Approved_${tag}`, is_closed: true });
      sRejected = await adminApi.createStatus({ name: `Sc2Rejected_${tag}`, is_closed: false });

      const perms = [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
        'approve_work_packages',
      ];
      sub = await createActor(adminApi, `s2sub_${tag}`, { projectId: proj.id, permissions: perms });
      orgSup = await createActor(adminApi, `s2org_${tag}`, { projectId: proj.id, permissions: perms });
      projSupY = await createActor(adminApi, `s2proj_${tag}`, { projectId: proj.id, permissions: perms });
      delX = await createActor(adminApi, `s2del_${tag}`, { projectId: proj.id, permissions: perms });
      finalApprover = await createActor(adminApi, `s2fin_${tag}`, {
        projectId: proj.id,
        permissions: perms,
      });

      wf = await adminApi.createWorkflow({
        type_id: typeObj.id,
        role_id: sub.roleId!,
        old_status_id: sOpen.id,
        new_status_id: sApproved.id,
      });
      gate = await adminApi.createWorkflowApprovalGate({
        type_id: typeObj.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: [
          { step_order: 1, approver_type: 'submitter_supervisor' },
          { step_order: 2, approver_type: 'specific_user', specific_user_id: finalApprover.user.id },
        ],
      });

      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: orgSup.user.id },
      ]);
      await adminApi.createSupervisorOverride(proj.id, {
        user_id: sub.user.id,
        supervisor_user_id: projSupY.user.id,
      });
      const now = Date.now();
      const del = await adminApi.createApprovalDelegation({
        delegator_id: projSupY.user.id,
        delegate_id: delX.user.id,
        valid_from: new Date(now - 3_600_000).toISOString(),
        valid_until: new Date(now + 86_400_000).toISOString(),
        reason: 'Annual leave',
      });
      delegationId = del.id;

      wsDel = await delX.client.connectNotificationsWs({
        token: delX.client.getBearerToken() ?? undefined,
        queryTokenParam: 'token',
      });
      wsFinal = await finalApprover.client.connectNotificationsWs({
        token: finalApprover.client.getBearerToken() ?? undefined,
        queryTokenParam: 'token',
      });

      const wp = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        subject: `Sc2Release_${tag}`,
      });
      wpId = wp.id;

      // Submitter triggers status change via UI split-pane
      subCtx = await browser.newContext();
      const subPage = await subCtx.newPage();
      await loginViaUi(subPage, { login: sub.user.login, password: sub.password });
      await subPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/overview`, {
        waitUntil: 'domcontentloaded',
      });
      await selectPrimeOrNativeOption(subPage, '[data-testid="wp-status-select"]', sApproved.name);

      await expect
        .poll(
          async () =>
            (await delX!.client.listPendingApprovals()).some(
              (p) => String(p.work_package_id) === String(wp.id),
            ),
          { timeout: 10_000 },
        )
        .toBe(true);

      // orgSup does NOT get step 1 because project override took precedence
      expect(
        (await orgSup.client.listPendingApprovals()).some((p) => String(p.work_package_id) === String(wp.id)),
      ).toBe(false);

      const delWsMsg = await wsDel.waitForMessage((m) => JSON.stringify(m).includes(String(wp.id)), 10_000);
      expect(JSON.stringify(delWsMsg)).toContain(String(wp.id));

      // Delegate X switches to zh-HK, sees WP on My Page, and approves step 1 -> records "由 X 代 Y 批核"
      delCtx = await browser.newContext();
      const delPage = await delCtx.newPage();
      await loginViaUi(delPage, { login: delX.user.login, password: delX.password });
      await delPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await switchLanguage(delPage, 'zh-HK');
      await expect(delPage.locator('body')).toContainText(wp.subject);
      await expect(delPage.getByTestId('notification-bell')).toBeVisible();

      await delPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`, {
        waitUntil: 'domcontentloaded',
      });
      await delPage.getByTestId('approval-approve-btn').click();

      // Step 2 routes to finalApprover
      const finWsMsg = await wsFinal.waitForMessage(
        (m) => JSON.stringify(m).includes(String(wp.id)),
        10_000,
      );
      expect(JSON.stringify(finWsMsg)).toContain(String(wp.id));
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(String(sApproved.id));

      finalCtx = await browser.newContext();
      const finPage = await finalCtx.newPage();
      await loginViaUi(finPage, { login: finalApprover.user.login, password: finalApprover.password });
      await finPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await expect(finPage.locator('body')).toContainText(wp.subject);

      await finPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`, {
        waitUntil: 'domcontentloaded',
      });
      await finPage.getByTestId('approval-approve-btn').click();

      await expect
        .poll(async () => String((await adminApi.getWorkPackage(wp.id)).status_id), {
          timeout: 10_000,
        })
        .toBe(String(sApproved.id));

      // Verify delegation attribution ("由 X 代 Y 批核") in immutable Journal & bilingual Approvals tab
      const journalsText = JSON.stringify(await adminApi.listJournals(wp.id));
      expect(/由 .+ 代 .+ 批核/.test(journalsText)).toBe(true);

      await switchLanguage(finPage, 'zh-HK');
      await finPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(finPage.getByTestId('wp-split-pane')).toContainText(/由 .+ 代 .+ 批核/);

      await switchLanguage(finPage, 'en');
      await finPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`, {
        waitUntil: 'domcontentloaded',
      });
      await assertNoMissingI18nKeys(finPage);
    } finally {
      if (wsFinal) await wsFinal.close().catch(() => undefined);
      if (wsDel) await wsDel.close().catch(() => undefined);
      if (finalCtx) await finalCtx.close().catch(() => undefined);
      if (delCtx) await delCtx.close().catch(() => undefined);
      if (subCtx) await subCtx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (delegationId !== null) await adminApi.deleteApprovalDelegation(delegationId).catch(() => undefined);
      if (sub) {
        await adminApi
          .upsertOrgMemberships([{ user_id: sub.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      if (gate) await adminApi.deleteWorkflowApprovalGate(gate.id).catch(() => undefined);
      if (wf) await adminApi.deleteWorkflow(wf.id).catch(() => undefined);
      for (const actor of [finalApprover, delX, projSupY, orgSup, sub]) {
        if (actor) {
          if (actor.membershipId !== undefined) {
            await adminApi.deleteProjectMembership(proj.id, actor.membershipId).catch(() => undefined);
          }
          if (actor.roleId !== undefined) await adminApi.deleteRole(actor.roleId).catch(() => undefined);
          await adminApi.deleteUser(actor.user.id).catch(() => undefined);
        }
      }
      if (sRejected) await adminApi.deleteStatus(sRejected.id).catch(() => undefined);
      if (sApproved) await adminApi.deleteStatus(sApproved.id).catch(() => undefined);
      if (sOpen) await adminApi.deleteStatus(sOpen.id).catch(() => undefined);
      if (typeObj) await adminApi.deleteType(typeObj.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // Scenario 3: Status Gate Rejection, Mandatory Reason Audit Journal & Resubmission
  // =========================================================================
  test('Scenario 3: Status Gate Rejection, Mandatory Reason Audit Journal & Resubmission to Approval @tier4 @F12 @F13 @F16 @F23', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('sc3');
    const proj = await createTestProject({ name: `GateRejSc3_${tag}` });

    let sub: WorkflowActor | null = null;
    let sup: WorkflowActor | null = null;
    let typeObj: WpTypeDto | null = null;
    let sOpen: WpStatusDto | null = null;
    let sApproved: WpStatusDto | null = null;
    let sRejected: WpStatusDto | null = null;
    const wfIds: IdParam[] = [];
    let gate: WorkflowApprovalGateDto | null = null;
    let wpId: IdParam | null = null;
    let subCtx: BrowserContext | null = null;
    let supCtx: BrowserContext | null = null;

    try {
      typeObj = await adminApi.createType({ name: `Sc3Type_${tag}` });
      sOpen = await adminApi.createStatus({ name: `Sc3Open_${tag}`, is_closed: false });
      sApproved = await adminApi.createStatus({ name: `Sc3Approved_${tag}`, is_closed: true });
      sRejected = await adminApi.createStatus({ name: `Sc3Rejected_${tag}`, is_closed: false });

      const perms = [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
        'approve_work_packages',
      ];
      sub = await createActor(adminApi, `s3sub_${tag}`, { projectId: proj.id, permissions: perms });
      sup = await createActor(adminApi, `s3sup_${tag}`, { projectId: proj.id, permissions: perms });
      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: sup.user.id },
      ]);

      for (const [fromSt, toSt] of [
        [sOpen.id, sApproved.id],
        [sRejected.id, sOpen.id],
      ] as const) {
        const wf = await adminApi.createWorkflow({
          type_id: typeObj.id,
          role_id: sub.roleId!,
          old_status_id: fromSt,
          new_status_id: toSt,
        });
        wfIds.push(wf.id);
      }

      gate = await adminApi.createWorkflowApprovalGate({
        type_id: typeObj.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: [{ step_order: 1, approver_type: 'submitter_supervisor' }],
      });

      const wp = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        subject: `Sc3AuditWP_${tag}`,
      });
      wpId = wp.id;

      await sub.client.updateWorkPackage(wp.id, { status_id: sApproved.id });

      supCtx = await browser.newContext();
      const supPage = await supCtx.newPage();
      await loginViaUi(supPage, { login: sup.user.login, password: sup.password });
      await supPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await expect(supPage.locator('[data-widget-identifier="pending_my_approval"]')).toContainText(
        wp.subject,
      );

      await supPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/approvals`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(supPage.getByTestId('approval-reject-btn')).toBeDisabled();
      const rejectReason = `Missing compliance checklist ${tag}`;
      await supPage.getByTestId('approval-reason-input').fill(rejectReason);
      await supPage.getByTestId('approval-reject-btn').click();

      await expect
        .poll(async () => String((await adminApi.getWorkPackage(wp.id)).status_id), {
          timeout: 10_000,
        })
        .toBe(String(sRejected.id));

      // Submitter inspects audit journal in UI, revises WP, resubmits for approval
      subCtx = await browser.newContext();
      const subPage = await subCtx.newPage();
      await loginViaUi(subPage, { login: sub.user.login, password: sub.password });
      await subPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(subPage.getByTestId('wp-split-pane')).toContainText(rejectReason);

      await sub.client.updateWorkPackage(wp.id, {
        status_id: sOpen.id,
        description: 'Attached compliance checklist',
      });
      await sub.client.updateWorkPackage(wp.id, { status_id: sApproved.id });

      await supPage.reload({ waitUntil: 'domcontentloaded' });
      await supPage.getByTestId('approval-approve-btn').click();

      await expect
        .poll(async () => String((await adminApi.getWorkPackage(wp.id)).status_id), {
          timeout: 10_000,
        })
        .toBe(String(sApproved.id));

      await Promise.all([
        supPage.waitForResponse(
          (res) => res.url().includes('/api/v1/approvals/pending') && res.ok(),
        ),
        supPage.goto('/my/page', { waitUntil: 'domcontentloaded' }),
      ]);
      const pendingWidget = supPage.locator('[data-widget-identifier="pending_my_approval"]');
      await expect(pendingWidget).toBeVisible();
      await expect(pendingWidget).toContainText(
        /You have no pending approvals\.|目前沒有待您審批的項目。/,
      );
      await expect(pendingWidget.getByText(wp.subject)).toHaveCount(0);
    } finally {
      if (subCtx) await subCtx.close().catch(() => undefined);
      if (supCtx) await supCtx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (gate) await adminApi.deleteWorkflowApprovalGate(gate.id).catch(() => undefined);
      for (const id of wfIds) await adminApi.deleteWorkflow(id).catch(() => undefined);
      if (sub) {
        await adminApi
          .upsertOrgMemberships([{ user_id: sub.user.id, supervisor_user_id: null }])
          .catch(() => undefined);
      }
      for (const actor of [sup, sub]) {
        if (actor) {
          if (actor.membershipId !== undefined) {
            await adminApi.deleteProjectMembership(proj.id, actor.membershipId).catch(() => undefined);
          }
          if (actor.roleId !== undefined) await adminApi.deleteRole(actor.roleId).catch(() => undefined);
          await adminApi.deleteUser(actor.user.id).catch(() => undefined);
        }
      }
      if (sRejected) await adminApi.deleteStatus(sRejected.id).catch(() => undefined);
      if (sApproved) await adminApi.deleteStatus(sApproved.id).catch(() => undefined);
      if (sOpen) await adminApi.deleteStatus(sOpen.id).catch(() => undefined);
      if (typeObj) await adminApi.deleteType(typeObj.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // Scenario 8: Multi-Active Scrum Sprints + Backlog Ordering + Burndown + Kanban Board Sync
  // =========================================================================
  test('Scenario 8: Multi-Active Scrum Sprints + Backlog Ordering + Burndown + Kanban Board Sync @tier4 @F12 @F14 @F18 @F19', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('sc8');
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'boards', 'backlogs'],
    });

    let po: WorkflowActor | null = null;
    let dev: WorkflowActor | null = null;
    let sOpen: WpStatusDto | null = null;
    let sClosed: WpStatusDto | null = null;
    let typeObj: WpTypeDto | null = null;
    const wfIds: IdParam[] = [];
    let sprintAId: IdParam | null = null;
    let sprintBId: IdParam | null = null;
    let boardId: IdParam | null = null;
    let queryId: IdParam | null = null;
    const wpIds: IdParam[] = [];
    let devCtx: BrowserContext | null = null;

    try {
      typeObj = await adminApi.createType({ name: `ScrumType_${tag}` });
      sOpen = await adminApi.createStatus({ name: `ScrumOpen_${tag}`, is_closed: false });
      sClosed = await adminApi.createStatus({ name: `ScrumDone_${tag}`, is_closed: true });

      const perms = [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
        'manage_boards',
        'manage_sprints',
        'view_queries',
        'save_queries',
        'manage_public_queries',
      ];
      po = await createActor(adminApi, `s8po_${tag}`, { projectId: proj.id, permissions: perms });
      dev = await createActor(adminApi, `s8dev_${tag}`, { projectId: proj.id, permissions: perms });

      for (const actor of [po, dev]) {
        const wf = await adminApi.createWorkflow({
          type_id: typeObj.id,
          role_id: actor.roleId!,
          old_status_id: sOpen.id,
          new_status_id: sClosed.id,
        });
        wfIds.push(wf.id);
      }

      const sprintA = await po.client.createSprint(proj.id, {
        name: `SprintAlpha_${tag}`,
        goal: 'Core API delivery',
        start_date: '2026-10-01',
        end_date: '2026-10-14',
      });
      sprintAId = sprintA.id;
      const sprintB = await po.client.createSprint(proj.id, {
        name: `SprintBeta_${tag}`,
        goal: 'UI polish',
        start_date: '2026-10-05',
        end_date: '2026-10-18',
      });
      sprintBId = sprintB.id;

      expect((await po.client.startSprint(sprintA.id)).status).toBe('active');
      expect((await po.client.startSprint(sprintB.id)).status).toBe('active');

      const wpA1 = await po.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        sprint_id: sprintA.id,
        story_points: 5,
        subject: `AlphaStory1_${tag}`,
      });
      const wpA2 = await po.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        sprint_id: sprintA.id,
        story_points: 8,
        subject: `AlphaStory2_${tag}`,
      });
      const wpB1 = await po.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        sprint_id: sprintB.id,
        story_points: 3,
        subject: `BetaStory1_${tag}`,
      });
      const bl1 = await po.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        sprint_id: null,
        subject: `BacklogFirst_${tag}`,
      });
      const bl2 = await po.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        sprint_id: null,
        subject: `BacklogSecond_${tag}`,
      });
      wpIds.push(wpA1.id, wpA2.id, wpB1.id, bl1.id, bl2.id);

      await po.client.updateBacklogOrder(proj.id, {
        work_package_id: bl2.id,
        ordered_ids: [bl2.id, bl1.id],
      });

      const board = await po.client.createBoard(proj.id, {
        name: `SprintStatusBoard_${tag}`,
        board_mode: 'status',
        columns: [
          { name: sOpen.name, match_value: sOpen.id },
          { name: sClosed.name, match_value: sClosed.id },
        ],
      });
      boardId = board.id;
      const bDetail = await po.client.getBoard(board.id);
      const closedStatusId = sClosed.id;
      const colDone = (bDetail.columns ?? []).find(
        (c) => String(c['match_value'] ?? '') === String(closedStatusId),
      );
      if (!colDone?.['id']) throw new Error('Expected Done column on status board');

      // Developer drags wpA1 to Done on Kanban board -> SprintAlpha burndown drops from 13 to 8
      devCtx = await browser.newContext();
      const devPage = await devCtx.newPage();
      await loginViaUi(devPage, { login: dev.user.login, password: dev.password });
      await devPage.goto(`/projects/${proj.identifier}/boards/${board.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(devPage.getByTestId('kanban-board')).toContainText(wpA1.subject);

      const card = devPage.getByTestId(`board-card-${wpA1.id}`);
      const targetCol = devPage.getByTestId(`board-column-${colDone['id']}`);
      const cardBox = await card.boundingBox();
      const colBox = await targetCol.boundingBox();
      if (!cardBox || !colBox) throw new Error('Expected valid Kanban card/column boxes');

      const [moveRes] = await Promise.all([
        devPage.waitForResponse(
          (r) =>
            (r.request().method() === 'POST' && r.url().includes(`/api/v1/boards/${board.id}/cards/move`)) ||
            (r.request().method() === 'PATCH' && r.url().includes(`/api/v1/work-packages/${wpA1.id}`)),
          { timeout: 10_000 },
        ),
        (async () => {
          await devPage.mouse.move(cardBox.x + cardBox.width / 2, cardBox.y + cardBox.height / 2);
          await devPage.mouse.down();
          await devPage.mouse.move(
            colBox.x + colBox.width / 2,
            colBox.y + Math.min(colBox.height / 2, 120),
            { steps: 12 },
          );
          await devPage.mouse.up();
        })(),
      ]);
      expect(moveRes.ok()).toBe(true);

      expect(String((await adminApi.getWorkPackage(wpA1.id)).status_id)).toBe(String(sClosed.id));

      const bdA = await po.client.getSprintBurndown(sprintA.id);
      const bdB = await po.client.getSprintBurndown(sprintB.id);
      const remA = extractBurndownPoints(bdA['remaining']);
      const remB = extractBurndownPoints(bdB['remaining']);
      expect(remA[remA.length - 1]).toBe(8);
      expect(remB[remB.length - 1]).toBe(3);

      await devPage.goto(`/projects/${proj.identifier}/backlogs`, { waitUntil: 'domcontentloaded' });
      await expect(devPage.getByTestId('sprint-burndown-chart')).toBeVisible();
      const blText = await devPage.getByTestId('product-backlog-list').innerText();
      expect(blText.indexOf(bl2.subject)).toBeLessThan(blText.indexOf(bl1.subject));

      const q = await po.client.createQuery({
        name: `SprintDoneQ_${tag}`,
        project_id: proj.id,
        is_public: true,
        filters: [{ field: 'status_id', operator: '=', values: [sClosed.id] }],
      });
      queryId = q.id;
      await devPage.goto(`/projects/${proj.identifier}/work-packages?query_id=${q.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(devPage.getByTestId('wp-tree-table')).toContainText(wpA1.subject);
    } finally {
      if (devCtx) await devCtx.close().catch(() => undefined);
      if (queryId !== null) await adminApi.deleteQuery(queryId).catch(() => undefined);
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      for (const id of wpIds) await adminApi.deleteWorkPackage(id).catch(() => undefined);
      if (sprintBId !== null) await adminApi.deleteSprint(sprintBId).catch(() => undefined);
      if (sprintAId !== null) await adminApi.deleteSprint(sprintAId).catch(() => undefined);
      for (const id of wfIds) await adminApi.deleteWorkflow(id).catch(() => undefined);
      for (const actor of [dev, po]) {
        if (actor) {
          if (actor.membershipId !== undefined) {
            await adminApi.deleteProjectMembership(proj.id, actor.membershipId).catch(() => undefined);
          }
          if (actor.roleId !== undefined) await adminApi.deleteRole(actor.roleId).catch(() => undefined);
          await adminApi.deleteUser(actor.user.id).catch(() => undefined);
        }
      }
      if (sClosed) await adminApi.deleteStatus(sClosed.id).catch(() => undefined);
      if (sOpen) await adminApi.deleteStatus(sOpen.id).catch(() => undefined);
      if (typeObj) await adminApi.deleteType(typeObj.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // Scenario 9: Resource Scheduling via Team Planner + Calendar + Time & Effective Hourly Cost Report
  // =========================================================================
  test('Scenario 9: Resource Scheduling via Team Planner + Calendar + Time & Effective Hourly Cost Report + CSV/XLSX Export @tier4 @F11 @F12 @F20 @F22 @F24', async ({
    adminApi,
    browser,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('sc9');
    const { dayA, dayB } = pickSameWeekPair();
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'calendar', 'team_planner', 'time_and_costs'],
    });
    const actId = await ensureActivityId(adminApi, proj.id, `EngAct_${tag}`);

    let mgr: WorkflowActor | null = null;
    let engA: WorkflowActor | null = null;
    let engB: WorkflowActor | null = null;
    let costTypeId: IdParam | null = null;
    let costRateId: IdParam | null = null;
    const rateIds: IdParam[] = [];
    const timeEntryIds: IdParam[] = [];
    const costEntryIds: IdParam[] = [];
    let mgrCtx: BrowserContext | null = null;
    let engCtx: BrowserContext | null = null;

    try {
      const mgrPerms = [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
        'assign_work_packages',
        'view_time_entries',
        'view_cost_entries',
        'view_hourly_rates',
        'edit_hourly_rates',
        'view_cost_rates',
      ];
      const engPerms = [
        'view_project',
        'view_work_packages',
        'log_time',
        'view_time_entries',
        'log_costs',
        'view_cost_entries',
      ];
      mgr = await createActor(adminApi, `s9mgr_${tag}`, { projectId: proj.id, permissions: mgrPerms });
      engA = await createActor(adminApi, `s9engA_${tag}`, { projectId: proj.id, permissions: engPerms });
      engB = await createActor(adminApi, `s9engB_${tag}`, { projectId: proj.id, permissions: engPerms });

      // Default rate $100, project override for engB $160
      const defRate = await adminApi.createHourlyRate({
        user_id: engB.user.id,
        rate: 100,
        valid_from: '2026-01-01',
      });
      if (defRate['id'] !== undefined) rateIds.push(defRate['id'] as IdParam);

      const projRate = await adminApi.createHourlyRate({
        user_id: engB.user.id,
        project_id: proj.id,
        rate: 160,
        valid_from: '2026-06-01',
      });
      if (projRate['id'] !== undefined) rateIds.push(projRate['id'] as IdParam);

      const ct = await adminApi.createCostType({
        name: `ServerNode_${tag}`,
        unit: 'node',
        unit_plural: 'nodes',
      });
      costTypeId = ct['id'] as IdParam;
      const cr = await adminApi.createCostRate(costTypeId, { rate: 50, valid_from: '2026-01-01' });
      costRateId = (cr['id'] as IdParam | undefined) ?? null;

      const wp = await createTestWp({
        project_id: proj.id,
        assigned_to_id: engA.user.id,
        start_date: dayA,
        due_date: dayA,
        subject: `PlannerTask_${tag}`,
      });

      // Manager drags task from engA to engB on dayB in Team Planner UI, then verifies Calendar
      mgrCtx = await browser.newContext();
      const mgrPage = await mgrCtx.newPage();
      await loginViaUi(mgrPage, { login: mgr.user.login, password: mgr.password });
      await mgrPage.goto(`/projects/${proj.identifier}/team-planner`, {
        waitUntil: 'domcontentloaded',
      });

      const src = mgrPage.getByTestId(`team-planner-card-${wp.id}`);
      const dst = mgrPage.getByTestId(`team-planner-cell-${engB.user.id}-${dayB}`);
      await expect(src).toBeVisible();
      await expect(dst).toBeVisible();
      const [plannerPatchRes] = await Promise.all([
        mgrPage.waitForResponse(
          (r) => r.request().method() === 'PATCH' && r.url().includes(`/api/v1/work-packages/${wp.id}`),
          { timeout: 10_000 },
        ),
        src.dragTo(dst),
      ]);
      expect(plannerPatchRes.ok()).toBe(true);

      expect(String((await adminApi.getWorkPackage(wp.id)).assigned_to_id)).toBe(String(engB.user.id));

      await mgrPage.goto(`/projects/${proj.identifier}/calendar`, { waitUntil: 'domcontentloaded' });
      await expect(mgrPage.getByTestId('calendar-view')).toContainText(wp.subject);

      // engB logs 2.5h via Time & Costs UI form + 3 cost units via API (total: 2.5*160 + 3*50 = 400 + 150 = 550)
      engCtx = await browser.newContext();
      const engPage = await engCtx.newPage();
      await loginViaUi(engPage, { login: engB.user.login, password: engB.password });
      await engPage.goto(`/projects/${proj.identifier}/time-costs`, { waitUntil: 'domcontentloaded' });

      const form = engPage.getByTestId('time-entry-form');
      await form.locator('[data-testid="time-entry-hours-input"], input[type="number"]').first().fill('2.5');
      const dateInput = form.locator('input[name="teSpentOn"], input[name="spent_on"], input[type="date"]').first();
      if (await dateInput.isVisible().catch(() => false)) {
        await dateInput.fill('2026-12-01');
      }
      const wpSelect = form.locator('p-select[name="teWpId"], select[name="work_package_id"]').first();
      if (await wpSelect.isVisible().catch(() => false)) {
        await selectPrimeOrNativeOption(engPage, 'p-select[name="teWpId"], select[name="work_package_id"]', wp.subject);
      }
      const actSelect = form.locator('p-select[name="teActivityId"], select[name="activity_id"]').first();
      if (await actSelect.isVisible().catch(() => false)) {
        const tagN = await actSelect.evaluate((el) => el.tagName.toLowerCase());
        if (tagN === 'select') {
          await actSelect.selectOption(String(actId));
        } else {
          await actSelect.click();
          await engPage.locator('[role="option"], .p-select-option').first().click();
        }
      }
      await form
        .locator('input[name="teComments"], input[name="comments"], input[type="text"]')
        .first()
        .fill(`Sc9Time_${tag}`);

      const [teRes] = await Promise.all([
        engPage.waitForResponse(
          (r) => r.request().method() === 'POST' && r.url().includes('/api/v1/time-entries'),
          { timeout: 10_000 },
        ),
        form.locator('[data-testid="time-entry-submit-btn"], button[type="submit"]').first().click(),
      ]);
      expect(teRes.ok()).toBe(true);
      const teBody = (await teRes.json()) as { id?: IdParam };
      if (teBody.id !== undefined) timeEntryIds.push(teBody.id);

      const ce = await engB.client.createCostEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        cost_type_id: costTypeId,
        units: 3,
        spent_on: '2026-12-01',
        comments: `Sc9Cost_${tag}`,
      });
      costEntryIds.push(ce.id);

      // Manager verifies report & CSV/XLSX export parity
      const report = await mgr.client.getTimeCostsReport({ project_id: proj.id });
      expect(JSON.stringify(report)).toContain('550');

      const [csvBin, xlsxBin] = await Promise.all([
        mgr.client.exportTimeCosts({ format: 'csv', project_id: proj.id }),
        mgr.client.exportTimeCosts({ format: 'xlsx', project_id: proj.id }),
      ]);
      const csv = parseCsvBuffer(csvBin.buffer);
      const xlsx = parseXlsxBuffer(xlsxBin.buffer);
      expect(csv.rowCount).toBe(xlsx.firstSheet.rowCount);
      expect(JSON.stringify(csv.rows)).toContain('400');
      expect(JSON.stringify(xlsx.firstSheet.rows)).toContain('150');
    } finally {
      if (engCtx) await engCtx.close().catch(() => undefined);
      if (mgrCtx) await mgrCtx.close().catch(() => undefined);
      for (const id of costEntryIds) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-entries/${id}`).catch(() => undefined);
      }
      for (const id of timeEntryIds) await adminApi.deleteTimeEntry(id).catch(() => undefined);
      for (const id of rateIds) {
        await adminApi.rawRequest('DELETE', `/api/v1/hourly-rates/${id}`).catch(() => undefined);
      }
      if (costRateId !== null && costTypeId !== null) {
        await adminApi.deleteCostRate(costTypeId, costRateId).catch(() => undefined);
      }
      if (costTypeId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-types/${costTypeId}`).catch(() => undefined);
      }
      for (const actor of [engB, engA, mgr]) {
        if (actor) {
          if (actor.membershipId !== undefined) {
            await adminApi.deleteProjectMembership(proj.id, actor.membershipId).catch(() => undefined);
          }
          if (actor.roleId !== undefined) await adminApi.deleteRole(actor.roleId).catch(() => undefined);
          await adminApi.deleteUser(actor.user.id).catch(() => undefined);
        }
      }
    }
  });

  // =========================================================================
  // Scenario 10: Knowledge Base Wiki (#1234 Links, Revisions, Diff, Attachments) + Internal Comments
  // =========================================================================
  test('Scenario 10: Knowledge Base Wiki (#1234 links, revisions, diff, attachments) + Internal Comments RBAC @tier4 @F12 @F13 @F21', async ({
    adminApi,
    browser,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('sc10');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `WikiLinkedWP_${tag}` });

    let author: WorkflowActor | null = null;
    let viewer: WorkflowActor | null = null;
    const wikiIds: IdParam[] = [];
    let authorCtx: BrowserContext | null = null;
    let viewerCtx: BrowserContext | null = null;

    try {
      author = await createActor(adminApi, `s10auth_${tag}`, {
        projectId: proj.id,
        permissions: [
          'view_project',
          'view_work_packages',
          'add_work_package_notes',
          'view_internal_comments',
          'add_internal_comments',
          'view_wiki_pages',
          'edit_wiki_pages',
          'add_attachments',
        ],
      });
      viewer = await createActor(adminApi, `s10view_${tag}`, {
        projectId: proj.id,
        permissions: ['view_project', 'view_work_packages', 'view_wiki_pages'],
      });

      await author.client.createJournal(wp.id, {
        notes: `InternalRootCause_${tag}`,
        is_internal: true,
      });
      await author.client.createJournal(wp.id, {
        notes: `PublicSummary_${tag}`,
        is_internal: false,
      });

      const rootPage = await author.client.createWikiPage(proj.id, {
        title: `KbIndex_${tag}`,
        slug: `kb-index-${tag}`,
        content: 'Index page',
      });
      wikiIds.push(rootPage.id);

      const oldSlug = `runbook-v1-${tag}`;
      const newSlug = `runbook-v2-${tag}`;
      const childPage = await author.client.createWikiPage(proj.id, {
        title: `Runbook_${tag}`,
        slug: oldSlug,
        parent_id: rootPage.id,
        content: `Initial draft line`,
      });
      wikiIds.push(childPage.id);

      const attPayload = Buffer.from(`Runbook attachment ${tag}\n`, 'utf8');
      const att = await author.client.uploadWikiAttachment(childPage.id, {
        filename: `runbook-${tag}.txt`,
        content: attPayload,
        contentType: 'text/plain',
      });
      const dl = await author.client.downloadAttachment(att.id);
      expect(sha256Buffer(dl.buffer)).toBe(sha256Buffer(attPayload));

      // Author edits Wiki via UI GFM editor adding #wp.id reference, table, checklist, and saves
      authorCtx = await browser.newContext();
      const authorPage = await authorCtx.newPage();
      await loginViaUi(authorPage, { login: author.user.login, password: author.password });
      await authorPage.goto(`/projects/${proj.identifier}/wiki/${oldSlug}`, {
        waitUntil: 'domcontentloaded',
      });

      const editBtn = authorPage.getByRole('button', { name: /Edit|編輯/i }).first();
      const editor = authorPage.getByTestId('wiki-editor');
      await expect(editBtn.or(editor).first()).toBeVisible();
      if (await editBtn.isVisible().catch(() => false)) {
        await editBtn.click();
      }
      await expect(editor).toBeVisible();

      const newContent = [
        `# RunbookUpdated_${tag}`,
        '',
        `Linked incident: #${wp.id}`,
        '',
        '- [x] Verified SHA-256 attachment',
        '',
        '| Service | Status |',
        '| --- | --- |',
        '| Core | Healthy |',
      ].join('\n');

      const tagName = await editor.evaluate((el) => el.tagName.toLowerCase());
      if (tagName === 'textarea' || tagName === 'input') {
        await editor.fill(newContent);
      } else {
        await editor.locator('textarea').first().fill(newContent);
      }

      const saveBtn = authorPage.getByRole('button', { name: /Save|Submit|儲存/i }).first();
      await Promise.all([
        authorPage.waitForResponse(
          (r) => r.request().method() === 'PATCH' && r.url().includes(`/api/v1/wiki-pages/${childPage.id}`),
          { timeout: 10_000 },
        ),
        saveBtn.click(),
      ]);

      // Rename slug via API -> verify redirect & revision diff
      await author.client.updateWikiPage(childPage.id, { slug: newSlug });
      await authorPage.goto(`/projects/${proj.identifier}/wiki/${oldSlug}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authorPage.locator('body')).toContainText(`RunbookUpdated_${tag}`);
      await expect(authorPage.locator('body')).toContainText(`runbook-${tag}.txt`);

      const historyBtn = authorPage
        .getByRole('button', { name: /History|Revisions|歷史|修訂/i })
        .or(authorPage.getByRole('link', { name: /History|Revisions|歷史|修訂/i }))
        .first();
      await historyBtn.click();
      await expect(authorPage.getByTestId('wiki-diff-view')).toContainText('Initial draft line');
      await expect(authorPage.getByTestId('wiki-diff-view')).toContainText(`RunbookUpdated_${tag}`);

      // Follow #wp.id link from rendered Wiki page to WP detail -> author sees internal comment
      await authorPage.goto(`/projects/${proj.identifier}/wiki/${newSlug}`, {
        waitUntil: 'domcontentloaded',
      });
      await authorPage
        .locator(`a[href*="/work-packages/"][href*="${wp.id}"], a:has-text("#${wp.id}")`)
        .first()
        .click();
      await expect(authorPage.locator('body')).toContainText(wp.subject);
      await authorPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authorPage.getByTestId('wp-split-pane')).toContainText(`InternalRootCause_${tag}`);
      await expect(authorPage.getByTestId('wp-split-pane')).toContainText(`PublicSummary_${tag}`);

      // External viewer without view_internal_comments sees public comment ONLY
      viewerCtx = await browser.newContext();
      const viewerPage = await viewerCtx.newPage();
      await loginViaUi(viewerPage, { login: viewer.user.login, password: viewer.password });
      await viewerPage.goto(`/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(viewerPage.getByTestId('wp-split-pane')).toContainText(`PublicSummary_${tag}`);
      await expect(viewerPage.getByTestId('wp-split-pane')).not.toContainText(`InternalRootCause_${tag}`);
    } finally {
      if (viewerCtx) await viewerCtx.close().catch(() => undefined);
      if (authorCtx) await authorCtx.close().catch(() => undefined);
      for (let i = wikiIds.length - 1; i >= 0; i -= 1) {
        const id = wikiIds[i];
        if (id !== undefined) await adminApi.deleteWikiPage(id).catch(() => undefined);
      }
      for (const actor of [viewer, author]) {
        if (actor) {
          if (actor.membershipId !== undefined) {
            await adminApi.deleteProjectMembership(proj.id, actor.membershipId).catch(() => undefined);
          }
          if (actor.roleId !== undefined) await adminApi.deleteRole(actor.roleId).catch(() => undefined);
          await adminApi.deleteUser(actor.user.id).catch(() => undefined);
        }
      }
    }
  });

  // =========================================================================
  // Scenario 12: Multi-Tenant org_id Isolation + PAT Automation + 2FA Enforcement
  // =========================================================================
  test('Scenario 12: Multi-Tenant org_id Isolation + PAT Automation + 2FA Enforcement @tier4 @F02 @F06 @F11 @F13', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('sc12');
    const org2Slug = uniqueIdentifier('sc12org2');
    const org2Login = `sc12_o2_${tag}`;
    const pg = new PgHelper(getDatabaseUrl());

    let org2Id: number | null = null;
    let org1ProjId: IdParam | null = null;
    let org1User: WorkflowActor | null = null;
    let org1WpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      const org1Proj = await createTestProject({
        name: `Tenant1Priv_${tag}`,
        public: false,
        modules: ['work_package_tracking'],
      });
      org1ProjId = org1Proj.id;
      org1User = await createActor(adminApi, `s12u1_${tag}`, {
        projectId: org1Proj.id,
        permissions: [
          'view_project',
          'view_work_packages',
          'add_work_packages',
          'add_attachments',
          'add_work_package_notes',
        ],
      });

      // Enroll TOTP 2FA for Org 1 user and verify missing-code login fails
      const setup = await org1User.client.setupTotp();
      const secret = setup.secret_base32 || setup.secret;
      await org1User.client.verifyTotp({ code: generateTotpCode(secret) });

      const unauthProbe = new OpenHelmApiClient();
      const noTotpAttempt = await unauthProbe.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login: org1User.user.login, password: org1User.password },
      });
      if (noTotpAttempt.status === 200 && noTotpAttempt.json) {
        expect((noTotpAttempt.json as JsonObject).totp_required).toBe(true);
        expect((await unauthProbe.rawRequest('GET', '/api/v1/auth/me')).status).toBe(401);
      } else {
        expect([401, 403]).toContain(noTotpAttempt.status);
      }

      // Create read vs api PATs
      const readPat = await createPatViaApi(org1User.client, { name: `r-${tag}`, scopes: ['read'] });
      const apiPat = await createPatViaApi(org1User.client, { name: `rw-${tag}`, scopes: ['api'] });

      const readClient = new OpenHelmApiClient({ defaultHeaders: patAuthHeaders(readPat.token) });
      const apiClient = new OpenHelmApiClient({ defaultHeaders: patAuthHeaders(apiPat.token) });

      expect(
        (
          await readClient.rawRequest('POST', '/api/v1/work-packages', {
            body: { project_id: org1Proj.id, subject: `ReadBlocked_${tag}` },
          })
        ).status,
      ).toBe(403);

      const wp = await apiClient.createWorkPackage({
        project_id: org1Proj.id,
        subject: `Tenant1PatWP_${tag}`,
      });
      org1WpId = wp.id;

      const attBuf = Buffer.from(`Tenant 1 confidential spec ${tag}`, 'utf8');
      const att = await apiClient.uploadAttachment(wp.id, {
        filename: `t1-${tag}.txt`,
        content: attBuf,
        contentType: 'text/plain',
      });
      const dl = await readClient.downloadAttachment(att.id);
      expect(sha256Buffer(dl.buffer)).toBe(sha256Buffer(attBuf));

      // UI login with TOTP 2FA verifies WP visibility
      const stepWaitMs = 30_000 - (Date.now() % 30_000) + 500;
      await new Promise((resolve) => setTimeout(resolve, Math.min(stepWaitMs, 31_000)));
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, {
        login: org1User.user.login,
        password: org1User.password,
        totpSecret: secret,
      });
      await page.goto(`/projects/${org1Proj.identifier}/work-packages/details/${wp.id}/files`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(page.getByTestId('wp-split-pane')).toContainText(`t1-${tag}.txt`);

      // Provision isolated Org 2 tenant + Org 2 project/admin in PG
      await pg.connect();
      const orgRes = await pg.query<{ id: string }>(
        `INSERT INTO organizations (slug, name, is_default) VALUES ($1, $2, FALSE) RETURNING id::text AS id`,
        [org2Slug, `Tenant 2 ${tag}`],
      );
      org2Id = Number(orgRes.rows[0]?.id);
      expect(org2Id).toBeGreaterThan(1);

      const u2Res = await pg.query<{ id: string }>(
        `INSERT INTO users (org_id, login, firstname, lastname, mail, admin, status, language)
         VALUES ($1, $2, 'Tenant2', 'Admin', $3, TRUE, 'active', 'en') RETURNING id::text AS id`,
        [org2Id, org2Login, `${org2Login}@openhelm.local`],
      );
      const org2UserId = Number(u2Res.rows[0]?.id);
      await pg.query(
        `INSERT INTO user_credentials (org_id, user_id, algorithm, password_hash)
         VALUES ($1, $2, 'bcrypt', $3)`,
        [org2Id, org2UserId, BCRYPT_HASH_LEGACY_PW],
      );

      const org2Client = new OpenHelmApiClient();
      const org2LoginRes = await org2Client.rawRequest('POST', '/api/v1/auth/login', {
        skipAuth: true,
        body: { login: org2Login, password: 'LegacyBcrypt123!', org_slug: org2Slug },
      });
      expect(org2LoginRes.status, org2LoginRes.bodyText).toBe(200);
      const body = org2LoginRes.json as JsonObject | null;
      const tok =
        (typeof body?.access_token === 'string' && body.access_token) ||
        (typeof body?.token === 'string' && body.token) ||
        null;
      expect(tok).toBeTruthy();
      if (tok) org2Client.setBearerToken(tok);

      // Org 2 cannot read Org 1 project, WP, or attachment — even with spoofed X-Org-Id: 1
      for (const reqPath of [
        `/api/v1/projects/${org1Proj.id}`,
        `/api/v1/work-packages/${wp.id}`,
        `/api/v1/attachments/${att.id}/download`,
      ]) {
        const crossRes = await org2Client.rawRequest('GET', reqPath, {
          headers: { 'X-Org-Id': '1', 'X-Organization-Id': '1' },
        });
        expect([403, 404]).toContain(crossRes.status);
      }

      // Spoofing X-Org-Id: org2Id from Org 1 PAT never leaks or alters tenant scope
      const spoofFromOrg1 = await apiClient.rawRequest('GET', `/api/v1/projects`, {
        headers: { 'X-Org-Id': String(org2Id), 'X-Organization-Id': String(org2Id) },
      });
      expect(spoofFromOrg1.status, spoofFromOrg1.bodyText).toBe(200);
      const items = unwrapList<JsonObject>(spoofFromOrg1.json as { items?: JsonObject[] });
      expect(items.some((item) => String(item['id']) === String(org1Proj.id))).toBe(true);
      for (const item of items) {
        if (item['org_id'] !== undefined) {
          expect(Number(item['org_id'])).toBe(1);
        }
      }
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (org2Id !== null) {
        await pg.query('DELETE FROM organizations WHERE id = $1', [org2Id]).catch(() => undefined);
      }
      await pg.close().catch(() => undefined);
      if (org1WpId !== null) await adminApi.deleteWorkPackage(org1WpId).catch(() => undefined);
      if (org1User) {
        if (org1User.membershipId !== undefined && org1ProjId !== null) {
          await adminApi.deleteProjectMembership(org1ProjId, org1User.membershipId).catch(() => undefined);
        }
        if (org1User.roleId !== undefined) await adminApi.deleteRole(org1User.roleId).catch(() => undefined);
        await adminApi.deleteUser(org1User.user.id).catch(() => undefined);
      }
    }
  });
});
