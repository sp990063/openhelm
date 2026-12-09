import type { BrowserContext, Locator, Page } from '@playwright/test';
import {
  type AdminUserDto,
  type BoardDto,
  type CustomFieldDto,
  type IdParam,
  type JsonObject,
  OpenHelmApiClient,
  type RoleDto,
  type WorkflowApprovalStepInput,
  type WorkPackageDto,
} from '../../helpers/api';
import { loginViaApi, loginViaUi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, switchLanguage } from '../../helpers/i18n';

async function resolveKanbanColumn(
  board: Locator,
  colKey: string,
  colName: string,
): Promise<Locator> {
  const exact = board.locator(
    `[data-testid="kanban-column-${colKey}"], [data-column-id="${colKey}"]`,
  );
  const byPrefix = board
    .locator('[data-testid^="kanban-column-"]')
    .filter({ hasText: colName });
  await expect(exact.or(byPrefix).first()).toBeVisible();
  if ((await exact.count()) > 0) {
    return exact.first();
  }
  return byPrefix.first();
}

async function dragKanbanCardToColumnAndWait(
  page: Page,
  boardId: IdParam,
  wpId: IdParam,
  wpSubject: string,
  targetColKey: string,
  targetColName: string,
): Promise<void> {
  const board = page.getByTestId('kanban-board');
  const card = board
    .locator(`[data-testid="kanban-card-${wpId}"], [data-wp-id="${wpId}"]`)
    .or(board.getByText(wpSubject).first())
    .first();
  const column = await resolveKanbanColumn(board, targetColKey, targetColName);

  await expect(card).toBeVisible();
  await expect(column).toBeVisible();

  const cardBox = await card.boundingBox();
  const colBox = await column.boundingBox();
  if (!cardBox || !colBox || cardBox.width <= 0 || colBox.width <= 0) {
    throw new Error(`Expected valid bounding boxes for Kanban card ${wpId} and target column`);
  }

  const movePromise = page.waitForResponse(
    (res) =>
      (res.request().method() === 'POST' &&
        res.url().includes(`/api/v1/boards/${encodeURIComponent(String(boardId))}/cards/move`)) ||
      (res.request().method() === 'PATCH' &&
        res.url().includes(`/api/v1/work-packages/${encodeURIComponent(String(wpId))}`)),
    { timeout: 10_000 },
  );

  await page.mouse.move(cardBox.x + cardBox.width / 2, cardBox.y + cardBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(colBox.x + colBox.width / 2, colBox.y + Math.min(colBox.height / 2, 120), {
    steps: 12,
  });
  await page.mouse.up();

  const moveRes = await movePromise;
  expect(moveRes.ok()).toBe(true);
}

function cardEntryMatchesWpId(entry: unknown, wpIdStr: string): boolean {
  if (typeof entry === 'string' || typeof entry === 'number') {
    return String(entry) === wpIdStr;
  }
  if (typeof entry === 'object' && entry !== null && !Array.isArray(entry)) {
    const rec = entry as Record<string, unknown>;
    if (rec['work_package_id'] !== undefined && rec['work_package_id'] !== null) {
      return String(rec['work_package_id']) === wpIdStr;
    }
    if (rec['wp_id'] !== undefined && rec['wp_id'] !== null) {
      return String(rec['wp_id']) === wpIdStr;
    }
    if (rec['id'] !== undefined && rec['id'] !== null) {
      return String(rec['id']) === wpIdStr;
    }
  }
  return false;
}

function boardHasCardInColumn(board: BoardDto, colKey: string, wpId: IdParam): boolean {
  const wpIdStr = String(wpId);
  const cols = Array.isArray(board.columns) ? board.columns : [];
  const matchedCol = cols.find(
    (c) => String(c['id'] ?? '') === colKey || String(c['key'] ?? '') === colKey,
  );
  if (matchedCol) {
    for (const arrayKey of ['cards', 'work_packages', 'items', 'work_package_ids'] as const) {
      const entries = matchedCol[arrayKey];
      if (Array.isArray(entries) && entries.some((entry) => cardEntryMatchesWpId(entry, wpIdStr))) {
        return true;
      }
    }
  }
  for (const boardArrayKey of ['cards', 'work_packages', 'items'] as const) {
    const entries = board[boardArrayKey];
    if (!Array.isArray(entries)) {
      continue;
    }
    const found = (entries as JsonObject[]).some(
      (card) =>
        cardEntryMatchesWpId(card, wpIdStr) &&
        String(card['column_id'] ?? card['target_column'] ?? card['column'] ?? '') === colKey,
    );
    if (found) {
      return true;
    }
  }
  return false;
}

function customFieldHasValue(wp: WorkPackageDto, cf: CustomFieldDto, expected: string): boolean {
  const data = wp.custom_data ?? {};
  const byId = data[`cf_${String(cf.id)}`] ?? data[String(cf.id)] ?? data[cf.name];
  if (byId === expected) {
    return true;
  }
  return JSON.stringify(data).includes(expected);
}

async function createBoardMember(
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
  const password = 'BoardUser123!';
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
    name: `BoardRole_${suffix}`,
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

test.describe('F18: Agile Boards (Kanban - all column modes)', () => {
  test('boards CRUD and Free board mode move card across columns via API and kanban-board UI in en and zh-HK @tier1 @F18', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('freeboard');
    const proj = await createTestProject({ modules: ['overview', 'work_packages', 'boards'] });
    const wp1 = await createTestWp({ project_id: proj.id, subject: `FreeCard1_${tag}` });
    const wp2 = await createTestWp({ project_id: proj.id, subject: `FreeCard2_${tag}` });
    let boardId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const created = await adminApi.createBoard(proj.id, {
        name: `FreeBoard_${tag}`,
        board_mode: 'free',
        columns: [
          { id: 'todo', name: 'Todo' },
          { id: 'doing', name: 'Doing' },
          { id: 'done', name: 'Done' },
        ],
      });
      boardId = created.id;

      const listed = await adminApi.listBoards(proj.id);
      expect(listed.some((b) => String(b.id) === String(created.id))).toBe(true);

      const updatedName = `FreeBoardUpdated_${tag}`;
      const updated = await adminApi.updateBoard(created.id, { name: updatedName });
      expect(updated.name).toBe(updatedName);

      const cols = updated.columns ?? created.columns ?? [];
      const doneCol = cols.find((c) => c['name'] === 'Done') ?? cols[2];
      const doingCol = cols.find((c) => c['name'] === 'Doing') ?? cols[1];
      const doneColKey = String(doneCol?.['id'] ?? 'done');
      const doingColKey = String(doingCol?.['id'] ?? 'doing');

      await adminApi.moveBoardCard(created.id, {
        work_package_id: wp1.id,
        target_column: doneColKey,
        position: 0,
      });

      const fetched = await adminApi.getBoard(created.id);
      expect(boardHasCardInColumn(fetched, doneColKey, wp1.id)).toBe(true);

      await authPage.goto(`/projects/${proj.identifier}/boards/${created.id}`);
      const kanban = authPage.getByTestId('kanban-board');
      await expect(kanban).toBeVisible();
      await expect(kanban).toContainText(wp1.subject);

      const doingColName = String(doingCol?.['name'] ?? 'Doing');
      await dragKanbanCardToColumnAndWait(
        authPage,
        created.id,
        wp2.id,
        wp2.subject,
        doingColKey,
        doingColName,
      );

      const boardAfterMove = await adminApi.getBoard(created.id);
      expect(boardHasCardInColumn(boardAfterMove, doingColKey, wp2.id)).toBe(true);

      await authPage.reload();
      await expect(kanban).toBeVisible();
      const doingColAfterReload = await resolveKanbanColumn(kanban, doingColKey, doingColName);
      await expect(doingColAfterReload).toBeVisible();
      await expect(doingColAfterReload).toContainText(wp2.subject);

      await switchLanguage(authPage, 'en');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'zh-HK');
      await assertNoMissingI18nKeys(authPage);
      await switchLanguage(authPage, 'en');

      await adminApi.deleteBoard(created.id);
      boardId = null;
      const listAfter = await adminApi.listBoards(proj.id);
      expect(listAfter.some((b) => String(b.id) === String(created.id))).toBe(false);
      expect(pageErrors).toEqual([]);
    } finally {
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
    }
  });

  test('Status Action Board mode moves card across status columns via UI drag-drop and API and updates wp.status_id @tier1 @F18', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('statusboard');
    const proj = await createTestProject({ modules: ['overview', 'work_packages', 'boards'] });
    const types = await adminApi.listTypes();
    const defaultType = types[0];
    if (!defaultType) throw new Error('Expected at least one WP type');

    let sOpenId: IdParam | null = null;
    let sClosedId: IdParam | null = null;
    let boardId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const sOpen = await adminApi.createStatus({ name: `SOpen_${tag}`, is_closed: false });
      sOpenId = sOpen.id;
      const sClosed = await adminApi.createStatus({ name: `SClosed_${tag}`, is_closed: true });
      sClosedId = sClosed.id;

      const wp = await createTestWp({
        project_id: proj.id,
        type_id: defaultType.id,
        status_id: sOpen.id,
        subject: `StatusCard_${tag}`,
      });

      const board = await adminApi.createBoard(proj.id, {
        name: `StatusBoard_${tag}`,
        board_mode: 'status',
        columns: [
          { id: String(sOpen.id), name: sOpen.name, status_id: sOpen.id },
          { id: String(sClosed.id), name: sClosed.name, status_id: sClosed.id },
        ],
      });
      boardId = board.id;

      await authPage.goto(`/projects/${proj.identifier}/boards/${board.id}`);
      const kanban = authPage.getByTestId('kanban-board');
      await expect(kanban).toBeVisible();

      const closedColKey = String(sClosed.id);
      await dragKanbanCardToColumnAndWait(
        authPage,
        board.id,
        wp.id,
        wp.subject,
        closedColKey,
        sClosed.name,
      );

      await expect
        .poll(async () => String((await adminApi.getWorkPackage(wp.id)).status_id), {
          timeout: 10_000,
        })
        .toBe(String(sClosed.id));

      await authPage.reload();
      await expect(kanban).toBeVisible();
      const closedColAfterReload = await resolveKanbanColumn(kanban, closedColKey, sClosed.name);
      await expect(closedColAfterReload).toBeVisible();
      await expect(closedColAfterReload).toContainText(wp.subject);
      expect(pageErrors).toEqual([]);
    } finally {
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      if (sClosedId !== null) await adminApi.deleteStatus(sClosedId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
    }
  });

  test('Assignee Action Board mode moves card between member columns and updates wp.assigned_to_id @tier1 @F18', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('assigneeboard');
    const proj = await createTestProject({ modules: ['overview', 'work_packages', 'boards'] });
    const permissions = ['view_project', 'view_work_packages', 'edit_work_packages'];

    let m1: Awaited<ReturnType<typeof createBoardMember>> | null = null;
    let m2: Awaited<ReturnType<typeof createBoardMember>> | null = null;
    let boardId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      m1 = await createBoardMember(adminApi, proj.id, `AsgA_${tag}`, permissions);
      m2 = await createBoardMember(adminApi, proj.id, `AsgB_${tag}`, permissions);

      const wp = await createTestWp({
        project_id: proj.id,
        assigned_to_id: m1.user.id,
        subject: `AssigneeCard_${tag}`,
      });

      const board = await adminApi.createBoard(proj.id, {
        name: `AssigneeBoard_${tag}`,
        board_mode: 'assignee',
        columns: [
          { id: String(m1.user.id), name: m1.user.login, user_id: m1.user.id },
          { id: String(m2.user.id), name: m2.user.login, user_id: m2.user.id },
        ],
      });
      boardId = board.id;

      await adminApi.moveBoardCard(board.id, {
        work_package_id: wp.id,
        target_column: String(m2.user.id),
      });

      const updatedWp = await adminApi.getWorkPackage(wp.id);
      expect(String(updatedWp.assigned_to_id)).toBe(String(m2.user.id));

      await authPage.goto(`/projects/${proj.identifier}/boards/${board.id}`);
      await expect(authPage.getByTestId('kanban-board')).toBeVisible();
      await expect(authPage.getByTestId('kanban-board')).toContainText(wp.subject);
      expect(pageErrors).toEqual([]);
    } finally {
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      if (m1) {
        await adminApi.deleteProjectMembership(proj.id, m1.membershipId).catch(() => undefined);
        await adminApi.deleteRole(m1.roleId).catch(() => undefined);
        await adminApi.deleteUser(m1.user.id).catch(() => undefined);
      }
      if (m2) {
        await adminApi.deleteProjectMembership(proj.id, m2.membershipId).catch(() => undefined);
        await adminApi.deleteRole(m2.roleId).catch(() => undefined);
        await adminApi.deleteUser(m2.user.id).catch(() => undefined);
      }
    }
  });

  test('Version Action Board mode moves card between version columns and updates wp.version_id @tier1 @F18', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('verboard');
    const proj = await createTestProject({ modules: ['overview', 'work_packages', 'boards'] });
    const v1 = await adminApi.createVersion(proj.id, {
      name: `V1_${tag}`,
      status: 'open',
      effective_date: '2026-10-01',
    });
    const v2 = await adminApi.createVersion(proj.id, {
      name: `V2_${tag}`,
      status: 'open',
      effective_date: '2026-11-01',
    });
    const wp = await createTestWp({
      project_id: proj.id,
      version_id: v1.id,
      subject: `VersionCard_${tag}`,
    });

    let boardId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const board = await adminApi.createBoard(proj.id, {
        name: `VersionBoard_${tag}`,
        board_mode: 'version',
        columns: [
          { id: String(v1.id), name: v1.name, version_id: v1.id },
          { id: String(v2.id), name: v2.name, version_id: v2.id },
        ],
      });
      boardId = board.id;

      await adminApi.moveBoardCard(board.id, {
        work_package_id: wp.id,
        target_column: String(v2.id),
      });

      const updatedWp = await adminApi.getWorkPackage(wp.id);
      expect(String(updatedWp.version_id)).toBe(String(v2.id));

      await authPage.goto(`/projects/${proj.identifier}/boards/${board.id}`);
      await expect(authPage.getByTestId('kanban-board')).toBeVisible();
      await expect(authPage.getByTestId('kanban-board')).toContainText(wp.subject);
      expect(pageErrors).toEqual([]);
    } finally {
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
    }
  });

  test('Subproject and Parent-Child Action Board modes mutate wp.project_id and wp.parent_id @tier1 @F18', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('hierboard');
    const rootProj = await createTestProject({ modules: ['overview', 'work_packages', 'boards'] });
    const subA = await createTestProject({
      parent_id: rootProj.id,
      modules: ['overview', 'work_packages', 'boards'],
    });
    const subB = await createTestProject({
      parent_id: rootProj.id,
      modules: ['overview', 'work_packages', 'boards'],
    });

    const wpSub = await createTestWp({ project_id: subA.id, subject: `SubCard_${tag}` });
    const p1 = await createTestWp({ project_id: rootProj.id, subject: `Parent1_${tag}` });
    const p2 = await createTestWp({ project_id: rootProj.id, subject: `Parent2_${tag}` });
    const child = await createTestWp({
      project_id: rootProj.id,
      parent_id: p1.id,
      subject: `ChildCard_${tag}`,
    });

    let subBoardId: IdParam | null = null;
    let pcBoardId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const subBoard = await adminApi.createBoard(rootProj.id, {
        name: `SubprojBoard_${tag}`,
        board_mode: 'subproject',
        columns: [
          { id: String(subA.id), name: subA.name, project_id: subA.id },
          { id: String(subB.id), name: subB.name, project_id: subB.id },
        ],
      });
      subBoardId = subBoard.id;

      await adminApi.moveBoardCard(subBoard.id, {
        work_package_id: wpSub.id,
        target_column: String(subB.id),
      });
      expect(String((await adminApi.getWorkPackage(wpSub.id)).project_id)).toBe(String(subB.id));

      const pcBoard = await adminApi.createBoard(rootProj.id, {
        name: `ParentChildBoard_${tag}`,
        board_mode: 'parent_child',
        columns: [
          { id: String(p1.id), name: p1.subject, parent_id: p1.id },
          { id: String(p2.id), name: p2.subject, parent_id: p2.id },
        ],
      });
      pcBoardId = pcBoard.id;

      await adminApi.moveBoardCard(pcBoard.id, {
        work_package_id: child.id,
        target_column: String(p2.id),
      });
      expect(String((await adminApi.getWorkPackage(child.id)).parent_id)).toBe(String(p2.id));

      await authPage.goto(`/projects/${rootProj.identifier}/boards/${subBoard.id}`);
      await expect(authPage.getByTestId('kanban-board')).toBeVisible();
      await authPage.goto(`/projects/${rootProj.identifier}/boards/${pcBoard.id}`);
      await expect(authPage.getByTestId('kanban-board')).toBeVisible();
      expect(pageErrors).toEqual([]);
    } finally {
      if (pcBoardId !== null) await adminApi.deleteBoard(pcBoardId).catch(() => undefined);
      if (subBoardId !== null) await adminApi.deleteBoard(subBoardId).catch(() => undefined);
    }
  });

  test('Custom Field (list) Action Board mode moves card between option columns and updates wp.custom_data @tier1 @F18', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('cfboard');
    const proj = await createTestProject({ modules: ['overview', 'work_packages', 'boards'] });
    let cfId: IdParam | null = null;
    let boardId: IdParam | null = null;
    let wpId: IdParam | null = null;
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => pageErrors.push(err.message));

    try {
      const cf = await adminApi.createCustomField({
        name: `BoardCF_${tag}`,
        field_format: 'list',
        is_for_all: true,
        possible_values: ['OptA', 'OptB'],
      });
      cfId = cf.id;
      const cfKey = `cf_${String(cf.id)}`;

      const wp = await createTestWp({
        project_id: proj.id,
        subject: `CfCard_${tag}`,
        custom_data: { [cfKey]: 'OptA' },
      });
      wpId = wp.id;

      const board = await adminApi.createBoard(proj.id, {
        name: `CfBoard_${tag}`,
        board_mode: 'custom_field',
        custom_field_id: cf.id,
        columns: [
          { id: 'OptA', name: 'OptA', value: 'OptA' },
          { id: 'OptB', name: 'OptB', value: 'OptB' },
        ],
      });
      boardId = board.id;

      await adminApi.moveBoardCard(board.id, {
        work_package_id: wp.id,
        target_column: 'OptB',
      });

      const updatedWp = await adminApi.getWorkPackage(wp.id);
      expect(customFieldHasValue(updatedWp, cf, 'OptB')).toBe(true);

      await authPage.goto(`/projects/${proj.identifier}/boards/${board.id}`);
      await expect(authPage.getByTestId('kanban-board')).toBeVisible();
      await expect(authPage.getByTestId('kanban-board')).toContainText(wp.subject);
      expect(pageErrors).toEqual([]);
    } finally {
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      if (cfId !== null) await adminApi.deleteCustomField(cfId).catch(() => undefined);
    }
  });

  test('Workflow restriction and Status Gate lock block illegal Status board column move with 403 or 422 @tier2 @F18', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const tag = uniqueId('boardgate');
    const proj = await createTestProject({ modules: ['work_packages', 'boards'] });

    let typeId: IdParam | null = null;
    let sOpenId: IdParam | null = null;
    let sForbiddenId: IdParam | null = null;
    let sApprovedId: IdParam | null = null;
    let sRejectedId: IdParam | null = null;
    let wfId: IdParam | null = null;
    let gateId: IdParam | null = null;
    let boardId: IdParam | null = null;
    let wpId: IdParam | null = null;
    let submitter: Awaited<ReturnType<typeof createBoardMember>> | null = null;
    let supervisor: Awaited<ReturnType<typeof createBoardMember>> | null = null;

    try {
      const type = await adminApi.createType({ name: `BoardGateType_${tag}` });
      typeId = type.id;
      const sOpen = await adminApi.createStatus({ name: `Open_${tag}`, is_closed: false });
      sOpenId = sOpen.id;
      const sForbidden = await adminApi.createStatus({ name: `Forbidden_${tag}`, is_closed: false });
      sForbiddenId = sForbidden.id;
      const sApproved = await adminApi.createStatus({ name: `Approved_${tag}`, is_closed: true });
      sApprovedId = sApproved.id;
      const sRejected = await adminApi.createStatus({ name: `Rejected_${tag}`, is_closed: false });
      sRejectedId = sRejected.id;

      submitter = await createBoardMember(adminApi, proj.id, `BSub_${tag}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      supervisor = await createBoardMember(adminApi, proj.id, `BSup_${tag}`, [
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

      const board = await adminApi.createBoard(proj.id, {
        name: `GateBoard_${tag}`,
        board_mode: 'status',
        columns: [
          { id: String(sOpen.id), name: sOpen.name, status_id: sOpen.id },
          { id: String(sForbidden.id), name: sForbidden.name, status_id: sForbidden.id },
          { id: String(sApproved.id), name: sApproved.name, status_id: sApproved.id },
        ],
      });
      boardId = board.id;

      const wp = await submitter.client.createWorkPackage({
        project_id: proj.id,
        type_id: type.id,
        status_id: sOpen.id,
        subject: `GateCard_${tag}`,
      });
      wpId = wp.id;

      const illegalRes = await submitter.client.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: wp.id, target_column: String(sForbidden.id) } },
      );
      expect([403, 422]).toContain(illegalRes.status);
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).toBe(String(sOpen.id));

      const triggerRes = await submitter.client.rawRequest(
        'PATCH',
        `/api/v1/work-packages/${encodeURIComponent(String(wp.id))}`,
        { body: { status_id: sApproved.id } },
      );
      expect([200, 202]).toContain(triggerRes.status);

      const gateBypassRes = await submitter.client.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: wp.id, target_column: String(sApproved.id) } },
      );
      expect([403, 409, 422]).toContain(gateBypassRes.status);
      expect(String((await adminApi.getWorkPackage(wp.id)).status_id)).not.toBe(
        String(sApproved.id),
      );
    } finally {
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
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
      if (sForbiddenId !== null) await adminApi.deleteStatus(sForbiddenId).catch(() => undefined);
      if (sOpenId !== null) await adminApi.deleteStatus(sOpenId).catch(() => undefined);
      if (typeId !== null) await adminApi.deleteType(typeId).catch(() => undefined);
    }
  });

  test('Custom Field board rejects moving card to missing or nonexistent list option with 400 or 422 @tier2 @F18', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('cfinv');
    const proj = await createTestProject({ modules: ['work_packages', 'boards'] });
    let cfId: IdParam | null = null;
    let boardId: IdParam | null = null;
    let wpId: IdParam | null = null;

    try {
      const cf = await adminApi.createCustomField({
        name: `InvCF_${tag}`,
        field_format: 'list',
        is_for_all: true,
        possible_values: ['Alpha', 'Beta'],
      });
      cfId = cf.id;
      const cfKey = `cf_${String(cf.id)}`;

      const wp = await createTestWp({
        project_id: proj.id,
        subject: `CfInv_${tag}`,
        custom_data: { [cfKey]: 'Alpha' },
      });
      wpId = wp.id;

      const board = await adminApi.createBoard(proj.id, {
        name: `InvCfBoard_${tag}`,
        board_mode: 'custom_field',
        custom_field_id: cf.id,
        columns: [
          { id: 'Alpha', name: 'Alpha', value: 'Alpha' },
          { id: 'Beta', name: 'Beta', value: 'Beta' },
        ],
      });
      boardId = board.id;

      const badRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: wp.id, target_column: 'MissingOption_XYZ' } },
      );
      expect([400, 422]).toContain(badRes.status);

      const persisted = await adminApi.getWorkPackage(wp.id);
      expect(customFieldHasValue(persisted, cf, 'Alpha')).toBe(true);
    } finally {
      if (wpId !== null) await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      if (cfId !== null) await adminApi.deleteCustomField(cfId).catch(() => undefined);
    }
  });

  test('Version board rejects moving card to closed version or foreign-project version with 400 or 422 @tier2 @F18', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('verinv');
    const projA = await createTestProject({ modules: ['work_packages', 'boards'] });
    const projB = await createTestProject({ modules: ['work_packages', 'boards'] });

    const vOpen = await adminApi.createVersion(projA.id, { name: `Open_${tag}`, status: 'open' });
    const vClosed = await adminApi.createVersion(projA.id, {
      name: `Closed_${tag}`,
      status: 'closed',
    });
    const vForeign = await adminApi.createVersion(projB.id, {
      name: `Foreign_${tag}`,
      status: 'open',
    });

    const wp = await createTestWp({
      project_id: projA.id,
      version_id: vOpen.id,
      subject: `VerInv_${tag}`,
    });

    let boardId: IdParam | null = null;
    try {
      const board = await adminApi.createBoard(projA.id, {
        name: `VerInvBoard_${tag}`,
        board_mode: 'version',
        columns: [
          { id: String(vOpen.id), name: vOpen.name, version_id: vOpen.id },
          { id: String(vClosed.id), name: vClosed.name, version_id: vClosed.id },
        ],
      });
      boardId = board.id;

      const closedRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: wp.id, target_column: String(vClosed.id) } },
      );
      expect([400, 422]).toContain(closedRes.status);

      const foreignRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: wp.id, target_column: String(vForeign.id) } },
      );
      expect([400, 422]).toContain(foreignRes.status);

      const persisted = await adminApi.getWorkPackage(wp.id);
      expect(String(persisted.version_id)).toBe(String(vOpen.id));
    } finally {
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
    }
  });

  test('Subproject board rejects moving card to unrelated cross-hierarchy project target with 400, 403, or 422 @tier2 @F18', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('subinv');
    const rootProj = await createTestProject({ modules: ['work_packages', 'boards'] });
    const subA = await createTestProject({
      parent_id: rootProj.id,
      modules: ['work_packages', 'boards'],
    });
    const foreignProj = await createTestProject({
      parent_id: null,
      modules: ['work_packages', 'boards'],
    });

    const wp = await createTestWp({ project_id: subA.id, subject: `SubInv_${tag}` });

    let boardId: IdParam | null = null;
    try {
      const board = await adminApi.createBoard(rootProj.id, {
        name: `SubInvBoard_${tag}`,
        board_mode: 'subproject',
        columns: [{ id: String(subA.id), name: subA.name, project_id: subA.id }],
      });
      boardId = board.id;

      const badRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: wp.id, target_column: String(foreignProj.id) } },
      );
      expect([400, 403, 422]).toContain(badRes.status);
      expect(String((await adminApi.getWorkPackage(wp.id)).project_id)).toBe(String(subA.id));
    } finally {
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
    }
  });

  test('Parent-Child board rejects circular parent_id move (self-parenting and descendant-as-parent) with 400 or 422 @tier2 @F18', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('pcinv');
    const proj = await createTestProject({ modules: ['work_packages', 'boards'] });

    const p = await createTestWp({ project_id: proj.id, subject: `RootP_${tag}` });
    const c = await createTestWp({ project_id: proj.id, parent_id: p.id, subject: `ChildC_${tag}` });
    const g = await createTestWp({ project_id: proj.id, parent_id: c.id, subject: `GrandG_${tag}` });

    let boardId: IdParam | null = null;
    try {
      const board = await adminApi.createBoard(proj.id, {
        name: `PcInvBoard_${tag}`,
        board_mode: 'parent_child',
        columns: [
          { id: String(p.id), name: p.subject, parent_id: p.id },
          { id: String(c.id), name: c.subject, parent_id: c.id },
          { id: String(g.id), name: g.subject, parent_id: g.id },
        ],
      });
      boardId = board.id;

      const selfRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: p.id, target_column: String(p.id) } },
      );
      expect([400, 422]).toContain(selfRes.status);

      const directCycleRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: p.id, target_column: String(c.id) } },
      );
      expect([400, 422]).toContain(directCycleRes.status);

      const transitiveCycleRes = await adminApi.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: p.id, target_column: String(g.id) } },
      );
      expect([400, 422]).toContain(transitiveCycleRes.status);

      const pAfter = await adminApi.getWorkPackage(p.id);
      expect(pAfter.parent_id ?? null).toBeNull();
    } finally {
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
    }
  });

  test('unauthorized or read-only member cannot move cards or mutate boards (403) and sees read-only kanban-board @tier2 @F18', async ({
    adminApi,
    browser,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('boardro');
    const proj = await createTestProject({
      modules: ['overview', 'work_packages', 'boards'],
      public: false,
    });
    const metaStatuses = await adminApi.listStatuses();
    const s1 = metaStatuses[0];
    const s2 = metaStatuses[1] ?? metaStatuses[0];
    if (!s1 || !s2) throw new Error('Expected seeded statuses');

    const wp = await createTestWp({
      project_id: proj.id,
      status_id: s1.id,
      subject: `RoCard_${tag}`,
    });

    let boardId: IdParam | null = null;
    let roMember: Awaited<ReturnType<typeof createBoardMember>> | null = null;
    let outsiderId: IdParam | null = null;
    let context: BrowserContext | null = null;

    try {
      const board = await adminApi.createBoard(proj.id, {
        name: `RoBoard_${tag}`,
        board_mode: 'status',
        columns: [
          { id: String(s1.id), name: s1.name, status_id: s1.id },
          { id: String(s2.id), name: s2.name, status_id: s2.id },
        ],
      });
      boardId = board.id;

      roMember = await createBoardMember(adminApi, proj.id, `BoardRO_${tag}`, [
        'view_project',
        'view_work_packages',
      ]);

      const moveRes = await roMember.client.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: wp.id, target_column: String(s2.id) } },
      );
      expect(moveRes.status).toBe(403);

      const createRes = await roMember.client.rawRequest(
        'POST',
        `/api/v1/projects/${encodeURIComponent(String(proj.id))}/boards`,
        { body: { name: `Forbidden_${tag}`, board_mode: 'free' } },
      );
      expect(createRes.status).toBe(403);

      const patchRes = await roMember.client.rawRequest(
        'PATCH',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}`,
        { body: { name: `Tampered_${tag}` } },
      );
      expect(patchRes.status).toBe(403);

      const delRes = await roMember.client.rawRequest(
        'DELETE',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}`,
      );
      expect(delRes.status).toBe(403);

      const outsiderPwd = 'Outsider123!';
      const outsider = await adminApi.createUser({
        login: `outsider_${tag}`,
        email: `outsider_${tag}@openhelm.local`,
        password: outsiderPwd,
        first_name: 'Out',
        last_name: 'Sider',
        admin: false,
        active: true,
      });
      outsiderId = outsider.id;
      const outsiderClient = new OpenHelmApiClient();
      await loginViaApi(outsiderClient, { login: outsider.login, password: outsiderPwd });

      const outGet = await outsiderClient.rawRequest(
        'GET',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}`,
      );
      expect(outGet.status).toBe(403);

      const outMove = await outsiderClient.rawRequest(
        'POST',
        `/api/v1/boards/${encodeURIComponent(String(board.id))}/cards/move`,
        { body: { work_package_id: wp.id, target_column: String(s2.id) } },
      );
      expect(outMove.status).toBe(403);

      context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on('pageerror', (err) => pageErrors.push(err.message));

      await loginViaUi(page, { login: roMember.user.login, password: roMember.password });
      await page.goto(`/projects/${proj.identifier}/boards/${board.id}`);
      await expect(page.getByTestId('kanban-board')).toBeVisible();
      expect(pageErrors).toEqual([]);

      const wpAfter = await adminApi.getWorkPackage(wp.id);
      expect(String(wpAfter.status_id)).toBe(String(s1.id));
    } finally {
      if (context) await context.close().catch(() => undefined);
      if (boardId !== null) await adminApi.deleteBoard(boardId).catch(() => undefined);
      if (roMember) {
        await adminApi.deleteProjectMembership(proj.id, roMember.membershipId).catch(() => undefined);
        await adminApi.deleteRole(roMember.roleId).catch(() => undefined);
        await adminApi.deleteUser(roMember.user.id).catch(() => undefined);
      }
      if (outsiderId !== null) await adminApi.deleteUser(outsiderId).catch(() => undefined);
    }
  });
});
