import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import type { Page } from '@playwright/test';
import {
  type AdminUserDto,
  type IdParam,
  OpenHelmApiClient,
  type RoleDto,
} from '../../helpers/api';
import { loginViaApi } from '../../helpers/auth';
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

async function pickUnusedFutureDate(adminApi: OpenHelmApiClient, year: number): Promise<string> {
  const existing = await adminApi.listNonWorkingDays();
  const taken = new Set(existing.map((d) => d.date.slice(0, 10)));
  for (let attempt = 0; attempt < 30; attempt += 1) {
    const candidate = uniqueFutureDate(year);
    if (!taken.has(candidate)) {
      return candidate;
    }
  }
  const fallback = uniqueFutureDate(year);
  const collision = existing.find((d) => d.date.startsWith(fallback));
  if (collision) {
    await adminApi.deleteNonWorkingDay(collision.id).catch(() => undefined);
  }
  return fallback;
}

function localIsoDateOffset(base: Date, offsetDays: number): string {
  const d = new Date(base.getFullYear(), base.getMonth(), base.getDate() + offsetDays);
  return `${String(d.getFullYear()).padStart(4, '0')}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

function currentWeekMondayOffset(base: Date): number {
  const isoWd = base.getDay() === 0 ? 7 : base.getDay();
  return -(isoWd - 1);
}

function uniqueFutureDate(year: number): string {
  const month = 1 + Math.floor(Math.random() * 12);
  const day = 1 + Math.floor(Math.random() * 27);
  return `${year}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')}`;
}

