import {
  type IdParam,
  type OpenHelmApiClient,
  type SprintDto,
} from '../../helpers/api';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';

function getSprintEndDate(sprint: SprintDto): string | null {
  const raw = sprint.end_date ?? sprint['finish_date'];
  return typeof raw === 'string' ? raw : null;
}

function extractBurndownPoints(series: unknown): number[] {
  if (!Array.isArray(series)) {
    return [];
  }
  const values: number[] = [];
  for (const item of series) {
    if (typeof item === 'number' && !Number.isNaN(item)) {
      values.push(item);
      continue;
    }
    if (item && typeof item === 'object' && !Array.isArray(item)) {
      const obj = item as Record<string, unknown>;
      for (const key of ['remaining', 'points', 'story_points', 'value', 'y', 'actual']) {
        const candidate = obj[key];
        if (typeof candidate === 'number' && !Number.isNaN(candidate)) {
          values.push(candidate);
          break;
        }
      }
    }
  }
  return values;
}

function unique2091HolidayDate(): string {
  const day = 10 + Math.floor(Math.random() * 18); // 2091-07-10 .. 2091-07-27 (inside 07-01..07-31)
  return `2091-07-${String(day).padStart(2, '0')}`;
}

async function ensureClosedAndOpenStatuses(adminApi: OpenHelmApiClient, tag: string): Promise<{
  openStatusId: IdParam;
  closedStatusId: IdParam;
  cleanup: () => Promise<void>;
}> {
  const existing = await adminApi.listStatuses();
  const foundOpen = existing.find((s) => s.is_closed === false);
  const foundClosed = existing.find((s) => s.is_closed === true);

  let createdOpenId: IdParam | null = null;
  let createdClosedId: IdParam | null = null;

  const openStatus =
    foundOpen ??
    (await (async () => {
      const s = await adminApi.createStatus({ name: `Open_${tag}`, is_closed: false });
      createdOpenId = s.id;
      return s;
    })());

  const closedStatus =
    foundClosed ??
    (await (async () => {
      const s = await adminApi.createStatus({ name: `Closed_${tag}`, is_closed: true });
      createdClosedId = s.id;
      return s;
    })());

  return {
    openStatusId: openStatus.id,
    closedStatusId: closedStatus.id,
    cleanup: async () => {
      if (createdClosedId !== null) await adminApi.deleteStatus(createdClosedId).catch(() => undefined);
      if (createdOpenId !== null) await adminApi.deleteStatus(createdOpenId).catch(() => undefined);
    },
  };
}

