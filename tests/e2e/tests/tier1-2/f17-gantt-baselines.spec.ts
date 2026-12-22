import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import type { BrowserContext, Page } from '@playwright/test';
import {
  type IdParam,
  OpenHelmApiClient,
  type WorkPackageDto,
} from '../../helpers/api';
import { loginViaApi, loginViaUi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';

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
      if (code !== 'EEXIST') {
        throw err;
      }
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

async function withDefaultWorkingDays<T>(
  adminApi: OpenHelmApiClient,
  fn: () => Promise<T>,
): Promise<T> {
  return withWorkingDaysLock(async () => {
    const orig = await adminApi.getWorkingDays();
    const baseline = [1, 2, 3, 4, 5];
    const changed =
      orig.working_days.length !== baseline.length ||
      baseline.some((d, idx) => orig.working_days[idx] !== d);
    if (changed) {
      await adminApi.updateWorkingDays({ working_days: baseline });
    }
    try {
      return await fn();
    } finally {
      if (changed) {
        await adminApi.updateWorkingDays({ working_days: orig.working_days }).catch(() => undefined);
      }
    }
  });
}

async function captureServerMidpointIso(
  adminApi: OpenHelmApiClient,
  wpId: IdParam,
): Promise<string> {
  await new Promise((resolve) => setTimeout(resolve, 1_100));
  const journals = await adminApi.listJournals(wpId);
  const lastJournal = journals[journals.length - 1];
  const ts = lastJournal?.created_at;
  if (typeof ts === 'string' && !Number.isNaN(Date.parse(ts))) {
    const plusMs = new Date(Date.parse(ts) + 250).toISOString();
    return plusMs;
  }
  return new Date().toISOString();
}

async function dragGanttBarAndWaitPatch(
  page: Page,
  wpId: IdParam,
  deltaPx: number,
): Promise<void> {
  const chart = page.getByTestId('gantt-chart');
  const bar = chart
    .locator(
      `[data-testid="gantt-bar-${wpId}"], [data-wp-id="${wpId}"] .gantt-bar, [data-wp-id="${wpId}"]`,
    )
    .first();
  await expect(bar).toBeVisible();
  const box = await bar.boundingBox();
  if (!box || box.width <= 0 || box.height <= 0) {
    throw new Error(`Expected non-empty bounding box for Gantt bar of WP ${wpId}`);
  }
  const startX = box.x + box.width / 2;
  const startY = box.y + box.height / 2;
  const patchPromise = page.waitForResponse(
    (res) =>
      res.request().method() === 'PATCH' &&
      res.url().includes(`/api/v1/work-packages/${encodeURIComponent(String(wpId))}`),
    { timeout: 10_000 },
  );
  await page.mouse.move(startX, startY);
  await page.mouse.down();
  await page.mouse.move(startX + deltaPx, startY, { steps: 10 });
  await page.mouse.up();
  const patchRes = await patchPromise;
  expect(patchRes.ok()).toBe(true);
}

test.describe('F17: Interactive Gantt Chart & Free Baselines', () => {
  test('gantt-chart split-pane renders scheduled work packages, timeline grid, and bilingual labels in en and zh-HK @tier1 @F17', async ({
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('gantt');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const wp1 = await createTestWp({
      project_id: proj.id,
      subject: `GanttOne_${tag}`,
      start_date: '2026-07-06',
      due_date: '2026-07-08',
    });
    const wp2 = await createTestWp({
      project_id: proj.id,
      subject: `GanttTwo_${tag}`,
      start_date: '2026-07-09',
      due_date: '2026-07-13',
    });

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto(`/projects/${proj.identifier}/gantt`);
    const gantt = authPage.getByTestId('gantt-chart');
    await expect(gantt).toBeVisible();
    await expect(gantt).toContainText(wp1.subject);
    await expect(gantt).toContainText(wp2.subject);

    await switchLanguage(authPage, 'en');
    await assertNoMissingI18nKeys(authPage);

    await switchLanguage(authPage, 'zh-HK');
    await expect(gantt).toBeVisible();
    await assertNoMissingI18nKeys(authPage);

    await switchLanguage(authPage, 'en');
    expect(pageErrors).toEqual([]);
  });

  test('interactive Gantt bar drag / duration update persists new start_date and due_date across reload @tier1 @F17', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ganttdrag');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const wp = await createTestWp({
      project_id: proj.id,
      subject: `DragGantt_${tag}`,
      start_date: '2026-07-06',
      due_date: '2026-07-08',
      schedule_manually: true,
    });

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto(`/projects/${proj.identifier}/gantt`);
    const gantt = authPage.getByTestId('gantt-chart');
    await expect(gantt).toBeVisible();

    await dragGanttBarAndWaitPatch(authPage, wp.id, 90);
    const after = await adminApi.getWorkPackage(wp.id);

    expect(after.start_date).not.toBe('2026-07-06');
    expect(after.due_date).toBeTruthy();

    await authPage.reload();
    await expect(gantt).toBeVisible();
    const persisted = await adminApi.getWorkPackage(wp.id);
    expect(persisted.start_date).toBe(after.start_date);
    expect(persisted.due_date).toBe(after.due_date);
    expect(pageErrors).toEqual([]);
  });

  test('precedes and follows dependency relations render connector arrows in gantt-chart @tier1 @F17', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ganttrel');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const wp1 = await createTestWp({
      project_id: proj.id,
      subject: `Pred_${tag}`,
      start_date: '2026-07-01',
      due_date: '2026-07-03',
    });
    const wp2 = await createTestWp({
      project_id: proj.id,
      subject: `Succ_${tag}`,
      start_date: '2026-07-06',
      due_date: '2026-07-08',
    });

    const rel = await adminApi.createRelation(wp1.id, {
      to_id: wp2.id,
      relation_type: 'precedes',
      lag: 1,
    });
    expect(rel.relation_type).toBe('precedes');

    const [rel1, rel2] = await Promise.all([
      adminApi.listRelations(wp1.id),
      adminApi.listRelations(wp2.id),
    ]);
    expect(rel1.some((r) => String(r.to_id) === String(wp2.id))).toBe(true);
    expect(rel2.length).toBeGreaterThanOrEqual(1);

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto(`/projects/${proj.identifier}/gantt`);
    const gantt = authPage.getByTestId('gantt-chart');
    await expect(gantt).toBeVisible();

    const arrows = gantt.locator(
      '[data-testid*="dependency"], [data-testid*="relation"], [data-testid*="arrow"], svg.dependency-layer path, svg[data-layer*="dep"] path, g[class*="dep"] path',
    );
    await expect(arrows.first()).toBeVisible();
    expect(await arrows.count()).toBeGreaterThanOrEqual(1);
    expect(pageErrors).toEqual([]);
  });

  test('auto-scheduling (schedule_manually false) propagates precedes lag across working days @tier1 @F17', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('autosched');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });

    await withDefaultWorkingDays(adminApi, async () => {
      const wp1 = await createTestWp({
        project_id: proj.id,
        subject: `AutoPred_${tag}`,
        start_date: '2026-07-06',
        due_date: '2026-07-07',
        schedule_manually: true,
      });
      const wp2 = await createTestWp({
        project_id: proj.id,
        subject: `AutoSucc_${tag}`,
        start_date: '2026-07-08',
        due_date: '2026-07-10',
        schedule_manually: false,
      });

      await adminApi.createRelation(wp1.id, {
        to_id: wp2.id,
        relation_type: 'precedes',
        lag: 2,
      });

      await adminApi.updateWorkPackage(wp1.id, {
        start_date: '2026-07-08',
        due_date: '2026-07-09',
      });

      const updatedWp2 = await adminApi.getWorkPackage(wp2.id);
      expect(updatedWp2.start_date).toBeTruthy();
      if (updatedWp2.start_date) {
        expect(updatedWp2.start_date > '2026-07-09').toBe(true);
        expect(updatedWp2.start_date >= '2026-07-13').toBe(true);
        const dayOfWeek = new Date(`${updatedWp2.start_date}T00:00:00Z`).getUTCDay();
        expect([0, 6]).not.toContain(dayOfWeek);
      }
      expect(updatedWp2.due_date).toBeTruthy();
      if (updatedWp2.start_date && updatedWp2.due_date) {
        expect(updatedWp2.due_date >= updatedWp2.start_date).toBe(true);
      }
    });
  });

  test('auto-scheduled parent work package rolls up min start_date and max due_date from children @tier1 @F17', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('rollup');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });

    const parent = await createTestWp({
      project_id: proj.id,
      subject: `Parent_${tag}`,
      schedule_manually: false,
    });
    await createTestWp({
      project_id: proj.id,
      parent_id: parent.id,
      subject: `ChildA_${tag}`,
      start_date: '2026-08-03',
      due_date: '2026-08-05',
    });
    const childB = await createTestWp({
      project_id: proj.id,
      parent_id: parent.id,
      subject: `ChildB_${tag}`,
      start_date: '2026-08-10',
      due_date: '2026-08-14',
    });

    const parentAfterCreate = await adminApi.getWorkPackage(parent.id);
    expect(parentAfterCreate.start_date).toBe('2026-08-03');
    expect(parentAfterCreate.due_date).toBe('2026-08-14');

    await adminApi.updateWorkPackage(childB.id, { due_date: '2026-08-21' });
    const parentAfterExtend = await adminApi.getWorkPackage(parent.id);
    expect(parentAfterExtend.start_date).toBe('2026-08-03');
    expect(parentAfterExtend.due_date).toBe('2026-08-21');

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));
    await authPage.goto(`/projects/${proj.identifier}/gantt`);
    const gantt = authPage.getByTestId('gantt-chart');
    await expect(gantt).toBeVisible();
    await expect(gantt).toContainText(parent.subject);
    expect(pageErrors).toEqual([]);
  });

  test('free historical Baseline comparison via timestamps (oneWeekAgo@00:00 and ISO-8601 UTC) and gantt-baseline-toggle @tier1 @F17', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('baseline');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const wp = await createTestWp({
      project_id: proj.id,
      subject: `BaselineWP_${tag}`,
      start_date: '2026-09-01',
      due_date: '2026-09-03',
    });

    const tBaseline = await captureServerMidpointIso(adminApi, wp.id);
    await new Promise((resolve) => setTimeout(resolve, 1_100));

    await adminApi.updateWorkPackage(wp.id, {
      start_date: '2026-09-07',
      due_date: '2026-09-11',
    });

    const raw = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      timestamps: `oneWeekAgo@00:00,${tBaseline}`,
    });
    const serialized = JSON.stringify(raw);
    expect(serialized).toContain('2026-09-07');
    expect(serialized).toContain('2026-09-11');
    expect(serialized).toContain('2026-09-01');
    expect(serialized).toContain('2026-09-03');

    const journals = await adminApi.listJournals(wp.id);
    expect(journals.length).toBeGreaterThanOrEqual(2);

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto(`/projects/${proj.identifier}/gantt`);
    await expect(authPage.getByTestId('gantt-chart')).toBeVisible();
    const toggle = authPage.getByTestId('gantt-baseline-toggle');
    await expect(toggle).toBeVisible();

    await switchLanguage(authPage, 'en');
    await toggle.click();
    await assertNoMissingI18nKeys(authPage);

    await switchLanguage(authPage, 'zh-HK');
    await toggle.click();
    await assertNoMissingI18nKeys(authPage);
    await switchLanguage(authPage, 'en');
    expect(pageErrors).toEqual([]);
  });

  test('creating or updating a work package with due_date before start_date returns 422 @tier2 @F17', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('baddate');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });

    const createBadRes = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: {
        project_id: proj.id,
        subject: `BadDates_${tag}`,
        start_date: '2026-10-10',
        due_date: '2026-10-05',
      },
    });
    expect([400, 422]).toContain(createBadRes.status);

    const validWp = await createTestWp({
      project_id: proj.id,
      subject: `ValidDates_${tag}`,
      start_date: '2026-10-05',
      due_date: '2026-10-10',
    });

    const patchBadRes = await adminApi.rawRequest(
      'PATCH',
      `/api/v1/work-packages/${encodeURIComponent(String(validWp.id))}`,
      { body: { due_date: '2026-10-01' } },
    );
    expect([400, 422]).toContain(patchBadRes.status);

    const persisted = await adminApi.getWorkPackage(validWp.id);
    expect(persisted.start_date).toBe('2026-10-05');
    expect(persisted.due_date).toBe('2026-10-10');
  });

  test('circular precedes dependency (direct 2-node and transitive 3-node cycle) returns 422 @tier2 @F17', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('cycle');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const a = await createTestWp({ project_id: proj.id, subject: `A_${tag}` });
    const b = await createTestWp({ project_id: proj.id, subject: `B_${tag}` });
    const c = await createTestWp({ project_id: proj.id, subject: `C_${tag}` });

    await adminApi.createRelation(a.id, { to_id: b.id, relation_type: 'precedes' });
    await adminApi.createRelation(b.id, { to_id: c.id, relation_type: 'precedes' });

    const directCycle = await adminApi.rawRequest(
      'POST',
      `/api/v1/work-packages/${encodeURIComponent(String(b.id))}/relations`,
      { body: { to_id: a.id, relation_type: 'precedes' } },
    );
    expect([400, 409, 422]).toContain(directCycle.status);

    const transitiveCycle = await adminApi.rawRequest(
      'POST',
      `/api/v1/work-packages/${encodeURIComponent(String(c.id))}/relations`,
      { body: { to_id: a.id, relation_type: 'precedes' } },
    );
    expect([400, 409, 422]).toContain(transitiveCycle.status);

    const cRelations = await adminApi.listRelations(c.id);
    expect(
      cRelations.some(
        (r) => String(r.to_id) === String(a.id) && r.relation_type === 'precedes',
      ),
    ).toBe(false);
  });

  test('baseline queries with >2 timestamps or invalid timestamp string return 400 or 422 @tier2 @F17', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });

    const tooManyRes = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: {
        project_id: proj.id,
        timestamps: 'oneWeekAgo@00:00,oneMonthAgo@00:00,2026-01-01T00:00:00Z',
      },
    });
    expect([400, 422]).toContain(tooManyRes.status);

    const garbageRes = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, timestamps: 'not-a-timestamp' },
    });
    expect([400, 422]).toContain(garbageRes.status);

    const invalidIsoRes = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, timestamps: '2026-13-45T99:99:99Z' },
    });
    expect([400, 422]).toContain(invalidIsoRes.status);
  });

  test('ignore_non_working_days true vs false controls lag calculation over weekend and non_working_days holiday @tier2 @F17', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ignnwd');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const holidayDate = '2026-11-09';

    await withDefaultWorkingDays(adminApi, async () => {
      let holidayId: IdParam | null = null;
      try {
        const existing = await adminApi.listNonWorkingDays();
        const preexisting = existing.find((d) => d.date.startsWith(holidayDate));
        if (!preexisting) {
          const created = await adminApi.createNonWorkingDay({
            name: `Holiday_${tag}`,
            date: holidayDate,
          });
          holidayId = created.id;
        }

        const pred = await createTestWp({
          project_id: proj.id,
          subject: `Pred_${tag}`,
          start_date: '2026-11-05',
          due_date: '2026-11-06',
          schedule_manually: true,
        });

        const succWorking = await createTestWp({
          project_id: proj.id,
          subject: `SuccWork_${tag}`,
          start_date: '2026-11-09',
          due_date: '2026-11-10',
          schedule_manually: false,
          ignore_non_working_days: false,
        });

        const succCalendar = await createTestWp({
          project_id: proj.id,
          subject: `SuccCal_${tag}`,
          start_date: '2026-11-07',
          due_date: '2026-11-08',
          schedule_manually: false,
          ignore_non_working_days: true,
        });

        await adminApi.createRelation(pred.id, {
          to_id: succWorking.id,
          relation_type: 'precedes',
          lag: 1,
        });
        await adminApi.createRelation(pred.id, {
          to_id: succCalendar.id,
          relation_type: 'precedes',
          lag: 1,
        });

        const [wAfter, cAfter]: [WorkPackageDto, WorkPackageDto] = await Promise.all([
          adminApi.getWorkPackage(succWorking.id),
          adminApi.getWorkPackage(succCalendar.id),
        ]);

        expect(wAfter.start_date).toBeTruthy();
        expect(cAfter.start_date).toBeTruthy();
        if (wAfter.start_date && cAfter.start_date) {
          expect(wAfter.start_date >= '2026-11-10').toBe(true);
          expect(cAfter.start_date < wAfter.start_date).toBe(true);
        }
      } finally {
        if (holidayId !== null) {
          await adminApi.deleteNonWorkingDay(holidayId).catch(() => undefined);
        }
      }
    });
  });

  test('undated work packages (null dates) and half-open dates render cleanly in gantt-chart without crash @tier2 @F17', async ({
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('halfopen');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const wpNull = await createTestWp({
      project_id: proj.id,
      subject: `NullDates_${tag}`,
      start_date: null,
      due_date: null,
    });
    const wpStartOnly = await createTestWp({
      project_id: proj.id,
      subject: `StartOnly_${tag}`,
      start_date: '2026-11-02',
      due_date: null,
    });
    const wpDueOnly = await createTestWp({
      project_id: proj.id,
      subject: `DueOnly_${tag}`,
      start_date: null,
      due_date: '2026-11-05',
    });

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto(`/projects/${proj.identifier}/gantt`);
    const gantt = authPage.getByTestId('gantt-chart');
    await expect(gantt).toBeVisible();
    await expect(gantt).toContainText(wpNull.subject);
    await expect(gantt).toContainText(wpStartOnly.subject);
    await expect(gantt).toContainText(wpDueOnly.subject);
    await assertNoMissingI18nKeys(authPage);
    expect(pageErrors).toEqual([]);
  });

  test('read-only project member cannot PATCH Gantt dates or create relations (403) and sees read-only gantt-chart @tier2 @F17', async ({
    adminApi,
    browser,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ganttro');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const wp1 = await createTestWp({
      project_id: proj.id,
      subject: `Ro1_${tag}`,
      start_date: '2026-11-16',
      due_date: '2026-11-18',
    });
    const wp2 = await createTestWp({
      project_id: proj.id,
      subject: `Ro2_${tag}`,
      start_date: '2026-11-19',
      due_date: '2026-11-20',
    });

    const password = 'ViewerUser123!';
    let userId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let membershipId: IdParam | null = null;
    let context: BrowserContext | null = null;

    try {
      const user = await adminApi.createUser({
        login: `viewer_${tag}`,
        email: `viewer_${tag}@openhelm.local`,
        password,
        first_name: 'Gantt',
        last_name: 'Viewer',
        admin: false,
        active: true,
      });
      userId = user.id;
      const role = await adminApi.createRole({
        name: `GanttRO_${tag}`,
        permissions: ['view_project', 'view_work_packages'],
      });
      roleId = role.id;
      const membership = await adminApi.createProjectMembership(proj.id, {
        user_id: user.id,
        role_ids: [role.id],
      });
      membershipId = membership.id;

      const viewerClient = new OpenHelmApiClient();
      await loginViaApi(viewerClient, { login: user.login, password });

      const patchRes = await viewerClient.rawRequest(
        'PATCH',
        `/api/v1/work-packages/${encodeURIComponent(String(wp1.id))}`,
        { body: { start_date: '2026-12-01', due_date: '2026-12-05' } },
      );
      expect(patchRes.status).toBe(403);

      const relRes = await viewerClient.rawRequest(
        'POST',
        `/api/v1/work-packages/${encodeURIComponent(String(wp1.id))}/relations`,
        { body: { to_id: wp2.id, relation_type: 'precedes' } },
      );
      expect(relRes.status).toBe(403);

      context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on('pageerror', (err) => pageErrors.push(err.message));

      await loginViaUi(page, { login: user.login, password });
      await page.goto(`/projects/${proj.identifier}/gantt`);
      await expect(page.getByTestId('gantt-chart')).toBeVisible();
      expect(pageErrors).toEqual([]);

      const unchanged = await adminApi.getWorkPackage(wp1.id);
      expect(unchanged.start_date).toBe('2026-11-16');
      expect(unchanged.due_date).toBe('2026-11-18');
    } finally {
      if (context) await context.close().catch(() => undefined);
      if (membershipId !== null) {
        await adminApi.deleteProjectMembership(proj.id, membershipId).catch(() => undefined);
      }
      if (roleId !== null) await adminApi.deleteRole(roleId).catch(() => undefined);
      if (userId !== null) await adminApi.deleteUser(userId).catch(() => undefined);
    }
  });
});