async function createProjectMember(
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
  const password = 'PlannerUser123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: prefix,
    last_name: 'Planner',
    display_name: `${prefix} ${suffix}`,
    admin: false,
    active: true,
  });
  const role: RoleDto = await adminApi.createRole({
    name: `PlannerRole_${suffix}`,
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

async function dragElementToTargetAndWaitPatch(
  page: Page,
  wpId: IdParam,
  sourceSelector: string,
  targetSelector: string,
): Promise<void> {
  const src = page.locator(sourceSelector).first();
  const dst = page.locator(targetSelector).first();
  await expect(src).toBeVisible();
  await expect(dst).toBeVisible();
  const patchPromise = page.waitForResponse(
    (res) =>
      res.request().method() === 'PATCH' &&
      res.url().includes(`/api/v1/work-packages/${encodeURIComponent(String(wpId))}`),
    { timeout: 10_000 },
  );
  await src.dragTo(dst);
  const patchRes = await patchPromise;
  expect(patchRes.ok()).toBe(true);
}

test.describe('F20: Calendar & Team Planner + Working Days', () => {
  test('Admin working weekdays configuration (GET/PUT /api/v1/admin/working-days) and /admin/working-days UI in en and zh-HK @tier1 @F20', async ({
    adminApi,
    authPage,
  }) => {
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await withWorkingDaysLock(async () => {
      const orig = await adminApi.getWorkingDays();
      try {
        const updated = await adminApi.updateWorkingDays({
          working_days: [1, 2, 3, 4, 5, 6],
        });
        expect(updated.working_days).toEqual([1, 2, 3, 4, 5, 6]);

        const fetched = await adminApi.getWorkingDays();
        expect(fetched.working_days).toEqual([1, 2, 3, 4, 5, 6]);
      } finally {
        await adminApi.updateWorkingDays({ working_days: orig.working_days }).catch(() => undefined);
      }
    });

    await authPage.goto('/admin/working-days');
    await expect(authPage.locator('body')).toBeVisible();

    await switchLanguage(authPage, 'en');
    await assertNoMissingI18nKeys(authPage);

    await switchLanguage(authPage, 'zh-HK');
    await assertNoMissingI18nKeys(authPage);
    await switchLanguage(authPage, 'en');

    expect(pageErrors).toEqual([]);
  });

  test('Admin non_working_days holidays CRUD (/api/v1/admin/non-working-days) and UI display @tier1 @F20', async ({
    adminApi,
    authPage,
    uniqueId,
  }) => {
    const tag = uniqueId('holiday');
    const holidayName = `Holiday_${tag}`;
    const date = await pickUnusedFutureDate(adminApi, 2094);
    let holidayId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const created = await adminApi.createNonWorkingDay({ name: holidayName, date });
      holidayId = created.id;
      expect(created.name).toBe(holidayName);
      expect(created.date.startsWith(date)).toBe(true);

      const list = await adminApi.listNonWorkingDays();
      expect(list.some((d) => String(d.id) === String(created.id))).toBe(true);

      await authPage.goto('/admin/working-days');
      await switchLanguage(authPage, 'en');
      await expect(authPage.locator('body')).toContainText(holidayName);
      await assertNoMissingI18nKeys(authPage);

      await switchLanguage(authPage, 'zh-HK');
      await expect(authPage.locator('body')).toContainText(holidayName);
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');

      await adminApi.deleteNonWorkingDay(created.id);
      holidayId = null;

      const listAfter = await adminApi.listNonWorkingDays();
      expect(listAfter.some((d) => String(d.id) === String(created.id))).toBe(false);
      expect(pageErrors).toEqual([]);
    } finally {
      if (holidayId !== null) await adminApi.deleteNonWorkingDay(holidayId).catch(() => undefined);
    }
  });

  test('Calendar grid (/projects/:id/calendar and /calendar) displays scheduled Work Packages and non-working days @tier1 @F20', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('cal');
    const today = new Date();
    const startDate = localIsoDateOffset(today, 0);
    const dueDate = localIsoDateOffset(today, 2);
    const currentMonthPrefix = startDate.slice(0, 7);

    const proj = await createTestProject({
      modules: ['work_package_tracking', 'calendar'],
    });
    const wp = await createTestWp({
      project_id: proj.id,
      subject: `CalEvent_${tag}`,
      start_date: startDate,
      due_date: dueDate,
    });

    let holidayId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const existingNwd = await adminApi.listNonWorkingDays();
      const takenDates = new Set(existingNwd.map((d) => d.date.slice(0, 10)));
      const isWeekday = (isoDate: string): boolean => {
        const dayOfWeek = new Date(`${isoDate}T00:00:00Z`).getUTCDay();
        return dayOfWeek >= 1 && dayOfWeek <= 5;
      };
      let holidayDate = localIsoDateOffset(today, 1);
      if (
        !holidayDate.startsWith(currentMonthPrefix) ||
        takenDates.has(holidayDate) ||
        !isWeekday(holidayDate)
      ) {
        let pickedWeekday: string | null = null;
        let pickedAny: string | null = null;
        for (let day = 1; day <= 28; day += 1) {
          const candidate = `${currentMonthPrefix}-${String(day).padStart(2, '0')}`;
          if (!takenDates.has(candidate)) {
            pickedAny ??= candidate;
            if (isWeekday(candidate)) {
              pickedWeekday = candidate;
              break;
            }
          }
        }
        holidayDate = pickedWeekday ?? pickedAny ?? holidayDate;
      }
      const holidayName = `CalHoliday_${tag}`;
      const holiday = await adminApi.createNonWorkingDay({ name: holidayName, date: holidayDate });
      holidayId = holiday.id;

      const holidayDateSelector = [
        `[data-testid="calendar-day-${holidayDate}"]`,
        `[data-date="${holidayDate}"][data-non-working="true"]`,
        `[data-date="${holidayDate}"].non-working`,
        `[data-date="${holidayDate}"][class*="non-working"]`,
        `[data-date="${holidayDate}"][class*="holiday"]`,
        `[data-date="${holidayDate}"] [data-non-working="true"]`,
        `[data-date="${holidayDate}"] .non-working`,
        `[data-date="${holidayDate}"] [class*="non-working"]`,
        `[data-date="${holidayDate}"] [class*="holiday"]`,
      ].join(', ');

      await authPage.goto(`/projects/${proj.identifier}/calendar`);
      const projectCal = authPage.locator('[role="grid"], [data-testid*="calendar"], main').first();
      await expect(projectCal).toBeVisible();
      await expect(projectCal).toContainText(wp.subject);
      const projHolidayMarker = projectCal
        .locator(holidayDateSelector)
        .or(projectCal.getByText(holidayName))
        .first();
      await expect(projHolidayMarker).toBeVisible();

      await switchLanguage(authPage, 'zh-HK');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');
      await assertNoMissingI18nKeys(authPage);

      await authPage.goto('/calendar');
      const globalCal = authPage.locator('[role="grid"], [data-testid*="calendar"], main').first();
      await expect(globalCal).toBeVisible();
      await expect(globalCal).toContainText(wp.subject);
      const globalHolidayMarker = globalCal
        .locator(holidayDateSelector)
        .or(globalCal.getByText(holidayName))
        .first();
      await expect(globalHolidayMarker).toBeVisible();
      expect(pageErrors).toEqual([]);
    } finally {
      if (holidayId !== null) await adminApi.deleteNonWorkingDay(holidayId).catch(() => undefined);
    }
  });

  test('Team Planner (/projects/:id/team-planner) renders assignee rows across weekly and monthly views @tier1 @F20', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tpview');
    const today = new Date();
    const mondayOffset = currentWeekMondayOffset(today);
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'team_planner'],
    });
    const perms = ['view_project', 'view_work_packages', 'edit_work_packages'];

    let mA: Awaited<ReturnType<typeof createProjectMember>> | null = null;
    let mB: Awaited<ReturnType<typeof createProjectMember>> | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      mA = await createProjectMember(adminApi, proj.id, `TpA_${tag}`, perms);
      mB = await createProjectMember(adminApi, proj.id, `TpB_${tag}`, perms);

      const wpA = await createTestWp({
        project_id: proj.id,
        assigned_to_id: mA.user.id,
        start_date: localIsoDateOffset(today, mondayOffset),
        due_date: localIsoDateOffset(today, mondayOffset + 1),
        subject: `TpTaskA_${tag}`,
      });
      const wpB = await createTestWp({
        project_id: proj.id,
        assigned_to_id: mB.user.id,
        start_date: localIsoDateOffset(today, mondayOffset + 1),
        due_date: localIsoDateOffset(today, mondayOffset + 2),
        subject: `TpTaskB_${tag}`,
      });

      await authPage.goto(`/projects/${proj.identifier}/team-planner`);
      const planner = authPage.locator('[data-testid*="team-planner"], [role="grid"], main').first();
      await expect(planner).toBeVisible();
      await expect(authPage.getByTestId(`team-planner-row-${mA.user.id}`)).toBeVisible();
      await expect(authPage.getByTestId(`team-planner-row-${mB.user.id}`)).toBeVisible();
      await expect(planner).toContainText(wpA.subject);
      await expect(planner).toContainText(wpB.subject);

      const monthBtn = authPage
        .locator('[data-testid="team-planner-mode-month"]')
        .or(authPage.getByRole('button', { name: /month|月/i }))
        .first();
      await expect(monthBtn).toBeVisible();
      await monthBtn.click();
      await expect(planner).toBeVisible();

      const weekBtn = authPage
        .locator('[data-testid="team-planner-mode-week"]')
        .or(authPage.getByRole('button', { name: /week|週/i }))
        .first();
      await expect(weekBtn).toBeVisible();
      await weekBtn.click();
      await expect(planner).toBeVisible();

      await switchLanguage(authPage, 'zh-HK');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');
      await assertNoMissingI18nKeys(authPage);
      expect(pageErrors).toEqual([]);
    } finally {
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

  test('Team Planner drag-reschedule updates Work Package start_date and due_date persistently @tier1 @F20', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tpresched');
    const today = new Date();
    const isoWd = today.getDay() === 0 ? 7 : today.getDay();
    const mondayOffset = -(isoWd - 1);
    const localIso = (offsetDays: number): string => {
      const d = new Date(today.getFullYear(), today.getMonth(), today.getDate() + offsetDays);
      return `${String(d.getFullYear()).padStart(4, '0')}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    };
    const origStart = localIso(mondayOffset);
    const origDue = localIso(mondayOffset + 1);
    const nextStart = localIso(mondayOffset + 2);

    const proj = await createTestProject({
      modules: ['work_package_tracking', 'team_planner'],
    });
    let member: Awaited<ReturnType<typeof createProjectMember>> | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      member = await createProjectMember(adminApi, proj.id, `Resched_${tag}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
      ]);
      const wp = await createTestWp({
        project_id: proj.id,
        assigned_to_id: member.user.id,
        start_date: origStart,
        due_date: origDue,
        subject: `ReschedWP_${tag}`,
      });

      await authPage.goto(`/projects/${proj.identifier}/team-planner`);
      await expect(authPage.locator('body')).toContainText(wp.subject);

      await dragElementToTargetAndWaitPatch(
        authPage,
        wp.id,
        `[data-testid="team-planner-card-${wp.id}"], [data-wp-id="${wp.id}"], [data-testid*="wp-${wp.id}"]`,
        `[data-testid="team-planner-cell-${member.user.id}-${nextStart}"], [data-date="${nextStart}"], [data-testid="day-${nextStart}"]`,
      );
      const after = await adminApi.getWorkPackage(wp.id);

      expect(after.start_date).toBeTruthy();
      expect(after.due_date).toBeTruthy();
      expect(after.start_date).not.toBe(origStart);
      expect(String(after.due_date) >= String(after.start_date)).toBe(true);

      await authPage.reload();
      await expect(authPage.locator('body')).toContainText(wp.subject);
      const persisted = await adminApi.getWorkPackage(wp.id);
      expect(persisted.start_date).toBe(after.start_date);
      expect(persisted.due_date).toBe(after.due_date);
      expect(pageErrors).toEqual([]);
    } finally {
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });

  test('Team Planner drag-reassign changes Work Package assigned_to_id between assignee rows @tier1 @F20', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tpreassign');
    const today = new Date();
    const mondayOffset = currentWeekMondayOffset(today);
    const startDate = localIsoDateOffset(today, mondayOffset);
    const dueDate = localIsoDateOffset(today, mondayOffset + 1);

    const proj = await createTestProject({
      modules: ['work_package_tracking', 'team_planner'],
    });
    const perms = ['view_project', 'view_work_packages', 'edit_work_packages'];
    let mA: Awaited<ReturnType<typeof createProjectMember>> | null = null;
    let mB: Awaited<ReturnType<typeof createProjectMember>> | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      mA = await createProjectMember(adminApi, proj.id, `ReA_${tag}`, perms);
      mB = await createProjectMember(adminApi, proj.id, `ReB_${tag}`, perms);

      const wp = await createTestWp({
        project_id: proj.id,
        assigned_to_id: mA.user.id,
        start_date: startDate,
        due_date: dueDate,
        subject: `ReassignWP_${tag}`,
      });

      await authPage.goto(`/projects/${proj.identifier}/team-planner`);
      await expect(authPage.locator('body')).toContainText(wp.subject);

      await dragElementToTargetAndWaitPatch(
        authPage,
        wp.id,
        `[data-testid="team-planner-card-${wp.id}"], [data-wp-id="${wp.id}"], [data-testid*="wp-${wp.id}"]`,
        `[data-testid="team-planner-cell-${mB.user.id}-${startDate}"], [data-testid="team-planner-row-${mB.user.id}"], [data-user-id="${mB.user.id}"]`,
      );
      const after = await adminApi.getWorkPackage(wp.id);

      expect(String(after.assigned_to_id)).toBe(String(mB.user.id));
      await authPage.reload();
      await expect(authPage.locator('body')).toContainText(wp.subject);
      expect(String((await adminApi.getWorkPackage(wp.id)).assigned_to_id)).toBe(
        String(mB.user.id),
      );
      expect(pageErrors).toEqual([]);
    } finally {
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

  test('Invalid ISO weekday (0, 8, or negative) on PUT /api/v1/admin/working-days is rejected with 422 @tier2 @F20', async ({
    adminApi,
  }) => {
    await withWorkingDaysLock(async () => {
      const orig = await adminApi.getWorkingDays();
      try {
        for (const badDays of [
          [0, 1, 2],
          [1, 8],
          [-1, 5],
        ]) {
          const res = await adminApi.rawRequest('PUT', '/api/v1/admin/working-days', {
            body: { working_days: badDays },
          });
          expect([400, 422]).toContain(res.status);
        }

        const after = await adminApi.getWorkingDays();
        expect(after.working_days).toEqual(orig.working_days);
      } finally {
        await adminApi.updateWorkingDays({ working_days: orig.working_days }).catch(() => undefined);
      }
    });
  });

  test('Duplicate non_working_days date is rejected with 409 or 422 @tier2 @F20', async ({
    adminApi,
    uniqueId,
  }) => {
    const tag = uniqueId('dupnwd');
    const date = await pickUnusedFutureDate(adminApi, 2095);
    let createdId: IdParam | null = null;

    try {
      const created = await adminApi.createNonWorkingDay({ name: `First_${tag}`, date });
      createdId = created.id;

      const dupRes = await adminApi.rawRequest('POST', '/api/v1/admin/non-working-days', {
        body: { name: `Dup_${tag}`, date },
      });
      expect([409, 422]).toContain(dupRes.status);

      const list = await adminApi.listNonWorkingDays();
      const matches = list.filter((d) => d.date.startsWith(date));
      expect(matches.length).toBe(1);
    } finally {
      if (createdId !== null) await adminApi.deleteNonWorkingDay(createdId).catch(() => undefined);
    }
  });

  test('Empty working_days array on PUT /api/v1/admin/working-days is rejected with 422 @tier2 @F20', async ({
    adminApi,
  }) => {
    await withWorkingDaysLock(async () => {
      const orig = await adminApi.getWorkingDays();
      try {
        const res = await adminApi.rawRequest('PUT', '/api/v1/admin/working-days', {
          body: { working_days: [] },
        });
        expect([400, 422]).toContain(res.status);

        const after = await adminApi.getWorkingDays();
        expect(after.working_days.length).toBeGreaterThan(0);
        expect(after.working_days).toEqual(orig.working_days);
      } finally {
        await adminApi.updateWorkingDays({ working_days: orig.working_days }).catch(() => undefined);
      }
    });
  });

  test('Team Planner / Work Package reschedule violating due_date >= start_date is rejected with 422 @tier2 @F20', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tpbad');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'team_planner'] });
    const wp = await createTestWp({
      project_id: proj.id,
      subject: `TpValid_${tag}`,
      start_date: '2026-12-08',
      due_date: '2026-12-10',
    });

    const badRes = await adminApi.rawRequest(
      'PATCH',
      `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}`,
      { body: { start_date: '2026-12-15', due_date: '2026-12-10' } },
    );
    expect([400, 422]).toContain(badRes.status);

    const after = await adminApi.getWorkPackage(wp.id);
    expect(after.start_date).toBe('2026-12-08');
    expect(after.due_date).toBe('2026-12-10');
  });

  test('Non-admin user mutating working-days or non-working-days receives 403 Forbidden @tier2 @F20', async ({
    adminApi,
    uniqueId,
  }) => {
    const tag = uniqueId('nwd403');
    const password = 'NonAdmin123!';
    let userId: IdParam | null = null;

    try {
      const user = await adminApi.createUser({
        login: `nwduser_${tag}`,
        email: `nwduser_${tag}@openhelm.local`,
        password,
        first_name: 'Regular',
        last_name: 'Planner',
        admin: false,
        active: true,
      });
      userId = user.id;

      const userClient = new OpenHelmApiClient();
      await loginViaApi(userClient, { login: user.login, password });

      const putWd = await userClient.rawRequest('PUT', '/api/v1/admin/working-days', {
        body: { working_days: [1, 2, 3, 4, 5] },
      });
      expect(putWd.status).toBe(403);

      const postNwd = await userClient.rawRequest('POST', '/api/v1/admin/non-working-days', {
        body: { name: `Hack_${tag}`, date: '2096-03-15' },
      });
      expect(postNwd.status).toBe(403);

      const delNwd = await userClient.rawRequest('DELETE', '/api/v1/admin/non-working-days/1');
      expect(delNwd.status).toBe(403);
    } finally {
      if (userId !== null) await adminApi.deleteUser(userId).catch(() => undefined);
    }
  });

  test('Calendar & Team Planner boundary: unassigned WPs and null or out-of-range dates do not crash UI @tier2 @F20', async ({
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('calbnd');
    const today = new Date();
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'calendar', 'team_planner'],
    });

    await createTestWp({
      project_id: proj.id,
      assigned_to_id: null,
      start_date: localIsoDateOffset(today, 0),
      due_date: localIsoDateOffset(today, 1),
      subject: `Unassigned_${tag}`,
    });
    await createTestWp({
      project_id: proj.id,
      assigned_to_id: null,
      start_date: null,
      due_date: null,
      subject: `NoDates_${tag}`,
    });
    const outOfRange = await createTestWp({
      project_id: proj.id,
      start_date: '2099-01-10',
      due_date: '2099-01-12',
      subject: `OutOfRange_${tag}`,
    });

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    await authPage.goto(`/projects/${proj.identifier}/calendar`);
    await expect(authPage.locator('body')).toBeVisible();
    await expect(authPage.locator('body')).toContainText(`Unassigned_${tag}`);
    await expect(authPage.locator(`text=${outOfRange.subject}`)).toHaveCount(0);
    await assertNoMissingI18nKeys(authPage);

    await authPage.goto(`/projects/${proj.identifier}/team-planner`);
    await expect(authPage.locator('body')).toBeVisible();
    await expect(authPage.locator('body')).toContainText(`Unassigned_${tag}`);
    await expect(authPage.locator(`text=${outOfRange.subject}`)).toHaveCount(0);
    await assertNoMissingI18nKeys(authPage);

    expect(pageErrors).toEqual([]);
  });
});