test.describe('F19: Backlogs & Multi-Active Sprints + Burndown', () => {
  test('Sprint CRUD, Sprint Goal, and start/complete lifecycle via API and Backlogs UI @tier1 @F19', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('sprint');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    let sprintId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const sprint = await adminApi.createSprint(proj.id, {
        name: `Sprint_${tag}`,
        goal: `Initial goal ${tag}`,
        start_date: '2026-10-01',
        end_date: '2026-10-14',
      });
      sprintId = sprint.id;
      expect(sprint.name).toBe(`Sprint_${tag}`);
      expect(getSprintEndDate(sprint)).toBe('2026-10-14');

      const list = await adminApi.listSprints(proj.id);
      expect(list.some((s) => String(s.id) === String(sprint.id))).toBe(true);

      const updatedGoal = `Updated goal ${tag}`;
      const updated = await adminApi.updateSprint(sprint.id, { goal: updatedGoal });
      expect(updated.goal).toBe(updatedGoal);

      const started = await adminApi.startSprint(sprint.id);
      expect(started.status).toBe('active');

      await authPage.goto(`/projects/${proj.identifier}/backlogs`);
      await expect(authPage.locator('body')).toContainText(sprint.name);
      await expect(authPage.locator('body')).toContainText(updatedGoal);

      await switchLanguage(authPage, 'en');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'zh-HK');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');

      await adminApi.completeSprint(sprint.id, {});
      const afterComplete = (await adminApi.listSprints(proj.id)).find(
        (s) => String(s.id) === String(sprint.id),
      );
      expect(afterComplete).toBeDefined();
      expect(afterComplete?.status).toMatch(/^(closed|completed)$/i);
      expect(pageErrors).toEqual([]);
    } finally {
      if (sprintId !== null) await adminApi.deleteSprint(sprintId).catch(() => undefined);
    }
  });

  test('Multiple concurrent active sprints per project operate independently @tier1 @F19', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('multiactive');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    let sprintAId: IdParam | null = null;
    let sprintBId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const sprintA = await adminApi.createSprint(proj.id, {
        name: `ActiveA_${tag}`,
        goal: 'Stream A',
        start_date: '2026-10-01',
        end_date: '2026-10-14',
      });
      sprintAId = sprintA.id;
      const sprintB = await adminApi.createSprint(proj.id, {
        name: `ActiveB_${tag}`,
        goal: 'Stream B',
        start_date: '2026-10-05',
        end_date: '2026-10-18',
      });
      sprintBId = sprintB.id;

      const startedA = await adminApi.startSprint(sprintA.id);
      const startedB = await adminApi.startSprint(sprintB.id);
      expect(startedA.status).toBe('active');
      expect(startedB.status).toBe('active');

      const wpA = await createTestWp({
        project_id: proj.id,
        sprint_id: sprintA.id,
        story_points: 5,
        subject: `WpA_${tag}`,
      });
      const wpB = await createTestWp({
        project_id: proj.id,
        sprint_id: sprintB.id,
        story_points: 8,
        subject: `WpB_${tag}`,
      });

      const sprints = await adminApi.listSprints(proj.id);
      const activeIds = sprints.filter((s) => s.status === 'active').map((s) => String(s.id));
      expect(activeIds).toContain(String(sprintA.id));
      expect(activeIds).toContain(String(sprintB.id));

      const fetchedA = await adminApi.getWorkPackage(wpA.id);
      const fetchedB = await adminApi.getWorkPackage(wpB.id);
      expect(String(fetchedA.sprint_id)).toBe(String(sprintA.id));
      expect(String(fetchedB.sprint_id)).toBe(String(sprintB.id));

      await authPage.goto(`/projects/${proj.identifier}/backlogs`);
      await expect(authPage.locator('body')).toContainText(sprintA.name);
      await expect(authPage.locator('body')).toContainText(sprintB.name);
      await expect(authPage.locator('body')).toContainText(wpA.subject);
      await expect(authPage.locator('body')).toContainText(wpB.subject);
      expect(pageErrors).toEqual([]);
    } finally {
      if (sprintBId !== null) await adminApi.deleteSprint(sprintBId).catch(() => undefined);
      if (sprintAId !== null) await adminApi.deleteSprint(sprintAId).catch(() => undefined);
    }
  });

  test('Backlog ordering (position) via PUT /api/v1/projects/:id/backlog and Backlogs UI @tier1 @F19', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('backlogord');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });

    const wp1 = await createTestWp({ project_id: proj.id, sprint_id: null, subject: `BL1_${tag}` });
    const wp2 = await createTestWp({ project_id: proj.id, sprint_id: null, subject: `BL2_${tag}` });
    const wp3 = await createTestWp({ project_id: proj.id, sprint_id: null, subject: `BL3_${tag}` });

    await adminApi.updateBacklogOrder(proj.id, {
      work_package_id: wp3.id,
      ordered_ids: [wp3.id, wp1.id, wp2.id],
    });

    const ordered = await adminApi.getBacklog(proj.id);
    const orderedIds = ordered.map((w) => String(w.id));
    const idx3 = orderedIds.indexOf(String(wp3.id));
    const idx1 = orderedIds.indexOf(String(wp1.id));
    const idx2 = orderedIds.indexOf(String(wp2.id));
    expect(idx3).toBeGreaterThanOrEqual(0);
    expect(idx3).toBeLessThan(idx1);
    expect(idx1).toBeLessThan(idx2);

    const p3 = ordered[idx3]?.position;
    const p1 = ordered[idx1]?.position;
    const p2 = ordered[idx2]?.position;
    expect(typeof p3).toBe('number');
    expect(typeof p1).toBe('number');
    expect(typeof p2).toBe('number');
    if (typeof p3 !== 'number' || typeof p1 !== 'number' || typeof p2 !== 'number') {
      throw new Error('Expected numeric position fields on ordered backlog work packages');
    }
    expect(p3).toBeLessThan(p1);
    expect(p1).toBeLessThan(p2);

    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));
    await authPage.goto(`/projects/${proj.identifier}/backlogs`);
    await expect(authPage.locator('body')).toContainText(wp3.subject);
    await expect(authPage.locator('body')).toContainText(wp1.subject);
    await expect(authPage.locator('body')).toContainText(wp2.subject);
    const bodyText = await authPage.locator('body').innerText();
    expect(bodyText.indexOf(wp3.subject)).toBeGreaterThanOrEqual(0);
    expect(bodyText.indexOf(wp3.subject)).toBeLessThan(bodyText.indexOf(wp1.subject));
    expect(bodyText.indexOf(wp1.subject)).toBeLessThan(bodyText.indexOf(wp2.subject));
    expect(pageErrors).toEqual([]);
  });

  test('Story points assignment, aggregation, and sprint completion carryover @tier1 @F19', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('carryover');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    const statuses = await ensureClosedAndOpenStatuses(adminApi, tag);
    let s1Id: IdParam | null = null;
    let s2Id: IdParam | null = null;

    try {
      const sprint1 = await adminApi.createSprint(proj.id, {
        name: `S1_${tag}`,
        start_date: '2026-10-01',
        end_date: '2026-10-10',
      });
      s1Id = sprint1.id;
      const sprint2 = await adminApi.createSprint(proj.id, {
        name: `S2_${tag}`,
        start_date: '2026-10-12',
        end_date: '2026-10-22',
      });
      s2Id = sprint2.id;

      await adminApi.startSprint(sprint1.id);

      const wpDone = await createTestWp({
        project_id: proj.id,
        sprint_id: sprint1.id,
        status_id: statuses.closedStatusId,
        story_points: 3,
        subject: `DoneSP_${tag}`,
      });
      const wpOpen = await createTestWp({
        project_id: proj.id,
        sprint_id: sprint1.id,
        status_id: statuses.openStatusId,
        story_points: 5,
        subject: `OpenSP_${tag}`,
      });

      await adminApi.completeSprint(sprint1.id, {
        move_incomplete_to_sprint_id: sprint2.id,
      });

      const s1After = (await adminApi.listSprints(proj.id)).find(
        (s) => String(s.id) === String(sprint1.id),
      );
      expect(s1After?.status).toMatch(/^(closed|completed)$/i);

      const openAfter = await adminApi.getWorkPackage(wpOpen.id);
      const doneAfter = await adminApi.getWorkPackage(wpDone.id);
      expect(String(openAfter.sprint_id)).toBe(String(sprint2.id));
      expect(openAfter.story_points).toBe(5);
      expect(String(doneAfter.sprint_id)).toBe(String(sprint1.id));
      expect(doneAfter.story_points).toBe(3);
    } finally {
      if (s2Id !== null) await adminApi.deleteSprint(s2Id).catch(() => undefined);
      if (s1Id !== null) await adminApi.deleteSprint(s1Id).catch(() => undefined);
      await statuses.cleanup();
    }
  });

  test('Sprint Burndown API returns remaining, guideline, projection, and non_working_intervals @tier1 @F19', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('burndown');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    const statuses = await ensureClosedAndOpenStatuses(adminApi, tag);
    const holidayDate = unique2091HolidayDate();
    let holidayId: IdParam | null = null;
    let sprintId: IdParam | null = null;

    try {
      const existingNwd = (await adminApi.listNonWorkingDays()).find((d) =>
        d.date.startsWith(holidayDate),
      );
      if (!existingNwd) {
        const created = await adminApi.createNonWorkingDay({
          name: `SprintHoliday_${tag}`,
          date: holidayDate,
        });
        holidayId = created.id;
      }

      const sprint = await adminApi.createSprint(proj.id, {
        name: `BurnSprint_${tag}`,
        start_date: '2091-07-01',
        end_date: '2091-07-31',
      });
      sprintId = sprint.id;

      const wp5 = await createTestWp({
        project_id: proj.id,
        sprint_id: sprint.id,
        status_id: statuses.openStatusId,
        story_points: 5,
        subject: `Burn5_${tag}`,
      });
      await createTestWp({
        project_id: proj.id,
        sprint_id: sprint.id,
        status_id: statuses.openStatusId,
        story_points: 8,
        subject: `Burn8_${tag}`,
      });

      await adminApi.startSprint(sprint.id);

      const burndownBefore = await adminApi.getSprintBurndown(sprint.id);
      const remainingBefore = extractBurndownPoints(burndownBefore['remaining']);
      expect(remainingBefore.length).toBeGreaterThanOrEqual(1);
      expect(remainingBefore[remainingBefore.length - 1]).toBe(13);

      await adminApi.updateWorkPackage(wp5.id, { status_id: statuses.closedStatusId });

      const burndown = await adminApi.getSprintBurndown(sprint.id);
      expect(Array.isArray(burndown['remaining'])).toBe(true);
      expect(Array.isArray(burndown['guideline'])).toBe(true);
      expect(burndown['projection']).toBeDefined();
      expect(Array.isArray(burndown['non_working_intervals'])).toBe(true);

      const nwi = burndown['non_working_intervals'];
      if (Array.isArray(nwi)) {
        expect(nwi.length).toBeGreaterThanOrEqual(1);
      }

      const remainingAfter = extractBurndownPoints(burndown['remaining']);
      expect(remainingAfter.length).toBeGreaterThanOrEqual(1);
      expect(remainingAfter[remainingAfter.length - 1]).toBe(8);
      if (remainingAfter.length >= 2 && remainingAfter[0] !== remainingAfter[remainingAfter.length - 1]) {
        expect(remainingAfter[0]).toBe(13);
      }
    } finally {
      if (sprintId !== null) await adminApi.deleteSprint(sprintId).catch(() => undefined);
      if (holidayId !== null) await adminApi.deleteNonWorkingDay(holidayId).catch(() => undefined);
      await statuses.cleanup();
    }
  });

  test('Sprint Burndown chart ([data-testid="sprint-burndown-chart"]) renders on Backlogs UI in en and zh-HK @tier1 @F19', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('burnui');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    let sprintId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const sprint = await adminApi.createSprint(proj.id, {
        name: `ChartSprint_${tag}`,
        start_date: '2026-10-01',
        end_date: '2026-10-14',
      });
      sprintId = sprint.id;
      await adminApi.startSprint(sprint.id);
      await createTestWp({
        project_id: proj.id,
        sprint_id: sprint.id,
        story_points: 8,
        subject: `ChartWP_${tag}`,
      });

      await authPage.goto(`/projects/${proj.identifier}/backlogs`);
      const chart = authPage.getByTestId('sprint-burndown-chart');
      await expect(chart).toBeVisible();
      const box = await chart.boundingBox();
      expect(box).not.toBeNull();
      expect((box?.width ?? 0) > 0 && (box?.height ?? 0) > 0).toBe(true);

      await switchLanguage(authPage, 'en');
      await assertNoMissingI18nKeys(authPage);

      await switchLanguage(authPage, 'zh-HK');
      await expect(chart).toBeVisible();
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');
      expect(pageErrors).toEqual([]);
    } finally {
      if (sprintId !== null) await adminApi.deleteSprint(sprintId).catch(() => undefined);
    }
  });

  test('Starting sprint without start_date or end_date/finish_date is rejected with 422 @tier2 @F19', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('nodates');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    let s1Id: IdParam | null = null;
    let s2Id: IdParam | null = null;

    try {
      const s1 = await adminApi.createSprint(proj.id, { name: `NoDates_${tag}` });
      s1Id = s1.id;
      const s2 = await adminApi.createSprint(proj.id, {
        name: `OnlyStart_${tag}`,
        start_date: '2026-12-01',
      });
      s2Id = s2.id;

      const res1 = await adminApi.rawRequest(
        'POST',
        `/api/v1/sprints/${encodeURIComponent(String(s1.id))}/start`,
        { body: {} },
      );
      expect([400, 422]).toContain(res1.status);

      const res2 = await adminApi.rawRequest(
        'POST',
        `/api/v1/sprints/${encodeURIComponent(String(s2.id))}/start`,
        { body: {} },
      );
      expect([400, 422]).toContain(res2.status);

      const sprints = await adminApi.listSprints(proj.id);
      const found1 = sprints.find((s) => String(s.id) === String(s1.id));
      const found2 = sprints.find((s) => String(s.id) === String(s2.id));
      expect(found1?.status).not.toBe('active');
      expect(found2?.status).not.toBe('active');
    } finally {
      if (s2Id !== null) await adminApi.deleteSprint(s2Id).catch(() => undefined);
      if (s1Id !== null) await adminApi.deleteSprint(s1Id).catch(() => undefined);
    }
  });

  test('Sprint with end_date/finish_date earlier than start_date is rejected with 422 @tier2 @F19', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('invdates');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    let validId: IdParam | null = null;

    try {
      const createBad = await adminApi.rawRequest(
        'POST',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/sprints`,
        {
          body: {
            name: `BadRange_${tag}`,
            start_date: '2026-12-15',
            end_date: '2026-12-01',
          },
        },
      );
      expect([400, 422]).toContain(createBad.status);

      const valid = await adminApi.createSprint(proj.id, {
        name: `ValidRange_${tag}`,
        start_date: '2026-12-01',
        end_date: '2026-12-15',
      });
      validId = valid.id;

      const patchBad = await adminApi.rawRequest(
        'PATCH',
        `/api/v1/sprints/${encodeURIComponent(String(valid.id))}`,
        { body: { start_date: '2026-12-15', end_date: '2026-12-01' } },
      );
      expect([400, 422]).toContain(patchBad.status);

      const fetched = (await adminApi.listSprints(proj.id)).find(
        (s) => String(s.id) === String(valid.id),
      );
      expect(fetched?.start_date).toBe('2026-12-01');
      expect(getSprintEndDate(fetched ?? valid)).toBe('2026-12-15');
    } finally {
      if (validId !== null) await adminApi.deleteSprint(validId).catch(() => undefined);
    }
  });

  test('Work Package XOR constraint rejects simultaneous non-null backlog_bucket_id and sprint_id with 422 @tier2 @F19', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('xor');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    let sprintId: IdParam | null = null;

    try {
      const sprint = await adminApi.createSprint(proj.id, {
        name: `XorSprint_${tag}`,
        start_date: '2026-12-01',
        end_date: '2026-12-14',
      });
      sprintId = sprint.id;

      const wp = await createTestWp({
        project_id: proj.id,
        sprint_id: null,
        subject: `XorValid_${tag}`,
      });

      const postXor = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
        body: {
          project_id: proj.id,
          subject: `XorBadPost_${tag}`,
          sprint_id: sprint.id,
          backlog_bucket_id: 1,
        },
      });
      expect([400, 422]).toContain(postXor.status);

      const patchXor = await adminApi.rawRequest(
        'PATCH',
        `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}`,
        {
          body: {
            sprint_id: sprint.id,
            backlog_bucket_id: 1,
          },
        },
      );
      expect([400, 422]).toContain(patchXor.status);

      const after = await adminApi.getWorkPackage(wp.id);
      const hasBoth =
        after.sprint_id !== null &&
        after.sprint_id !== undefined &&
        after['backlog_bucket_id'] !== null &&
        after['backlog_bucket_id'] !== undefined;
      expect(hasBoth).toBe(false);
    } finally {
      if (sprintId !== null) await adminApi.deleteSprint(sprintId).catch(() => undefined);
    }
  });

  test('Negative story_points on create and update is rejected with 422 @tier2 @F19', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('negsp');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    const wp = await createTestWp({
      project_id: proj.id,
      story_points: 3,
      subject: `ValidSP_${tag}`,
    });

    const postBad = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: {
        project_id: proj.id,
        subject: `NegSP_${tag}`,
        story_points: -5,
      },
    });
    expect([400, 422]).toContain(postBad.status);

    const patchBad = await adminApi.rawRequest(
      'PATCH',
      `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}`,
      { body: { story_points: -1 } },
    );
    expect([400, 422]).toContain(patchBad.status);

    const persisted = await adminApi.getWorkPackage(wp.id);
    expect(persisted.story_points).toBe(3);
  });

  test('Completing an unstarted or already-completed sprint is rejected with 409 or 422 @tier2 @F19', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('compstate');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    let sprintId: IdParam | null = null;

    try {
      const sprint = await adminApi.createSprint(proj.id, {
        name: `StateSprint_${tag}`,
        start_date: '2026-12-01',
        end_date: '2026-12-14',
      });
      sprintId = sprint.id;

      const unstartedRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/sprints/${encodeURIComponent(String(sprint.id))}/complete`,
        { body: {} },
      );
      expect([409, 422]).toContain(unstartedRes.status);

      await adminApi.startSprint(sprint.id);
      await adminApi.completeSprint(sprint.id, {});

      const repeatRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/sprints/${encodeURIComponent(String(sprint.id))}/complete`,
        { body: {} },
      );
      expect([409, 422]).toContain(repeatRes.status);
    } finally {
      if (sprintId !== null) await adminApi.deleteSprint(sprintId).catch(() => undefined);
    }
  });

  test('Invalid backlog reorder (non-existent WP ID, cross-project WP ID, invalid sprint_id) is rejected and duplicate ordered_ids deduplicates @tier2 @F19', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('badbl');
    const proj1 = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });
    const proj2 = await createTestProject({ modules: ['work_package_tracking', 'backlogs'] });

    const wp1 = await createTestWp({ project_id: proj1.id, subject: `P1_${tag}` });
    const wp2 = await createTestWp({ project_id: proj2.id, subject: `P2_${tag}` });

    const nonexistentRes = await adminApi.rawRequest(
      'PUT',
      `/api/v1/projects/${encodeURIComponent(String(proj1.id))}/backlog`,
      { body: { work_package_id: 999999999, ordered_ids: [999999999] } },
    );
    expect([400, 404, 422]).toContain(nonexistentRes.status);

    const crossProjRes = await adminApi.rawRequest(
      'PUT',
      `/api/v1/projects/${encodeURIComponent(String(proj1.id))}/backlog`,
      { body: { work_package_id: wp2.id, ordered_ids: [wp2.id] } },
    );
    expect([400, 404, 422]).toContain(crossProjRes.status);

    const badSprintRes = await adminApi.rawRequest(
      'PUT',
      `/api/v1/projects/${encodeURIComponent(String(proj1.id))}/backlog`,
      { body: { work_package_id: wp1.id, sprint_id: 999999999, ordered_ids: [wp1.id] } },
    );
    expect([400, 404, 422]).toContain(badSprintRes.status);

    const dupRes = await adminApi.rawRequest(
      'PUT',
      `/api/v1/projects/${encodeURIComponent(String(proj1.id))}/backlog`,
      { body: { work_package_id: wp1.id, ordered_ids: [wp1.id, wp1.id] } },
    );
    expect(dupRes.status).toBe(200);

    const bl1 = await adminApi.getBacklog(proj1.id);
    expect(bl1.filter((w) => String(w.id) === String(wp1.id))).toHaveLength(1);
    expect(bl1.some((w) => String(w.id) === String(wp2.id))).toBe(false);
  });
});
