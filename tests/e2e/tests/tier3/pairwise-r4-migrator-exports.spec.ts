import { type ChildProcess, spawn } from 'node:child_process';
import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as net from 'node:net';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { BrowserContext, Page } from '@playwright/test';
import {
  type AdminUserDto,
  type IdParam,
  type JsonObject,
  OpenHelmApiClient,
  type RoleDto,
  type WorkflowApprovalGateDto,
  type WorkflowDto,
  type WpStatusDto,
  type WpTypeDto,
  unwrapList,
} from '../../helpers/api';
import { loginViaApi, loginViaUi } from '../../helpers/auth';
import {
  inspectPdfBuffer,
  parseCsvBuffer,
  parseXlsxBuffer,
  pdfContainsText,
} from '../../helpers/exports';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';
import { PgHelper, runOpenHelmMigrate, sha256File } from '../../helpers/migrator';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT = process.env.OPENHELM_WORKSPACE_ROOT ?? path.resolve(HERE, '../../../..');

function getLegacyDatabaseUrl(): string {
  return (
    process.env.LEGACY_DATABASE_URL ||
    'postgres://openproject:openproject_dev_pw@localhost:5433/openproject_legacy'
  );
}

function getTargetPgBaseUrl(): string {
  return (
    process.env.OPENHELM_DATABASE_URL ||
    process.env.DATABASE_URL ||
    'postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm'
  );
}

function replacePgDbName(connStr: string, dbName: string): string {
  const url = new URL(connStr);
  url.pathname = `/${dbName}`;
  return url.toString();
}

async function allocateFreePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      if (!addr || typeof addr === 'string') {
        srv.close(() => reject(new Error('Failed to resolve free TCP port')));
        return;
      }
      const { port } = addr;
      srv.close((err) => {
        if (err) reject(err);
        else resolve(port);
      });
    });
  });
}

function resolveOpenHelmServerBin(): string {
  const envBin = (process.env.OPENHELM_SERVER_BIN ?? '').trim();
  if (envBin && fs.existsSync(envBin)) return envBin;
  const debugBin = path.join(WORKSPACE_ROOT, 'target/debug/openhelm-server');
  if (fs.existsSync(debugBin)) return debugBin;
  const releaseBin = path.join(WORKSPACE_ROOT, 'target/release/openhelm-server');
  if (fs.existsSync(releaseBin)) return releaseBin;
  throw new Error('openhelm-server binary not found in OPENHELM_SERVER_BIN or target/{debug,release}');
}

