import {
  type AdminUserDto,
  type IdParam,
  type JsonObject,
  OpenHelmApiClient,
  type RoleDto,
  unwrapList,
} from '../../helpers/api';
import { loginViaApi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';

interface ScopedUser {
  user: AdminUserDto;
  password: string;
  client: OpenHelmApiClient;
  roleId: IdParam;
  membershipId: IdParam;
}

async function createScopedUser(
  adminApi: OpenHelmApiClient,
  projectId: IdParam,
  prefix: string,
  permissions: string[],
): Promise<ScopedUser> {
  const suffix = `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
  const password = 'TimeCost123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: prefix,
    last_name: 'TimeCost',
    display_name: `${prefix} ${suffix}`,
    admin: false,
    active: true,
  });
  const role: RoleDto = await adminApi.createRole({
    name: `TcRole_${suffix}`,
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

async function ensureActivity(
  adminApi: OpenHelmApiClient,
  projectId: IdParam,
  name: string,
): Promise<{ id: IdParam; created: boolean }> {
  for (const path of [
    `/api/v1/projects/${encodeURIComponent(String(projectId))}/activities`,
    '/api/v1/activities',
    '/api/v1/admin/activities',
  ]) {
    const res = await adminApi.rawRequest('GET', path);
    if (res.ok && res.json) {
      const items = unwrapList<JsonObject>(res.json as JsonObject[]);
      const firstActive = items.find((a) => a['active'] !== false && a['id'] !== undefined) ?? items[0];
      const id = firstActive?.['id'];
      if (typeof id === 'number' || typeof id === 'string') {
        return { id, created: false };
      }
    }
  }

  for (const path of [
    `/api/v1/projects/${encodeURIComponent(String(projectId))}/activities`,
    '/api/v1/admin/activities',
  ]) {
    const res = await adminApi.rawRequest('POST', path, {
      body: { name, active: true },
    });
    if (res.ok && res.json && typeof res.json === 'object') {
      const obj = res.json as JsonObject;
      const id = obj['id'];
      if (typeof id === 'number' || typeof id === 'string') {
        return { id, created: true };
      }
    }
  }

  throw new Error('Unable to discover or create a time entry activity');
}

function extractDefinedNumericCost(entry: JsonObject): number | null {
  const candidates = [entry['overridden_costs'], entry['cost'], entry['computed_cost']];
  for (const val of candidates) {
    if (typeof val === 'number' && !Number.isNaN(val)) return val;
    if (typeof val === 'string' && val.trim().length > 0 && !Number.isNaN(Number(val))) {
      return Number(val);
    }
  }
  return null;
}

function extractNumericCost(entry: JsonObject): number {
  return extractDefinedNumericCost(entry) ?? 0;
}

test.describe('F22: Time & Costs', () => {
  test('log manual time entry via [data-testid="time-entry-form"] with hours, spent_on, and activity persists in API and UI @tier1 @F22', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('timeman');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `TimeWP_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `Dev_${tag}`);
    const comment = `Manual time log ${tag}`;
    let entryId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      await authPage.goto(`/projects/${proj.identifier}/time-costs`);
      const form = authPage.getByTestId('time-entry-form');
      await expect(form).toBeVisible();

      const hoursInput = form
        .locator('[data-testid="time-entry-hours-input"], input[name="teHours"], input[name="hours"], input[type="number"]')
        .first();
      const dateInput = form
        .locator('input[name="teSpentOn"], input[name="spent_on"], input[type="date"]')
        .first();
      const commentInput = form
        .locator('input[name="teComments"], input[name="comments"], textarea[name="comments"], input[type="text"]')
        .first();
      const wpSelect = form
        .locator('p-select[name="teWpId"], select[name="work_package_id"]')
        .first();
      const actSelect = form
        .locator('p-select[name="teActivityId"], select[name="activity_id"]')
        .first();

      await expect(hoursInput).toBeVisible();
      await hoursInput.fill('2.5');
      let filledDate = false;
      if (await dateInput.isVisible().catch(() => false)) {
        await dateInput.fill('2026-12-01');
        filledDate = true;
      }
      if (await wpSelect.isVisible().catch(() => false)) {
        const wpTag = await wpSelect.evaluate((el) => el.tagName.toLowerCase());
        if (wpTag === 'select') {
          await wpSelect.selectOption(String(wp.id));
        } else {
          await wpSelect.click();
          const wpOption = authPage
            .locator('[role="option"], .p-select-option')
            .filter({ hasText: wp.subject })
            .first();
          await expect(wpOption).toBeVisible();
          await wpOption.click();
        }
      }
      if (await actSelect.isVisible().catch(() => false)) {
        const actTag = await actSelect.evaluate((el) => el.tagName.toLowerCase());
        if (actTag === 'select') {
          await actSelect.selectOption(String(act.id));
        } else {
          await actSelect.click();
          const actOption = authPage.locator('[role="option"], .p-select-option').first();
          await expect(actOption).toBeVisible();
          await actOption.click();
        }
      }
      await expect(commentInput).toBeVisible();
      await commentInput.fill(comment);

      const submitBtn = form
        .locator('[data-testid="time-entry-submit-btn"], button[type="submit"]')
        .first();
      await expect(submitBtn).toBeVisible();
      const [createRes] = await Promise.all([
        authPage.waitForResponse(
          (res) =>
            res.request().method() === 'POST' && res.url().includes('/api/v1/time-entries'),
          { timeout: 10_000 },
        ),
        submitBtn.click(),
      ]);
      expect(createRes.ok()).toBe(true);

      const entries = await adminApi.listTimeEntries({ project_id: proj.id });
      const found = entries.find((e) => (e.comments ?? '').includes(comment));
      expect(found).toBeDefined();
      if (!found) {
        throw new Error(`Expected UI-submitted time entry with comment "${comment}" to persist`);
      }
      entryId = found.id;
      expect(found.hours).toBe(2.5);
      if (filledDate) {
        expect(found.spent_on.startsWith('2026-12-01')).toBe(true);
      } else {
        expect(found.spent_on).toBeTruthy();
      }

      await authPage.reload();
      await expect(authPage.locator('body')).toContainText('2.5');
      expect(pageErrors).toEqual([]);
    } finally {
      if (entryId !== null) await adminApi.deleteTimeEntry(entryId).catch(() => undefined);
    }
  });

  test('start and stop ongoing timer (ongoing: true) records elapsed hours on time entry @tier1 @F22', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('timer');
    const today = new Date().toISOString().slice(0, 10);
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `TimerWP_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `TimerAct_${tag}`);
    let entryId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const started = await adminApi.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 0,
        spent_on: today,
        ongoing: true,
        comments: `Timer_${tag}`,
      });
      entryId = started.id;
      expect(started['ongoing']).toBe(true);

      await new Promise((resolve) => setTimeout(resolve, 2_000));

      const stopped = await adminApi.updateTimeEntry(started.id, {
        ongoing: false,
      });
      expect(stopped['ongoing']).toBe(false);
      expect(Number(stopped.hours)).toBeGreaterThan(0);

      const list = await adminApi.listTimeEntries({ project_id: proj.id });
      const persisted = list.find((e) => String(e.id) === String(started.id));
      expect(persisted).toBeDefined();
      expect(persisted?.['ongoing']).toBe(false);

      await authPage.goto(`/projects/${proj.identifier}/time-costs`);
      await expect(authPage.locator('body')).toContainText(`Timer_${tag}`);
      expect(pageErrors).toEqual([]);
    } finally {
      if (entryId !== null) await adminApi.deleteTimeEntry(entryId).catch(() => undefined);
    }
  });

  test('cost_types and cost_entries compute unit costs and render in Time & Costs view @tier1 @F22', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('costunit');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `CostWP_${tag}` });
    let costTypeId: IdParam | null = null;
    let rateId: IdParam | null = null;
    let costEntryId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const costType = await adminApi.createCostType({
        name: `CloudGPU_${tag}`,
        unit: 'hour',
        unit_plural: 'hours',
      });
      costTypeId = costType['id'] as IdParam;

      const rate = await adminApi.createCostRate(costTypeId, {
        rate: 50,
        valid_from: '2026-01-01',
      });
      rateId = (rate['id'] as IdParam | undefined) ?? null;

      const costEntry = await adminApi.createCostEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        cost_type_id: costTypeId,
        units: 4,
        spent_on: '2026-12-01',
        comments: `GPU_${tag}`,
      });
      costEntryId = costEntry.id;
      expect(costEntry.units).toBe(4);
      expect(extractNumericCost(costEntry)).toBe(200);

      const listed = await adminApi.listCostEntries({ project_id: proj.id });
      const fetched = listed.find((c) => String(c.id) === String(costEntry.id));
      expect(fetched).toBeDefined();
      if (fetched) expect(extractNumericCost(fetched)).toBe(200);

      await authPage.goto(`/projects/${proj.identifier}/time-costs`);
      await expect(authPage.locator('body')).toContainText(`GPU_${tag}`);
      await expect(authPage.locator('body')).toContainText('200');
      expect(pageErrors).toEqual([]);
    } finally {
      if (costEntryId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-entries/${encodeURIComponent(String(costEntryId))}`).catch(() => undefined);
      }
      if (rateId !== null && costTypeId !== null) {
        await adminApi.deleteCostRate(costTypeId, rateId).catch(() => undefined);
      }
      if (costTypeId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-types/${encodeURIComponent(String(costTypeId))}`).catch(() => undefined);
      }
    }
  });

  test('effective-dated hourly_rates apply project override over user default rate by valid_from @tier1 @F22', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('effrate');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `RateWP_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `RateAct_${tag}`);
    let member: ScopedUser | null = null;
    const rateIds: IdParam[] = [];
    const entryIds: IdParam[] = [];

    try {
      member = await createScopedUser(adminApi, proj.id, `RateUser_${tag}`, [
        'view_project',
        'view_work_packages',
        'log_time',
        'log_own_time',
        'view_time_entries',
        'view_own_time_entries',
      ]);

      const defaultRate = await adminApi.createHourlyRate({
        user_id: member.user.id,
        rate: 100,
        valid_from: '2026-01-01',
      });
      if (defaultRate['id'] !== undefined) rateIds.push(defaultRate['id'] as IdParam);

      const overrideRate = await adminApi.createHourlyRate({
        user_id: member.user.id,
        project_id: proj.id,
        rate: 180,
        valid_from: '2026-06-01',
      });
      if (overrideRate['id'] !== undefined) rateIds.push(overrideRate['id'] as IdParam);

      const earlyEntry = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 2,
        spent_on: '2026-03-15',
        comments: `Early_${tag}`,
      });
      entryIds.push(earlyEntry.id);

      const lateEntry = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 2,
        spent_on: '2026-07-15',
        comments: `Late_${tag}`,
      });
      entryIds.push(lateEntry.id);

      expect(extractNumericCost(earlyEntry)).toBe(200);
      expect(extractNumericCost(lateEntry)).toBe(360);

      const report = await adminApi.getTimeCostsReport({ project_id: proj.id });
      const reportStr = JSON.stringify(report);
      expect(reportStr).toContain('560');
    } finally {
      for (const id of entryIds) await adminApi.deleteTimeEntry(id).catch(() => undefined);
      for (const id of rateIds) {
        await adminApi.rawRequest('DELETE', `/api/v1/hourly-rates/${encodeURIComponent(String(id))}`).catch(() => undefined);
      }
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });

  test('overridden_costs overrides calculated hourly/unit cost in entries and time-costs report @tier1 @F22', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('override');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `OverrideWP_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `OverAct_${tag}`);
    const me = await adminApi.me();

    let timeId: IdParam | null = null;
    let costId: IdParam | null = null;
    let costTypeId: IdParam | null = null;
    const rateIds: IdParam[] = [];
    const costRateIds: IdParam[] = [];

    try {
      const userRate = await adminApi.createHourlyRate({
        user_id: me.id,
        project_id: proj.id,
        rate: 100,
        valid_from: '2026-01-01',
      });
      if (userRate['id'] !== undefined) rateIds.push(userRate['id'] as IdParam);

      const ct = await adminApi.createCostType({
        name: `Unit_${tag}`,
        unit: 'item',
        unit_plural: 'items',
      });
      costTypeId = ct['id'] as IdParam;
      const ctRate = await adminApi.createCostRate(costTypeId, {
        rate: 50,
        valid_from: '2026-01-01',
      });
      if (ctRate['id'] !== undefined) costRateIds.push(ctRate['id'] as IdParam);

      const timeEntry = await adminApi.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 3,
        spent_on: '2026-12-01',
        overridden_costs: 425,
        comments: `OverTime_${tag}`,
      });
      timeId = timeEntry.id;

      const costEntry = await adminApi.createCostEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        cost_type_id: costTypeId,
        units: 2,
        spent_on: '2026-12-01',
        overridden_costs: 99,
        comments: `OverCost_${tag}`,
      });
      costId = costEntry.id;

      expect(extractNumericCost(timeEntry)).toBe(425);
      expect(extractNumericCost(costEntry)).toBe(99);

      const report = await adminApi.getTimeCostsReport({ project_id: proj.id });
      const reportStr = JSON.stringify(report);
      expect(reportStr).toContain('524');
    } finally {
      if (costId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-entries/${encodeURIComponent(String(costId))}`).catch(() => undefined);
      }
      if (timeId !== null) await adminApi.deleteTimeEntry(timeId).catch(() => undefined);
      if (costTypeId !== null) {
        for (const id of costRateIds) {
          await adminApi.deleteCostRate(costTypeId, id).catch(() => undefined);
        }
      }
      for (const id of rateIds) {
        await adminApi.rawRequest('DELETE', `/api/v1/hourly-rates/${encodeURIComponent(String(id))}`).catch(() => undefined);
      }
      if (costTypeId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-types/${encodeURIComponent(String(costTypeId))}`).catch(() => undefined);
      }
    }
  });

  test('Time & Costs report API and bilingual UI (zh-HK / en) filter by project and date range without missing i18n keys @tier1 @F22', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tcreport');
    const projA = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const projB = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wpA = await createTestWp({ project_id: projA.id, subject: `RepA_${tag}` });
    const wpB = await createTestWp({ project_id: projB.id, subject: `RepB_${tag}` });
    const act = await ensureActivity(adminApi, projA.id, `RepAct_${tag}`);
    const entryIds: IdParam[] = [];
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const eNov = await adminApi.createTimeEntry({
        project_id: projA.id,
        work_package_id: wpA.id,
        activity_id: act.id,
        hours: 1.5,
        spent_on: '2026-11-01',
        comments: `Nov_${tag}`,
      });
      const eDec = await adminApi.createTimeEntry({
        project_id: projA.id,
        work_package_id: wpA.id,
        activity_id: act.id,
        hours: 4.5,
        spent_on: '2026-12-01',
        comments: `Dec_${tag}`,
      });
      const eOther = await adminApi.createTimeEntry({
        project_id: projB.id,
        work_package_id: wpB.id,
        activity_id: act.id,
        hours: 7.0,
        spent_on: '2026-12-01',
        comments: `Other_${tag}`,
      });
      entryIds.push(eNov.id, eDec.id, eOther.id);

      const report = await adminApi.getTimeCostsReport({
        project_id: projA.id,
        from: '2026-12-01',
        to: '2026-12-31',
      });
      const reportStr = JSON.stringify(report);
      expect(reportStr).toContain('4.5');
      expect(reportStr).not.toContain(`Other_${tag}`);

      await authPage.goto(`/projects/${projA.identifier}/time-costs`);
      await switchLanguage(authPage, 'zh-HK');
      await expect(authPage.locator('body')).toContainText(/工時|成本/);
      await assertNoMissingI18nKeys(authPage);

      await switchLanguage(authPage, 'en');
      await expect(authPage.locator('body')).toContainText(/Time|Costs/i);
      await assertNoMissingI18nKeys(authPage);
      expect(pageErrors).toEqual([]);
    } finally {
      for (const id of entryIds) await adminApi.deleteTimeEntry(id).catch(() => undefined);
    }
  });

  test('starting a second ongoing timer for the same user is rejected with 409 or 422 @tier2 @F22', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('duptimer');
    const today = new Date().toISOString().slice(0, 10);
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `DupTimerWP_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `DupAct_${tag}`);
    let member: ScopedUser | null = null;
    let firstId: IdParam | null = null;

    try {
      member = await createScopedUser(adminApi, proj.id, `TimerU_${tag}`, [
        'view_project',
        'view_work_packages',
        'log_own_time',
        'view_own_time_entries',
      ]);

      const first = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 0,
        spent_on: today,
        ongoing: true,
        comments: `First_${tag}`,
      });
      firstId = first.id;

      const secondRes = await member.client.rawRequest('POST', '/api/v1/time-entries', {
        body: {
          project_id: proj.id,
          work_package_id: wp.id,
          activity_id: act.id,
          hours: 0,
          spent_on: today,
          ongoing: true,
          comments: `Second_${tag}`,
        },
      });
      expect([409, 422]).toContain(secondRes.status);

      const userTimers = await adminApi.listTimeEntries({
        user_id: member.user.id,
        project_id: proj.id,
      });
      const activeTimers = userTimers.filter((t) => t['ongoing'] === true);
      expect(activeTimers.length).toBe(1);
    } finally {
      if (firstId !== null) await adminApi.deleteTimeEntry(firstId).catch(() => undefined);
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });

  test('negative hours on time entry and negative units on cost entry return 422 @tier2 @F22', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('negtime');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `NegWP_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `NegAct_${tag}`);
    let costTypeId: IdParam | null = null;

    try {
      const ct = await adminApi.createCostType({
        name: `NegCT_${tag}`,
        unit: 'unit',
        unit_plural: 'units',
      });
      costTypeId = ct['id'] as IdParam;

      const negTimeRes = await adminApi.rawRequest('POST', '/api/v1/time-entries', {
        body: {
          project_id: proj.id,
          work_package_id: wp.id,
          activity_id: act.id,
          hours: -2.5,
          spent_on: '2026-12-01',
        },
      });
      expect([400, 422]).toContain(negTimeRes.status);

      const negCostRes = await adminApi.rawRequest('POST', '/api/v1/cost-entries', {
        body: {
          project_id: proj.id,
          work_package_id: wp.id,
          cost_type_id: costTypeId,
          units: -3,
          spent_on: '2026-12-01',
        },
      });
      expect([400, 422]).toContain(negCostRes.status);
    } finally {
      if (costTypeId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-types/${encodeURIComponent(String(costTypeId))}`).catch(() => undefined);
      }
    }
  });

  test('effective-date rate boundary uses old/zero rate when spent_on < valid_from and new rate when spent_on === valid_from @tier2 @F22', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ratebnd');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `RateBnd_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `BndAct_${tag}`);
    let member: ScopedUser | null = null;
    const rateIds: IdParam[] = [];
    const entryIds: IdParam[] = [];

    try {
      member = await createScopedUser(adminApi, proj.id, `BndU_${tag}`, [
        'view_project',
        'view_work_packages',
        'log_own_time',
        'view_own_time_entries',
      ]);

      const r1 = await adminApi.createHourlyRate({
        user_id: member.user.id,
        project_id: proj.id,
        rate: 100,
        valid_from: '2026-05-01',
      });
      if (r1['id'] !== undefined) rateIds.push(r1['id'] as IdParam);

      const r2 = await adminApi.createHourlyRate({
        user_id: member.user.id,
        project_id: proj.id,
        rate: 250,
        valid_from: '2026-06-01',
      });
      if (r2['id'] !== undefined) rateIds.push(r2['id'] as IdParam);

      const eBefore = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 1,
        spent_on: '2026-04-30',
      });
      const eDayBefore = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 1,
        spent_on: '2026-05-31',
      });
      const eExact = await member.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 1,
        spent_on: '2026-06-01',
      });
      entryIds.push(eBefore.id, eDayBefore.id, eExact.id);

      expect(extractNumericCost(eBefore)).toBe(0);
      expect(extractNumericCost(eDayBefore)).toBe(100);
      expect(extractNumericCost(eExact)).toBe(250);
    } finally {
      for (const id of entryIds) await adminApi.deleteTimeEntry(id).catch(() => undefined);
      for (const id of rateIds) {
        await adminApi.rawRequest('DELETE', `/api/v1/hourly-rates/${encodeURIComponent(String(id))}`).catch(() => undefined);
      }
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });

  test('logging time against an inactive/disabled project activity returns 422 @tier2 @F22', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('inact');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `InactWP_${tag}` });

    const activeAct = await ensureActivity(adminApi, proj.id, `ActiveAct_${tag}`);
    const inactiveCreate = await adminApi.rawRequest(
      'POST',
      `/api/v1/projects/${encodeURIComponent(String(proj.id))}/activities`,
      { body: { name: `DisabledAct_${tag}`, active: false } },
    );

    let disabledActId: IdParam = activeAct.id;
    if (inactiveCreate.ok && inactiveCreate.json && typeof inactiveCreate.json === 'object') {
      const obj = inactiveCreate.json as JsonObject;
      if (typeof obj['id'] === 'number' || typeof obj['id'] === 'string') {
        disabledActId = obj['id'];
      }
    } else {
      const disableRes = await adminApi.rawRequest(
        'PATCH',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/activities/${encodeURIComponent(String(disabledActId))}`,
        { body: { active: false } },
      );
      expect(disableRes.ok).toBe(true);
    }

    let unexpectedEntryId: IdParam | null = null;
    try {
      const disabledRes = await adminApi.rawRequest('POST', '/api/v1/time-entries', {
        body: {
          project_id: proj.id,
          work_package_id: wp.id,
          activity_id: disabledActId,
          hours: 1,
          spent_on: '2026-12-01',
        },
      });
      if (disabledRes.ok && disabledRes.json && typeof disabledRes.json === 'object') {
        const obj = disabledRes.json as JsonObject;
        if (typeof obj['id'] === 'number' || typeof obj['id'] === 'string') {
          unexpectedEntryId = obj['id'];
        }
      }
      expect([400, 422]).toContain(disabledRes.status);
    } finally {
      if (unexpectedEntryId !== null) {
        await adminApi.deleteTimeEntry(unexpectedEntryId).catch(() => undefined);
      }
    }
  });

  test("RBAC blocks non-permitted user from viewing or editing other users' time entries and hourly rates (403) @tier2 @F22", async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tcrbac');
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'time_and_costs'],
      public: false,
    });
    const wp = await createTestWp({ project_id: proj.id, subject: `RbacWP_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `RbacAct_${tag}`);

    let userA: ScopedUser | null = null;
    let userB: ScopedUser | null = null;
    let outsiderId: IdParam | null = null;
    let bEntryId: IdParam | null = null;

    try {
      userA = await createScopedUser(adminApi, proj.id, `TcA_${tag}`, [
        'view_project',
        'view_work_packages',
        'log_own_time',
        'view_own_time_entries',
      ]);
      userB = await createScopedUser(adminApi, proj.id, `TcB_${tag}`, [
        'view_project',
        'view_work_packages',
        'log_own_time',
        'view_own_time_entries',
      ]);

      const bEntry = await userB.client.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 2,
        spent_on: '2026-12-01',
        comments: `PrivateB_${tag}`,
      });
      bEntryId = bEntry.id;

      const patchB = await userA.client.rawRequest(
        'PATCH',
        `/api/v1/time-entries/${encodeURIComponent(String(bEntry.id))}`,
        { body: { hours: 9 } },
      );
      expect(patchB.status).toBe(403);

      const postRate = await userA.client.rawRequest('POST', '/api/v1/hourly-rates', {
        body: { user_id: userA.user.id, project_id: proj.id, rate: 500, valid_from: '2026-01-01' },
      });
      expect(postRate.status).toBe(403);

      const getRates = await userA.client.rawRequest('GET', '/api/v1/hourly-rates', {
        query: { project_id: proj.id },
      });
      expect(getRates.status).toBe(403);

      const listAsA = await userA.client.listTimeEntries({ project_id: proj.id });
      expect(listAsA.some((e) => String(e.id) === String(bEntry.id))).toBe(false);

      const outPwd = 'Outsider123!';
      const outsider = await adminApi.createUser({
        login: `tc_out_${tag}`,
        email: `tc_out_${tag}@openhelm.local`,
        password: outPwd,
        first_name: 'Out',
        last_name: 'Sider',
        admin: false,
        active: true,
      });
      outsiderId = outsider.id;
      const outClient = new OpenHelmApiClient();
      await loginViaApi(outClient, { login: outsider.login, password: outPwd });

      const reportOut = await outClient.rawRequest('GET', '/api/v1/reports/time-costs', {
        query: { project_id: proj.id },
      });
      expect(reportOut.status).toBe(403);
    } finally {
      if (bEntryId !== null) await adminApi.deleteTimeEntry(bEntryId).catch(() => undefined);
      if (userA) {
        await adminApi.deleteProjectMembership(proj.id, userA.membershipId).catch(() => undefined);
        await adminApi.deleteRole(userA.roleId).catch(() => undefined);
        await adminApi.deleteUser(userA.user.id).catch(() => undefined);
      }
      if (userB) {
        await adminApi.deleteProjectMembership(proj.id, userB.membershipId).catch(() => undefined);
        await adminApi.deleteRole(userB.roleId).catch(() => undefined);
        await adminApi.deleteUser(userB.user.id).catch(() => undefined);
      }
      if (outsiderId !== null) await adminApi.deleteUser(outsiderId).catch(() => undefined);
    }
  });

  test('zero and extreme/overflow hours & units boundary behaves safely without 500 @tier2 @F22', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tcbnd');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `BndWP_${tag}` });
    const act = await ensureActivity(adminApi, proj.id, `BndAct_${tag}`);
    let costTypeId: IdParam | null = null;
    const rateIds: IdParam[] = [];
    const timeIds: IdParam[] = [];

    try {
      const ct = await adminApi.createCostType({
        name: `BndCT_${tag}`,
        unit: 'unit',
        unit_plural: 'units',
      });
      costTypeId = ct['id'] as IdParam;

      const rate = await adminApi.createHourlyRate({
        project_id: proj.id,
        rate: 100.5,
        valid_from: '2026-01-01',
      });
      if (rate['id'] !== undefined) rateIds.push(rate['id'] as IdParam);

      const zeroTime = await adminApi.rawRequest('POST', '/api/v1/time-entries', {
        body: {
          project_id: proj.id,
          work_package_id: wp.id,
          activity_id: act.id,
          hours: 0,
          spent_on: '2026-12-01',
          ongoing: false,
        },
      });
      expect(zeroTime.status).toBeLessThan(500);
      expect([200, 201, 400, 422]).toContain(zeroTime.status);

      const zeroCost = await adminApi.rawRequest('POST', '/api/v1/cost-entries', {
        body: {
          project_id: proj.id,
          work_package_id: wp.id,
          cost_type_id: costTypeId,
          units: 0,
          spent_on: '2026-12-01',
        },
      });
      expect(zeroCost.status).toBeLessThan(500);
      expect([200, 201, 400, 422]).toContain(zeroCost.status);

      const extremeTime = await adminApi.rawRequest('POST', '/api/v1/time-entries', {
        body: {
          project_id: proj.id,
          work_package_id: wp.id,
          activity_id: act.id,
          hours: 1_000_000_000,
          spent_on: '2026-12-01',
        },
      });
      expect(extremeTime.status).toBeLessThan(500);
      expect([200, 201, 400, 422]).toContain(extremeTime.status);

      const fractional = await adminApi.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: act.id,
        hours: 0.25,
        spent_on: '2026-12-01',
      });
      timeIds.push(fractional.id);
      const costVal = extractDefinedNumericCost(fractional);
      expect(costVal).not.toBeNull();
      if (costVal === null) {
        throw new Error('Expected computed numeric cost on fractional time entry (0.25 * 100.5)');
      }
      expect(costVal).toBeGreaterThanOrEqual(25.12);
      expect(costVal).toBeLessThanOrEqual(25.13);
    } finally {
      for (const id of timeIds) await adminApi.deleteTimeEntry(id).catch(() => undefined);
      for (const id of rateIds) {
        await adminApi.rawRequest('DELETE', `/api/v1/hourly-rates/${encodeURIComponent(String(id))}`).catch(() => undefined);
      }
      if (costTypeId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-types/${encodeURIComponent(String(costTypeId))}`).catch(() => undefined);
      }
    }
  });
});