async function withWorkingDaysLock<T>(fn: () => Promise<T>): Promise<T> {
  const lockDir = path.join(os.tmpdir(), 'openhelm_e2e_working_days.lock');
  const deadline = Date.now() + 60_000;
  let acquired = false;
  while (!acquired) {
    try {
      fs.mkdirSync(lockDir);
      acquired = true;
    } catch (err) {
      const code = (err as NodeJS.ErrnoException).code;
      if (code !== 'EEXIST') throw err;
      try {
        const stat = fs.statSync(lockDir);
        if (Date.now() - stat.mtimeMs > 120_000) {
          fs.rmSync(lockDir, { recursive: true, force: true });
          continue;
        }
      } catch {
        continue;
      }
      if (Date.now() >= deadline) {
        throw new Error(`Timed out waiting for working_days lock: ${lockDir}`);
      }
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
  }
  try {
    return await fn();
  } finally {
    fs.rmSync(lockDir, { recursive: true, force: true });
  }
}

async function createScopedMember(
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
  const suffix = `${prefix}_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`;
  const password = 'R4MemberPass123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: prefix,
    last_name: 'Member',
    display_name: `${prefix} ${suffix}`,
    admin: false,
    active: true,
  });
  const role: RoleDto = await adminApi.createRole({
    name: `R4Role_${suffix}`,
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
  const out: number[] = [];
  for (const item of series) {
    if (typeof item === 'number' && !Number.isNaN(item)) {
      out.push(item);
    } else if (item && typeof item === 'object' && !Array.isArray(item)) {
      const rec = item as Record<string, unknown>;
      for (const k of ['remaining', 'points', 'story_points', 'value', 'y', 'actual']) {
        const v = rec[k];
        if (typeof v === 'number' && !Number.isNaN(v)) {
          out.push(v);
          break;
        }
      }
    }
  }
  return out;
}

function localIsoDateOffset(base: Date, offsetDays: number): string {
  const d = new Date(base.getFullYear(), base.getMonth(), base.getDate() + offsetDays);
  return `${String(d.getFullYear()).padStart(4, '0')}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

function currentWeekMondayOffset(base: Date): number {
  const isoWd = base.getDay() === 0 ? 7 : base.getDay();
  return -(isoWd - 1);
}

function pickSameWeekPair(base: Date = new Date()): {
  dayA: string;
  dayB: string;
  weekDays: string[];
} {
  const mondayOffset = currentWeekMondayOffset(base);
  const weekDays = Array.from({ length: 7 }, (_, i) => localIsoDateOffset(base, mondayOffset + i));
  return {
    dayA: weekDays[0]!,
    dayB: weekDays[1]!,
    weekDays,
  };
}

async function dragAndWaitPatch(
  page: Page,
  wpId: IdParam,
  srcSelector: string,
  dstSelector: string,
): Promise<void> {
  const src = page.locator(srcSelector).first();
  const dst = page.locator(dstSelector).first();
  await expect(src).toBeVisible();
  await expect(dst).toBeVisible();
  const patchPromise = page.waitForResponse(
    (res) =>
      res.request().method() === 'PATCH' &&
      res.url().includes(`/api/v1/work-packages/${encodeURIComponent(String(wpId))}`),
    { timeout: 10_000 },
  );
  await src.dragTo(dst);
  const res = await patchPromise;
  expect(res.ok()).toBe(true);
}

test.describe('Tier 3 Pairwise: R4 Modules, Report Exports & openhelm-migrate', () => {
  // =========================================================================
  // 14. Gantt Auto-Schedule + precedes Lag + Non-Working Days Holiday + Parent Rollup
  // =========================================================================
  test('14. Gantt auto-schedule propagates precedes lag across non-working holiday and rolls up parent dates @tier3 @F12 @F17 @F20', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw14');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });

    await withWorkingDaysLock(async () => {
      const origWorkingDays = await adminApi.getWorkingDays();
      const baselineDays = [1, 2, 3, 4, 5];
      const changed =
        origWorkingDays.working_days.length !== baselineDays.length ||
        baselineDays.some((d, idx) => origWorkingDays.working_days[idx] !== d);
      if (changed) {
        await adminApi.updateWorkingDays({ working_days: baselineDays });
      }

      // 2093-07-08 is Wednesday; 2093-07-06 is Monday, 2093-07-07 is Tuesday
      const holidayDate = '2093-07-08';
      let createdHolidayId: IdParam | null = null;
      const existingHolidays = await adminApi.listNonWorkingDays();
      if (!existingHolidays.some((d) => d.date.startsWith(holidayDate))) {
        const hol = await adminApi.createNonWorkingDay({
          name: `Pw14Hol_${tag}`,
          date: holidayDate,
        });
        createdHolidayId = hol.id;
      }

      try {
        const parent = await createTestWp({
          project_id: proj.id,
          subject: `RollupParent_${tag}`,
          schedule_manually: false,
        });
        const pred = await createTestWp({
          project_id: proj.id,
          parent_id: parent.id,
          subject: `Pred_${tag}`,
          start_date: '2093-07-06',
          due_date: '2093-07-06',
          schedule_manually: true,
        });
        const succ = await createTestWp({
          project_id: proj.id,
          parent_id: parent.id,
          subject: `Succ_${tag}`,
          start_date: '2093-07-07',
          due_date: '2093-07-07',
          schedule_manually: false,
        });

        await adminApi.createRelation(pred.id, {
          to_id: succ.id,
          relation_type: 'precedes',
          lag: 1,
        });

        // Move predecessor due_date to 2093-07-07 -> with lag=1 and 2093-07-08 holiday,
        // successor must skip 2093-07-08 and land on >= 2093-07-09 (and not weekend)
        await adminApi.updateWorkPackage(pred.id, {
          start_date: '2093-07-06',
          due_date: '2093-07-07',
        });

        const succAfter = await adminApi.getWorkPackage(succ.id);
        expect(succAfter.start_date).toBeTruthy();
        expect(String(succAfter.start_date) >= '2093-07-09').toBe(true);
        expect(String(succAfter.start_date)).not.toBe(holidayDate);

        const parentAfter = await adminApi.getWorkPackage(parent.id);
        expect(parentAfter.start_date).toBe('2093-07-06');
        expect(parentAfter.due_date).toBe(succAfter.due_date);

        await authPage.goto(`/projects/${proj.identifier}/gantt`, { waitUntil: 'domcontentloaded' });
        const chart = authPage.getByTestId('gantt-chart');
        await expect(chart).toBeVisible();
        await expect(chart).toContainText(parent.subject);
        await expect(chart).toContainText(succ.subject);
      } finally {
        if (createdHolidayId !== null) {
          await adminApi.deleteNonWorkingDay(createdHolidayId).catch(() => undefined);
        }
        if (changed) {
          await adminApi.updateWorkingDays({ working_days: origWorkingDays.working_days }).catch(() => undefined);
        }
      }
    });
  });

  // =========================================================================
  // 15. Gantt Historical Baseline (queries.timestamps) + Journal validity_period + Gantt PDF
  // =========================================================================
  test('15. Gantt historical Baseline (queries.timestamps & journal validity_period) + Gantt PDF export @tier3 @F13 @F17 @F24', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw15');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const wp = await createTestWp({
      project_id: proj.id,
      subject: `BaselinePdfWP_${tag}`,
      start_date: '2026-11-02',
      due_date: '2026-11-04',
    });

    await new Promise((resolve) => setTimeout(resolve, 1_100));
    const journals1 = await adminApi.listJournals(wp.id);
    const createdAt = journals1[journals1.length - 1]?.created_at;
    const baselineIso =
      typeof createdAt === 'string' && !Number.isNaN(Date.parse(createdAt))
        ? new Date(Date.parse(createdAt) + 250).toISOString()
        : new Date().toISOString();

    await new Promise((resolve) => setTimeout(resolve, 1_100));
    await adminApi.updateWorkPackage(wp.id, {
      start_date: '2026-11-09',
      due_date: '2026-11-13',
    });

    const rawBaseline = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      timestamps: `oneWeekAgo@00:00,${baselineIso}`,
    });
    const rawStr = JSON.stringify(rawBaseline);
    expect(rawStr).toContain('2026-11-02');
    expect(rawStr).toContain('2026-11-04');
    expect(rawStr).toContain('2026-11-09');
    expect(rawStr).toContain('2026-11-13');

    const journals2 = await adminApi.listJournals(wp.id);
    expect(journals2.length).toBeGreaterThanOrEqual(2);

    await authPage.goto(`/projects/${proj.identifier}/gantt`, { waitUntil: 'domcontentloaded' });
    await expect(authPage.getByTestId('gantt-chart')).toBeVisible();
    await authPage.getByTestId('gantt-baseline-toggle').click();
    await assertNoMissingI18nKeys(authPage);

    const pdfBin = await adminApi.exportGanttPdf({
      format: 'pdf',
      project_id: proj.id,
      mode: 'week',
    });
    expect(pdfBin.status).toBe(200);
    const pdf = inspectPdfBuffer(pdfBin.buffer, { expectedTexts: [wp.subject] });
    expect(pdf.isValidPdf).toBe(true);
    expect(pdfContainsText(pdf, wp.subject)).toBe(true);
    expect(pdf.missingExpectedTexts).toEqual([]);
  });

  // =========================================================================
  // 16. Gantt PDF Export (zh-HK CJK text via inspectPdfBuffer + week/month zoom) + lang-toggle
  // =========================================================================
  test('16. Gantt PDF Export embeds zh-HK CJK font subset across week/month zoom modes + lang-toggle @tier3 @F03 @F17 @F24', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw16');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const cjkSubject = `香港金融核心系統排期_${tag}`;
    await createTestWp({
      project_id: proj.id,
      subject: cjkSubject,
      start_date: '2026-12-01',
      due_date: '2026-12-18',
    });

    await authPage.goto(`/projects/${proj.identifier}/gantt`, { waitUntil: 'domcontentloaded' });
    await expect(authPage.getByTestId('gantt-chart')).toBeVisible();
    await switchLanguage(authPage, 'zh-HK');
    await assertNoMissingI18nKeys(authPage);

    await authPage.getByTestId('gantt-zoom-week').click();
    const [weekExportRes] = await Promise.all([
      authPage.waitForResponse(
        (r) => r.request().method() === 'GET' && r.url().includes('/api/v1/exports/gantt'),
        { timeout: 15_000 },
      ),
      authPage.getByTestId('gantt-export-pdf-btn').click(),
    ]);
    expect(weekExportRes.ok()).toBe(true);
    const weekBuf = await weekExportRes.body();
    const weekPdf = inspectPdfBuffer(weekBuf, { expectedTexts: [cjkSubject] });
    expect(weekPdf.isValidPdf).toBe(true);
    expect(weekPdf.hasCjkFont).toBe(true);
    expect(weekPdf.hasToUnicodeCmap).toBe(true);
    expect(pdfContainsText(weekPdf, cjkSubject)).toBe(true);

    await authPage.getByTestId('gantt-zoom-month').click();
    const monthBin = await adminApi.exportGanttPdf({
      format: 'pdf',
      project_id: proj.id,
      mode: 'month',
    });
    expect(monthBin.status).toBe(200);
    const monthPdf = inspectPdfBuffer(monthBin.buffer, { expectedTexts: [cjkSubject] });
    expect(monthPdf.isValidPdf).toBe(true);
    expect(monthPdf.hasCjkFont).toBe(true);
    expect(pdfContainsText(monthPdf, cjkSubject)).toBe(true);

    await switchLanguage(authPage, 'en');
  });

  // =========================================================================
  // 17. Kanban Board (status mode) + Status Gate Initiation + My Page Pending Approval
  // =========================================================================
  test('17. Kanban status board initiates Status Gate approval without bypassing lock and surfaces on My Page @tier3 @F16 @F18 @F23', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw17');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'boards'] });

    let sub: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    let sup: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    let typeObj: WpTypeDto | null = null;
    let sOpen: WpStatusDto | null = null;
    let sApproved: WpStatusDto | null = null;
    let sRejected: WpStatusDto | null = null;
    let wf: WorkflowDto | null = null;
    let gate: WorkflowApprovalGateDto | null = null;
    let boardId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let ctx: BrowserContext | null = null;

    try {
      typeObj = await adminApi.createType({ name: `KbGateType_${tag}` });
      sOpen = await adminApi.createStatus({ name: `KbOpen_${tag}`, is_closed: false });
      sApproved = await adminApi.createStatus({ name: `KbApproved_${tag}`, is_closed: true });
      sRejected = await adminApi.createStatus({ name: `KbRejected_${tag}`, is_closed: false });

      sub = await createScopedMember(adminApi, proj.id, `ksub_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
        'manage_boards',
      ]);
      sup = await createScopedMember(adminApi, proj.id, `ksup_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
        'approve_work_packages',
        'manage_boards',
      ]);
      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: sup.user.id },
      ]);

      wf = await adminApi.createWorkflow({
        type_id: typeObj.id,
        role_id: sub.roleId,
        old_status_id: sOpen.id,
        new_status_id: sApproved.id,
      });
      gate = await adminApi.createWorkflowApprovalGate({
        type_id: typeObj.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: [{ step_order: 1, approver_type: 'submitter_supervisor' }],
      });

      const board = await adminApi.createBoard(proj.id, {
        name: `KbGateBoard_${tag}`,
        board_mode: 'status',
        columns: [
          { name: sOpen.name, match_value: sOpen.id },
          { name: sApproved.name, match_value: sApproved.id },
        ],
      });
      boardId = board.id;
      const detail = await adminApi.getBoard(board.id);
      const approvedStatusId = sApproved.id;
      const colApproved = (detail.columns ?? []).find(
        (c) => String(c['match_value'] ?? '') === String(approvedStatusId),
      );
      if (!colApproved?.['id']) throw new Error('Expected approved column ID on status board');

      const wp = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        subject: `KbGateCard_${tag}`,
      });
      wpId = wp.id;

      // Initiate approval via moveBoardCard with initiate_approval: true -> lock stays on sOpen
      const moveRes = await sub.client.moveBoardCard(board.id, {
        work_package_id: wp.id,
        target_column_id: Number(colApproved['id']),
        initiate_approval: true,
      });
      expect(Boolean(moveRes['approval_locked_initiated'])).toBe(true);
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(String(sOpen.id));

      // Subsequent move attempt while pending approval cannot bypass lock
      const bypassRes = await sub.client.rawRequest(
        'POST',
        `/api/v1/boards/${board.id}/cards/move`,
        {
          body: {
            work_package_id: wp.id,
            target_column_id: Number(colApproved['id']),
          },
        },
      );
      expect([403, 409, 422]).toContain(bypassRes.status);

      // Supervisor sees WP on My Page Pending My Approval and approves -> card moves to Approved
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: sup.user.login, password: sup.password });
      await page.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await expect(page.locator('body')).toContainText(/Pending My Approval|待我審批/i);
      await expect(page.locator('body')).toContainText(wp.subject);

      await sup.client.approveWorkPackage(wp.id, { comment: 'Approved from Kanban gate' });
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(String(sApproved.id));

      await page.goto(`/projects/${proj.identifier}/boards/${board.id}`, {
        waitUntil: 'domcontentloaded',
      });
      const approvedCol = page.getByTestId(`board-column-${colApproved['id']}`);
      await expect(approvedCol).toContainText(wp.subject);
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      if (gate) await adminApi.deleteWorkflowApprovalGate(gate.id).catch(() => undefined);
      if (wf) await adminApi.deleteWorkflow(wf.id).catch(() => undefined);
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
      if (sRejected) await adminApi.deleteStatus(sRejected.id).catch(() => undefined);
      if (sApproved) await adminApi.deleteStatus(sApproved.id).catch(() => undefined);
      if (sOpen) await adminApi.deleteStatus(sOpen.id).catch(() => undefined);
      if (typeObj) await adminApi.deleteType(typeObj.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 18. Kanban Board (custom_field list mode) + Dynamic JSONB Custom Field + Saved Query
  // =========================================================================
  test('18. Kanban custom_field list board updates JSONB custom_data and reflects in Saved Query @tier3 @F13 @F14 @F18', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw18');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'boards'] });
    let cfId: IdParam | null = null;
    let boardId: IdParam | null = null;
    let queryId: IdParam | null = null;

    try {
      const cf = await adminApi.createCustomField({
        name: `Stage_${tag}`,
        field_format: 'list',
        is_for_all: true,
        options: [
          { value: 'Triage', position: 1 },
          { value: 'Ready', position: 2 },
        ],
      });
      cfId = cf.id;
      const cfKey = String(cf.field_key ?? `cf_${cf.id}`);

      const wp = await createTestWp({
        project_id: proj.id,
        subject: `CfKanbanWP_${tag}`,
        custom_data: { [cfKey]: 'Triage' },
      });

      const board = await adminApi.createBoard(proj.id, {
        name: `StageBoard_${tag}`,
        board_mode: 'custom_field',
        custom_field_id: cf.id,
        columns: [
          { name: 'Triage', match_value: 'Triage' },
          { name: 'Ready', match_value: 'Ready' },
        ],
      });
      boardId = board.id;

      const detail = await adminApi.getBoard(board.id);
      const colReady = (detail.columns ?? []).find(
        (c) => String(c['match_value'] ?? '') === 'Ready' || c['name'] === 'Ready',
      );
      if (!colReady?.['id']) throw new Error('Missing Ready column on custom_field board');

      await adminApi.moveBoardCard(board.id, {
        work_package_id: wp.id,
        target_column_id: Number(colReady['id']),
      });

      const updatedWp = await adminApi.getWorkPackage(wp.id);
      expect(updatedWp.custom_data?.[cfKey]).toBe('Ready');

      const q = await adminApi.createQuery({
        name: `ReadyBoardQ_${tag}`,
        project_id: proj.id,
        is_public: true,
        filters: [{ field: `custom_field_${cf.id}`, operator: '=', values: ['Ready'] }],
      });
      queryId = q.id;

      await authPage.goto(`/projects/${proj.identifier}/boards/${board.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.getByTestId(`board-column-${colReady['id']}`)).toContainText(wp.subject);

      await authPage.goto(`/projects/${proj.identifier}/work-packages?query_id=${q.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.getByTestId('wp-tree-table')).toContainText(wp.subject);
    } finally {
      if (queryId !== null) await adminApi.deleteQuery(queryId).catch(() => undefined);
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      if (cfId !== null) await adminApi.deleteCustomField(cfId).catch(() => undefined);
    }
  });

  // =========================================================================
  // 19. Multi-Active Sprints + Backlog Ordering + story_points + Burndown Chart
  // =========================================================================
  test('19. Multi-active Scrum sprints + backlog position ordering + story_points + Burndown chart @tier3 @F19', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw19');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    let s1Id: IdParam | null = null;
    let s2Id: IdParam | null = null;

    try {
      const s1 = await adminApi.createSprint(proj.id, {
        name: `MultiS1_${tag}`,
        goal: 'Track A',
        start_date: '2026-10-01',
        end_date: '2026-10-14',
      });
      s1Id = s1.id;
      const s2 = await adminApi.createSprint(proj.id, {
        name: `MultiS2_${tag}`,
        goal: 'Track B',
        start_date: '2026-10-05',
        end_date: '2026-10-19',
      });
      s2Id = s2.id;

      expect((await adminApi.startSprint(s1.id)).status).toBe('active');
      expect((await adminApi.startSprint(s2.id)).status).toBe('active');

      await createTestWp({
        project_id: proj.id,
        sprint_id: s1.id,
        story_points: 5,
        subject: `S1Item_${tag}`,
      });
      await createTestWp({
        project_id: proj.id,
        sprint_id: s2.id,
        story_points: 13,
        subject: `S2Item_${tag}`,
      });

      const blA = await createTestWp({ project_id: proj.id, sprint_id: null, subject: `BlA_${tag}` });
      const blB = await createTestWp({ project_id: proj.id, sprint_id: null, subject: `BlB_${tag}` });
      await adminApi.updateBacklogOrder(proj.id, {
        work_package_id: blB.id,
        ordered_ids: [blB.id, blA.id],
      });

      const backlog = await adminApi.getBacklog(proj.id);
      const idxB = backlog.findIndex((w) => String(w.id) === String(blB.id));
      const idxA = backlog.findIndex((w) => String(w.id) === String(blA.id));
      expect(idxB).toBeGreaterThanOrEqual(0);
      expect(idxB).toBeLessThan(idxA);

      const bd1 = await adminApi.getSprintBurndown(s1.id);
      const bd2 = await adminApi.getSprintBurndown(s2.id);
      const rem1 = extractBurndownPoints(bd1['remaining']);
      const rem2 = extractBurndownPoints(bd2['remaining']);
      expect(rem1[rem1.length - 1]).toBe(5);
      expect(rem2[rem2.length - 1]).toBe(13);

      await authPage.goto(`/projects/${proj.identifier}/backlogs`, { waitUntil: 'domcontentloaded' });
      await expect(authPage.locator('body')).toContainText(s1.name);
      await expect(authPage.locator('body')).toContainText(s2.name);
      await expect(authPage.getByTestId('sprint-burndown-chart')).toBeVisible();
      const blText = await authPage.getByTestId('product-backlog-list').innerText();
      expect(blText.indexOf(blB.subject)).toBeLessThan(blText.indexOf(blA.subject));
    } finally {
      if (s2Id !== null) await adminApi.deleteSprint(s2Id).catch(() => undefined);
      if (s1Id !== null) await adminApi.deleteSprint(s1Id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 20. Sprint Burndown + Status Gate Completion + non_working_intervals
  // =========================================================================
  test('20. Sprint Burndown holds remaining story_points during pending Status Gate and drops after approval with non_working_intervals @tier3 @F16 @F19 @F20', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw20');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });

    let sub: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    let sup: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    let typeObj: WpTypeDto | null = null;
    let sOpen: WpStatusDto | null = null;
    let sClosed: WpStatusDto | null = null;
    let sRejected: WpStatusDto | null = null;
    let wf: WorkflowDto | null = null;
    let gate: WorkflowApprovalGateDto | null = null;
    let sprintId: IdParam | null = null;
    let holidayId: IdParam | null = null;
    const wpIds: IdParam[] = [];

    try {
      typeObj = await adminApi.createType({ name: `BurnGateType_${tag}` });
      sOpen = await adminApi.createStatus({ name: `BgOpen_${tag}`, is_closed: false });
      sClosed = await adminApi.createStatus({ name: `BgClosed_${tag}`, is_closed: true });
      sRejected = await adminApi.createStatus({ name: `BgRej_${tag}`, is_closed: false });

      sub = await createScopedMember(adminApi, proj.id, `bgsub_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      sup = await createScopedMember(adminApi, proj.id, `bgsup_${tag}`, [
        'view_project',
        'view_work_packages',
        'approve_work_packages',
      ]);
      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: sup.user.id },
      ]);

      wf = await adminApi.createWorkflow({
        type_id: typeObj.id,
        role_id: sub.roleId,
        old_status_id: sOpen.id,
        new_status_id: sClosed.id,
      });
      gate = await adminApi.createWorkflowApprovalGate({
        type_id: typeObj.id,
        from_status_id: sOpen.id,
        to_status_id: sClosed.id,
        reject_to_status_id: sRejected.id,
        steps: [{ step_order: 1, approver_type: 'submitter_supervisor' }],
      });

      const holidayDate = '2091-08-15';
      const existingNwd = (await adminApi.listNonWorkingDays()).find((d) =>
        d.date.startsWith(holidayDate),
      );
      if (!existingNwd) {
        const hol = await adminApi.createNonWorkingDay({
          name: `Pw20Hol_${tag}`,
          date: holidayDate,
        });
        holidayId = hol.id;
      }

      const sprint = await adminApi.createSprint(proj.id, {
        name: `BurnGateSprint_${tag}`,
        start_date: '2091-08-01',
        end_date: '2091-08-31',
      });
      sprintId = sprint.id;
      await adminApi.startSprint(sprint.id);

      const wp5 = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        sprint_id: sprint.id,
        story_points: 5,
        subject: `BurnGate5_${tag}`,
      });
      const wp8 = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        sprint_id: sprint.id,
        story_points: 8,
        subject: `BurnGate8_${tag}`,
      });
      wpIds.push(wp5.id, wp8.id);

      // Submitter attempts closing wp5 -> gated; remaining stays 13
      await sub.client.updateWorkPackage(wp5.id, { status_id: sClosed.id });
      expect(String((await adminApi.getWorkPackage(wp5.id)).status_id)).toBe(String(sOpen.id));

      const bdLocked = await adminApi.getSprintBurndown(sprint.id);
      const remLocked = extractBurndownPoints(bdLocked['remaining']);
      expect(remLocked[remLocked.length - 1]).toBe(13);

      // Supervisor approves -> wp5 closes -> remaining drops to 8 & non_working_intervals present
      await sup.client.approveWorkPackage(wp5.id, { comment: 'Done approved' });
      expect(String((await adminApi.getWorkPackage(wp5.id)).status_id)).toBe(String(sClosed.id));

      const bdAfter = await adminApi.getSprintBurndown(sprint.id);
      const remAfter = extractBurndownPoints(bdAfter['remaining']);
      expect(remAfter[remAfter.length - 1]).toBe(8);
      expect(Array.isArray(bdAfter['non_working_intervals'])).toBe(true);
      expect((bdAfter['non_working_intervals'] as unknown[]).length).toBeGreaterThanOrEqual(1);
    } finally {
      for (const id of wpIds) await adminApi.deleteWorkPackage(id).catch(() => undefined);
      if (sprintId !== null) await adminApi.deleteSprint(sprintId).catch(() => undefined);
      if (holidayId !== null) await adminApi.deleteNonWorkingDay(holidayId).catch(() => undefined);
      if (gate) await adminApi.deleteWorkflowApprovalGate(gate.id).catch(() => undefined);
      if (wf) await adminApi.deleteWorkflow(wf.id).catch(() => undefined);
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
      if (sRejected) await adminApi.deleteStatus(sRejected.id).catch(() => undefined);
      if (sClosed) await adminApi.deleteStatus(sClosed.id).catch(() => undefined);
      if (sOpen) await adminApi.deleteStatus(sOpen.id).catch(() => undefined);
      if (typeObj) await adminApi.deleteType(typeObj.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 21. Team Planner Weekly/Monthly Drag Reassign + Calendar Grid + non_working_days
  // =========================================================================
  test('21. Team Planner weekly/monthly drag reassign updates Calendar Grid alongside non_working_days @tier3 @F20', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw21');
    const { dayA, dayB, weekDays } = pickSameWeekPair();
    const monthPrefix = localIsoDateOffset(new Date(), 0).slice(0, 7);
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'calendar', 'team_planner'],
    });

    const perms = ['view_project', 'view_work_packages', 'edit_work_packages', 'assign_work_packages'];
    let mA: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    let mB: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    let holidayId: IdParam | null = null;
    let holidayDate: string | null = null;

    try {
      mA = await createScopedMember(adminApi, proj.id, `tpA_${tag}`, perms);
      mB = await createScopedMember(adminApi, proj.id, `tpB_${tag}`, perms);

      const existingNwd = await adminApi.listNonWorkingDays();
      const taken = new Set(existingNwd.map((d) => d.date.slice(0, 10)));
      const weekCandidates = weekDays.slice(2);
      const preferredWeekSameMonth = weekCandidates.find(
        (d) => d.startsWith(monthPrefix) && !taken.has(d) && d !== dayA && d !== dayB,
      );
      const preferredWeekAny = weekCandidates.find(
        (d) => !taken.has(d) && d !== dayA && d !== dayB,
      );
      let pickedHolidayDate = preferredWeekSameMonth ?? preferredWeekAny ?? null;
      if (!pickedHolidayDate) {
        for (let d = 1; d <= 28; d += 1) {
          const cand = `${monthPrefix}-${String(d).padStart(2, '0')}`;
          if (!taken.has(cand) && cand !== dayA && cand !== dayB) {
            pickedHolidayDate = cand;
            break;
          }
        }
      }
      if (pickedHolidayDate) {
        const hol = await adminApi.createNonWorkingDay({
          name: `CalHol_${tag}`,
          date: pickedHolidayDate,
        });
        holidayId = hol.id;
        holidayDate = pickedHolidayDate;
      }

      const wp = await createTestWp({
        project_id: proj.id,
        assigned_to_id: mA.user.id,
        start_date: dayA,
        due_date: dayA,
        subject: `TpCalWP_${tag}`,
      });

      await authPage.goto(`/projects/${proj.identifier}/team-planner`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.getByTestId('team-planner-view')).toContainText(wp.subject);

      await authPage.getByTestId('team-planner-mode-month').click();
      await expect(authPage.getByTestId('team-planner-view')).toBeVisible();
      await authPage.getByTestId('team-planner-mode-week').click();
      await expect(authPage.getByTestId('team-planner-view')).toBeVisible();
      if (holidayDate && weekDays.includes(holidayDate)) {
        await expect(authPage.getByTestId('team-planner-view')).toContainText(`CalHol_${tag}`);
      }

      await dragAndWaitPatch(
        authPage,
        wp.id,
        `[data-testid="team-planner-card-${wp.id}"]`,
        `[data-testid="team-planner-cell-${mB.user.id}-${dayB}"]`,
      );

      const updated = await adminApi.getWorkPackage(wp.id);
      expect(String(updated.assigned_to_id)).toBe(String(mB.user.id));
      expect(updated.start_date).toBe(dayB);

      await authPage.goto(`/projects/${proj.identifier}/calendar`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.getByTestId(`calendar-day-${dayB}`)).toContainText(wp.subject);
      if (holidayDate) {
        await expect(authPage.getByTestId(`calendar-day-${holidayDate}`)).toContainText(
          `CalHol_${tag}`,
        );
      }
      await assertNoMissingI18nKeys(authPage);
    } finally {
      if (holidayId !== null) await adminApi.deleteNonWorkingDay(holidayId).catch(() => undefined);
      if (mB) {
        await adminApi.deleteProjectMembership(proj.id, mB.membershipId).catch(() => undefined);
        await adminApi.deleteRole(mB.roleId).catch(() => undefined);
        await adminApi.deleteUser(mB.user.id).catch(() => undefined);
      }
      if (mA) {
        await adminApi.deleteProjectMembership(proj.id, mA.membershipId).catch(() => undefined);
        await adminApi.deleteRole(mA.roleId).catch(() => undefined);
        await adminApi.deleteUser(mA.user.id).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // 22. Time Entries (ongoing timer) + Effective-Dated hourly_rates + Time/Costs XLSX Export
  // =========================================================================
  test('22. Ongoing time entry timer + effective-dated hourly_rates + Time/Costs XLSX export @tier3 @F22 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw22');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `TimeXlsxWP_${tag}` });
    const actId = await ensureActivityId(adminApi, proj.id, `Dev_${tag}`);

    let member: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    const rateIds: IdParam[] = [];
    const entryIds: IdParam[] = [];

    try {
      member = await createScopedMember(adminApi, proj.id, `tc22_${tag}`, [
        'view_project',
        'view_work_packages',
        'log_time',
        'view_time_entries',
        'edit_own_time_entries',
        'view_hourly_rates',
      ]);

      const rDefault = await adminApi.createHourlyRate({
        user_id: member.user.id,
        rate: 100,
        valid_from: '2026-01-01',
      });
      if (rDefault['id'] !== undefined) rateIds.push(rDefault['id'] as IdParam);

      const rOverride = await adminApi.createHourlyRate({
        user_id: member.user.id,
        project_id: proj.id,
        rate: 200,
        valid_from: '2026-06-01',
      });
      if (rOverride['id'] !== undefined) rateIds.push(rOverride['id'] as IdParam);

      const today = new Date().toISOString().slice(0, 10);
      const timerEntry = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: actId,
        hours: 0,
        spent_on: today,
        ongoing: true,
        comments: `Timer22_${tag}`,
      });
      entryIds.push(timerEntry.id);
      await new Promise((resolve) => setTimeout(resolve, 1_500));
      const stopRes = await member.client.rawRequest(
        'POST',
        `/api/v1/time-entries/${timerEntry.id}/stop`,
      );
      expect(stopRes.status, stopRes.bodyText).toBe(200);
      const stopped = stopRes.json as JsonObject;
      expect(stopped['ongoing']).toBe(false);
      expect(Number(stopped['hours'])).toBeGreaterThan(0);

      const early = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: actId,
        hours: 2,
        spent_on: '2026-03-15',
        comments: `Early22_${tag}`,
      });
      entryIds.push(early.id);

      const late = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: actId,
        hours: 2,
        spent_on: '2026-07-15',
        comments: `Late22_${tag}`,
      });
      entryIds.push(late.id);

      const xlsxBin = await adminApi.exportTimeCosts({ format: 'xlsx', project_id: proj.id });
      expect(xlsxBin.status).toBe(200);
      const parsed = parseXlsxBuffer(xlsxBin.buffer);
      expect(parsed.firstSheet.rowCount).toBeGreaterThanOrEqual(3);
      const sheetStr = JSON.stringify(parsed.firstSheet.rows);
      expect(sheetStr).toContain('200');
      expect(sheetStr).toContain('400');
      const earlyRow = parsed.firstSheet.rows.find((r) =>
        JSON.stringify(r).includes(`Early22_${tag}`),
      );
      const lateRow = parsed.firstSheet.rows.find((r) =>
        JSON.stringify(r).includes(`Late22_${tag}`),
      );
      expect(earlyRow).toBeDefined();
      expect(lateRow).toBeDefined();
      expect(Number(earlyRow?.['Total Cost'] ?? earlyRow?.['Labor Cost'])).toBe(200);
      expect(Number(lateRow?.['Total Cost'] ?? lateRow?.['Labor Cost'])).toBe(400);
    } finally {
      for (const id of entryIds) await adminApi.deleteTimeEntry(id).catch(() => undefined);
      for (const id of rateIds) {
        await adminApi.rawRequest('DELETE', `/api/v1/hourly-rates/${id}`).catch(() => undefined);
      }
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // 23. Cost Types/Entries + Overridden Costs + Time/Costs CSV Export (CJK & formula-safe)
  // =========================================================================
  test('23. Cost Types/Entries + overridden_costs + Time/Costs CSV export preserves CJK and formula-safe cells @tier3 @F22 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw23');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `CostCsvWP_${tag}` });

    let costTypeId: IdParam | null = null;
    let costRateId: IdParam | null = null;
    const costEntryIds: IdParam[] = [];

    try {
      const ct = await adminApi.createCostType({
        name: `CloudUnit_${tag}`,
        unit: 'node',
        unit_plural: 'nodes',
      });
      costTypeId = ct['id'] as IdParam;
      const cr = await adminApi.createCostRate(costTypeId, { rate: 60, valid_from: '2026-01-01' });
      costRateId = (cr['id'] as IdParam | undefined) ?? null;

      const cComputed = await adminApi.createCostEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        cost_type_id: costTypeId,
        units: 3,
        spent_on: '2026-12-01',
        comments: `香港節點費用_${tag}`,
      });
      costEntryIds.push(cComputed.id);

      const cOverridden = await adminApi.createCostEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        cost_type_id: costTypeId,
        units: 1,
        spent_on: '2026-12-02',
        overridden_costs: 777,
        comments: `=SUM(A1:A2)_${tag}`,
      });
      costEntryIds.push(cOverridden.id);

      const csvBin = await adminApi.exportTimeCosts({ format: 'csv', project_id: proj.id });
      expect(csvBin.status).toBe(200);
      const csv = parseCsvBuffer(csvBin.buffer);
      expect(csv.rowCount).toBeGreaterThanOrEqual(2);

      const serialized = JSON.stringify(csv.rows);
      expect(serialized).toContain('180');
      expect(serialized).toContain('777');
      expect(serialized).toContain(`香港節點費用_${tag}`);
      // Formula injection neutralization: no exported cell starts with unescaped [=+\-@] and payload text is preserved
      for (const row of csv.rows) {
        for (const val of Object.values(row)) {
          expect(/^[=+\-@]/.test(val)).toBe(false);
        }
      }
      const formulaRow = csv.rows.find((r) => JSON.stringify(r).includes(tag) && JSON.stringify(r).includes('777'));
      expect(formulaRow).toBeDefined();
      expect(
        Object.values(formulaRow ?? {}).some((val) => val.includes(`SUM(A1:A2)_${tag}`)),
      ).toBe(true);
    } finally {
      for (const id of costEntryIds) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-entries/${id}`).catch(() => undefined);
      }
      if (costRateId !== null && costTypeId !== null) {
        await adminApi.deleteCostRate(costTypeId, costRateId).catch(() => undefined);
      }
      if (costTypeId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-types/${costTypeId}`).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // 24. Wiki Tree + #1234 WP Macro + Slug Rename Redirect + Revision Diff
  // =========================================================================
  test('24. Wiki tree + #1234 WP macro + slug rename wiki_redirects + revision diff + attachment SHA-256 @tier3 @F12 @F13 @F21', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pw24');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'wiki'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `WikiMacroWP_${tag}` });

    const createdWikiIds: IdParam[] = [];
    try {
      const root = await adminApi.createWikiPage(proj.id, {
        title: `WikiRoot_${tag}`,
        slug: `wiki-root-${tag}`,
        content: 'Root Knowledge Base',
      });
      createdWikiIds.push(root.id);

      const oldSlug = `old-spec-${tag}`;
      const newSlug = `new-spec-${tag}`;
      const child = await adminApi.createWikiPage(proj.id, {
        title: `SpecPage_${tag}`,
        slug: oldSlug,
        parent_id: root.id,
        content: `Initial draft line\nRef #${wp.id}`,
      });
      createdWikiIds.push(child.id);

      const payload = Buffer.from(`Wiki diagram bytes ${tag}`, 'utf8');
      const att = await adminApi.uploadWikiAttachment(child.id, {
        filename: `diagram-${tag}.txt`,
        content: payload,
        contentType: 'text/plain',
      });
      const dl = await adminApi.downloadAttachment(att.id);
      expect(crypto.createHash('sha256').update(dl.buffer).digest('hex')).toBe(
        crypto.createHash('sha256').update(payload).digest('hex'),
      );

      await adminApi.updateWikiPage(child.id, {
        slug: newSlug,
        content: `Revised spec line\nSee #${wp.id} for details`,
      });

      const revisions = await adminApi.listWikiRevisions(child.id);
      expect(revisions.length).toBeGreaterThanOrEqual(2);
      const revFrom = (revisions[0]?.['version'] ?? revisions[0]?.['id'] ?? 1) as IdParam;
      const revTo = (revisions[revisions.length - 1]?.['version'] ??
        revisions[revisions.length - 1]?.['id'] ??
        revisions.length) as IdParam;
      const diff = await adminApi.diffWikiRevisions(child.id, { from: revFrom, to: revTo });
      expect(JSON.stringify(diff)).toContain('Initial draft line');
      expect(JSON.stringify(diff)).toContain('Revised spec line');

      // Visit old slug -> redirects cleanly and renders #wp.id link
      await authPage.goto(`/projects/${proj.identifier}/wiki/${oldSlug}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.locator('body')).toContainText(`SpecPage_${tag}`);
      await expect(authPage.locator('body')).toContainText(`diagram-${tag}.txt`);

      const wpLink = authPage
        .locator(`a[href*="/work-packages/"][href*="${wp.id}"], a:has-text("#${wp.id}")`)
        .first();
      await expect(wpLink).toBeVisible();
      await wpLink.click();
      await expect(authPage.locator('body')).toContainText(wp.subject);
    } finally {
      for (let i = createdWikiIds.length - 1; i >= 0; i -= 1) {
        const id = createdWikiIds[i];
        if (id !== undefined) await adminApi.deleteWikiPage(id).catch(() => undefined);
      }
    }
  });

  // =========================================================================
  // 25. Project Overview & My Page Custom Widget Grid + Pending My Approval + My Work Packages
  // =========================================================================
  test('25. Project Overview & My Page custom widget grid persists across reload with Pending My Approval & My Work Packages @tier3 @F16 @F23', async ({
    adminApi,
    browser,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('pw25');
    const proj = await createTestProject({
      name: `DashProj_${tag}`,
      description: `Overview description ${tag}`,
      modules: ['work_package_tracking'],
    });

    let sub: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    let sup: Awaited<ReturnType<typeof createScopedMember>> | null = null;
    let typeObj: WpTypeDto | null = null;
    let sOpen: WpStatusDto | null = null;
    let sApproved: WpStatusDto | null = null;
    let sRejected: WpStatusDto | null = null;
    let wf: WorkflowDto | null = null;
    let gate: WorkflowApprovalGateDto | null = null;
    const wpIds: IdParam[] = [];
    let ctx: BrowserContext | null = null;

    try {
      typeObj = await adminApi.createType({ name: `DashType_${tag}` });
      sOpen = await adminApi.createStatus({ name: `DashOpen_${tag}`, is_closed: false });
      sApproved = await adminApi.createStatus({ name: `DashApproved_${tag}`, is_closed: true });
      sRejected = await adminApi.createStatus({ name: `DashRej_${tag}`, is_closed: false });

      sub = await createScopedMember(adminApi, proj.id, `dsub_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      sup = await createScopedMember(adminApi, proj.id, `dsup_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
        'approve_work_packages',
      ]);
      await adminApi.upsertOrgMemberships([
        { user_id: sub.user.id, supervisor_user_id: sup.user.id },
      ]);

      wf = await adminApi.createWorkflow({
        type_id: typeObj.id,
        role_id: sub.roleId,
        old_status_id: sOpen.id,
        new_status_id: sApproved.id,
      });
      gate = await adminApi.createWorkflowApprovalGate({
        type_id: typeObj.id,
        from_status_id: sOpen.id,
        to_status_id: sApproved.id,
        reject_to_status_id: sRejected.id,
        steps: [{ step_order: 1, approver_type: 'submitter_supervisor' }],
      });

      const assignedWp = await adminApi.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        assigned_to_id: sup.user.id,
        subject: `SupAssigned_${tag}`,
      });
      const gateWp = await sub.client.createWorkPackage({
        project_id: proj.id,
        type_id: typeObj.id,
        status_id: sOpen.id,
        subject: `SupPending_${tag}`,
      });
      wpIds.push(assignedWp.id, gateWp.id);

      await sub.client.updateWorkPackage(gateWp.id, { status_id: sApproved.id });

      await sup.client.updateMyPageDashboard({
        widgets: [
          {
            identifier: 'pending_my_approval',
            widget_identifier: 'pending_my_approval',
            start_row: 1,
            end_row: 2,
            start_column: 1,
            end_column: 2,
            options: { title: `Approvals_${tag}` },
          },
          {
            identifier: 'my_work_packages',
            widget_identifier: 'my_work_packages',
            start_row: 1,
            end_row: 3,
            start_column: 2,
            end_column: 3,
            options: { title: `Assigned_${tag}` },
          },
        ],
      });

      await adminApi.updateProjectOverview(proj.id, {
        widgets: [
          {
            identifier: 'project_description',
            widget_identifier: 'project_description',
            start_row: 1,
            end_row: 3,
            start_column: 1,
            end_column: 2,
            options: { title: `OvDesc_${tag}` },
          },
        ],
      });

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: sup.user.login, password: sup.password });
      await page.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await page.reload({ waitUntil: 'domcontentloaded' });
      await expect(page.locator('body')).toContainText(gateWp.subject);
      await expect(page.locator('body')).toContainText(assignedWp.subject);
      await assertNoMissingI18nKeys(page);

      await page.goto(`/projects/${proj.identifier}/overview`, { waitUntil: 'domcontentloaded' });
      await expect(page.locator('body')).toContainText(`Overview description ${tag}`);
      await assertNoMissingI18nKeys(page);
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      for (const id of wpIds) await adminApi.deleteWorkPackage(id).catch(() => undefined);
      if (gate) await adminApi.deleteWorkflowApprovalGate(gate.id).catch(() => undefined);
      if (wf) await adminApi.deleteWorkflow(wf.id).catch(() => undefined);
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
      if (sRejected) await adminApi.deleteStatus(sRejected.id).catch(() => undefined);
      if (sApproved) await adminApi.deleteStatus(sApproved.id).catch(() => undefined);
      if (sOpen) await adminApi.deleteStatus(sOpen.id).catch(() => undefined);
      if (typeObj) await adminApi.deleteType(typeObj.id).catch(() => undefined);
    }
  });

  // =========================================================================
  // 26. openhelm-migrate (ephemeral target PG DB + temp target-files + ephemeral openhelm-server)
  // =========================================================================
  test('26. openhelm-migrate ephemeral DB -> legacy bcrypt login -> #id sequence continuation -> edit & CSV/XLSX export + @F01/@F04/@F26 @tier3 @F01 @F04 @F05 @F24 @F25 @F26', async ({
    browser,
    uniqueId,
  }) => {
    test.setTimeout(120_000);
    const tag = uniqueId('pw26').replace(/[^a-zA-Z0-9_]/g, '_');
    const scratchDbName = `openhelm_e2e_mig_${tag}`;
    const targetPgBase = getTargetPgBaseUrl();
    const adminPgUrl = replacePgDbName(targetPgBase, 'postgres');
    const scratchPgUrl = replacePgDbName(targetPgBase, scratchDbName);
    const legacyPgUrl = getLegacyDatabaseUrl();
    const sourceFilesDir = path.join(WORKSPACE_ROOT, 'fixtures/legacy_openproject/files');

    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'openhelm-pw26-'));
    const targetFilesDir = path.join(tmpDir, 'files');
    const dryReportPath = path.join(tmpDir, 'dry-report.json');
    const liveReportPath = path.join(tmpDir, 'live-report.json');

    const adminPg = new PgHelper(adminPgUrl);
    let serverProc: ChildProcess | null = null;
    let ctx: BrowserContext | null = null;

    try {
      await adminPg.connect();
      await adminPg.query(`CREATE DATABASE "${scratchDbName}"`);

      // 1. Dry-run verification
      const dryRun = await runOpenHelmMigrate(
        {
          sourcePg: legacyPgUrl,
          sourceFiles: sourceFilesDir,
          targetPg: scratchPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          dryRun: true,
          reportJsonPath: dryReportPath,
        },
        { cwd: WORKSPACE_ROOT },
      );
      expect(dryRun.exitCode).toBe(0);
      expect(dryRun.report?.['mode']).toBe('dry_run');
      expect(dryRun.report?.['status']).toBe('dry_run_ok');
      expect(Array.isArray(dryRun.report?.['out_of_scope_skipped_tables'])).toBe(true);

      // 2. Live migration into ephemeral DB + temp files dir
      const liveRun = await runOpenHelmMigrate(
        {
          sourcePg: legacyPgUrl,
          sourceFiles: sourceFilesDir,
          targetPg: scratchPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          dryRun: false,
          reportJsonPath: liveReportPath,
        },
        { cwd: WORKSPACE_ROOT },
      );
      expect(liveRun.exitCode).toBe(0);
      expect(liveRun.report?.['status']).toBe('live_ok');

      // 3. Boot ephemeral openhelm-server on a free port pointing ONLY to scratch DB + temp files
      const port = await allocateFreePort();
      const ephemeralBaseUrl = `http://127.0.0.1:${port}`;
      const serverBin = resolveOpenHelmServerBin();

      serverProc = spawn(serverBin, [], {
        cwd: WORKSPACE_ROOT,
        env: {
          ...process.env,
          DATABASE_URL: scratchPgUrl,
          OPENHELM_LISTEN_ADDR: `127.0.0.1:${port}`,
          OPENHELM_BASE_URL: ephemeralBaseUrl,
          OPENHELM_FILES_DIR: targetFilesDir,
          OPENHELM_JWT_SECRET: 'e2e_pw26_ephemeral_jwt_secret_minimum_32_bytes_len',
          RUST_LOG: 'warn',
        },
        stdio: 'ignore',
      });

      const migClient = new OpenHelmApiClient({ baseUrl: ephemeralBaseUrl });
      let healthy = false;
      let healthPayload: { status?: string; db?: string } | null = null;
      const deadline = Date.now() + 20_000;
      while (Date.now() < deadline) {
        if (serverProc.exitCode !== null) {
          throw new Error(`Ephemeral openhelm-server exited early (${serverProc.exitCode})`);
        }
        try {
          const hz = await migClient.healthz();
          if (hz.status === 'ok' && hz.db === 'ok') {
            healthy = true;
            healthPayload = hz;
            break;
          }
        } catch {
          // Server still booting
        }
        await new Promise((resolve) => setTimeout(resolve, 250));
      }
      expect(healthy).toBe(true);
      expect(healthPayload?.status).toBe('ok');
      expect(healthPayload?.db).toBe('ok');

      // @F01 AGPLv3 root LICENSE & @F04 embedded SPA + OpenAPI verification on ephemeral server
      const licenseText = fs.readFileSync(path.join(WORKSPACE_ROOT, 'LICENSE'), 'utf8');
      expect(licenseText).toContain('GNU AFFERO GENERAL PUBLIC LICENSE');

      const loginSpaRes = await migClient.rawRequest('GET', '/login', { skipAuth: true });
      expect(loginSpaRes.status).toBe(200);
      expect(loginSpaRes.headers.get('content-type') ?? '').toMatch(/text\/html/i);
      expect(loginSpaRes.headers.get('cache-control') ?? '').toContain('no-cache');
      expect(loginSpaRes.bodyText).toContain('<oh-root');

      const openApiRes = await migClient.rawRequest('GET', '/api-docs/openapi.json', { skipAuth: true });
      expect(openApiRes.status).toBe(200);
      const openApiDoc = openApiRes.json as { openapi?: string; paths?: Record<string, unknown> } | null;
      expect(openApiDoc?.openapi ?? '').toMatch(/^3\./);
      expect(Object.keys(openApiDoc?.paths ?? {})).toContain('/healthz');
      expect(Object.keys(openApiDoc?.paths ?? {})).toContain('/api/v1/work-packages');

      // 4. Legacy bcrypt user login via API + Playwright UI
      await loginViaApi(migClient, { login: 'legacy_alice', password: 'LegacyPass123!' });
      const me = await migClient.me();
      expect(me.login).toBe('legacy_alice');

      ctx = await browser.newContext({ baseURL: ephemeralBaseUrl });
      const page = await ctx.newPage();
      await loginViaUi(page, { login: 'legacy_alice', password: 'LegacyPass123!' });
      await expect(page.getByTestId('user-menu')).toBeVisible();

      // 5. Verify #1234 preserved, attachment SHA-256 matches, sequence continues at #1251, edit & export CSV/XLSX
      const wp1234 = await migClient.getWorkPackage(1234);
      expect(Number(wp1234.id)).toBe(1234);

      const atts = await migClient.listAttachments(1234);
      expect(atts.length).toBeGreaterThanOrEqual(1);
      const dl = await migClient.downloadAttachment(atts[0]!.id);
      const expectedSha = await sha256File(
        path.join(sourceFilesDir, 'attachment/file/2/release-checklist.md'),
      );
      expect(crypto.createHash('sha256').update(dl.buffer).digest('hex')).toBe(expectedSha);

      const nextWp = await migClient.createWorkPackage({
        project_id: wp1234.project_id,
        type_id: wp1234.type_id,
        subject: `PostMigrateSeq_${tag}`,
      });
      expect(Number(nextWp.id)).toBe(1251);

      const edited = await migClient.updateWorkPackage(1234, {
        subject: `${wp1234.subject} [Verified ${tag}]`,
      });
      expect(edited.subject).toContain(`[Verified ${tag}]`);

      const csvBin = await migClient.exportWorkPackages({
        format: 'csv',
        project_id: wp1234.project_id,
      });
      const xlsxBin = await migClient.exportWorkPackages({
        format: 'xlsx',
        project_id: wp1234.project_id,
      });
      const csv = parseCsvBuffer(csvBin.buffer);
      const xlsx = parseXlsxBuffer(xlsxBin.buffer);
      expect(JSON.stringify(csv.rows)).toContain(`PostMigrateSeq_${tag}`);
      expect(JSON.stringify(xlsx.firstSheet.rows)).toContain(`[Verified ${tag}]`);
      expect(xlsx.firstSheet.rowCount).toBe(csv.rowCount);

      // @F26 paginated limit=2 + keyset cursor across migrated Work Packages
      const page1 = await migClient.listWorkPackagesRaw({ limit: 2, sort_by: 'id:asc' });
      const p1Items = unwrapList<JsonObject>(page1 as { items?: JsonObject[] });
      expect(p1Items.length).toBe(2);
      expect(page1['has_more']).toBe(true);
      expect(typeof page1['next_cursor']).toBe('string');

      const page2 = await migClient.listWorkPackagesRaw({
        limit: 2,
        sort_by: 'id:asc',
        cursor: String(page1['next_cursor']),
      });
      const p2Items = unwrapList<JsonObject>(page2 as { items?: JsonObject[] });
      expect(p2Items.length).toBeGreaterThanOrEqual(1);
      const p1Ids = p1Items.map((w) => String(w.id));
      for (const item of p2Items) {
        expect(p1Ids).not.toContain(String(item.id));
      }
    } finally {
      if (ctx) await ctx.close().catch(() => undefined);
      if (serverProc && !serverProc.killed) {
        serverProc.kill('SIGTERM');
        await new Promise((resolve) => setTimeout(resolve, 400));
        if (serverProc.exitCode === null) {
          serverProc.kill('SIGKILL');
        }
      }
      await adminPg.query(`DROP DATABASE IF EXISTS "${scratchDbName}" WITH (FORCE)`).catch(() => undefined);
      await adminPg.close().catch(() => undefined);
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
