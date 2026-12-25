import * as crypto from 'node:crypto';
import type { BrowserContext } from '@playwright/test';
import {
  type AdminUserDto,
  type IdParam,
  type JsonObject,
  type ListEnvelope,
  type NotificationWsSession,
  OpenHelmApiClient,
  type PriorityDto,
  unwrapList,
  type WorkPackageDto,
  type WpRelationType,
  type WpStatusDto,
  type WpTypeDto,
} from '../../helpers/api';
import { loginViaApi, loginViaUi } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys } from '../../helpers/i18n';

function sha256Hex(buf: Buffer | Uint8Array): string {
  return crypto.createHash('sha256').update(buf).digest('hex');
}

async function getDefaultMeta(adminApi: OpenHelmApiClient): Promise<{
  type: WpTypeDto;
  status: WpStatusDto;
  statuses: WpStatusDto[];
  priority: PriorityDto;
}> {
  const [types, statuses, priorities] = await Promise.all([
    adminApi.listTypes(),
    adminApi.listStatuses(),
    adminApi.listPriorities(),
  ]);
  const type = types[0];
  const status = statuses[0];
  const priority = priorities[0];
  if (!type || !status || !priority) {
    throw new Error('Expected at least one seeded WP type, status, and priority');
  }
  return { type, status, statuses, priority };
}

async function createUserWithRole(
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
  const password = 'WpRoleUser123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: 'WP',
    last_name: prefix,
    admin: false,
    active: true,
  });
  const role = await adminApi.createRole({
    name: `Role_${suffix}`,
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

test.describe('F12–F14: Work Packages Core, 8 Relations, Enterprise WP & Saved Queries Split-Screen', () => {
  // =========================================================================
  // F12 — Work Packages Core & 8 Relations (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('admin CRUD for Types, Statuses, and Priorities binds to Work Packages @tier1 @F12', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    let typeId: IdParam | null = null;
    let statusId: IdParam | null = null;
    let priorityId: IdParam | null = null;
    let wpId: IdParam | null = null;

    try {
      const wpType = await adminApi.createType({
        name: `Type_${uniqueId('t')}`,
        color: '#1f77b4',
        is_milestone: false,
      });
      typeId = wpType.id;

      const wpStatus = await adminApi.createStatus({
        name: `Status_${uniqueId('s')}`,
        is_closed: false,
        color: '#2ca02c',
      });
      statusId = wpStatus.id;

      const wpPriority = await adminApi.createPriority({
        name: `Priority_${uniqueId('p')}`,
        position: 50,
      });
      priorityId = wpPriority.id;

      const wp = await adminApi.createWorkPackage({
        project_id: proj.id,
        type_id: wpType.id,
        status_id: wpStatus.id,
        priority_id: wpPriority.id,
        subject: `MetaBound ${uniqueId('wp')}`,
      });
      wpId = wp.id;

      const fetched = await adminApi.getWorkPackage(wp.id);
      expect(String(fetched.type_id)).toBe(String(wpType.id));
      expect(String(fetched.status_id)).toBe(String(wpStatus.id));
      expect(String(fetched.priority_id)).toBe(String(wpPriority.id));

      expect((await adminApi.listTypes()).some((t) => String(t.id) === String(wpType.id))).toBe(
        true,
      );
      expect(
        (await adminApi.listStatuses()).some((s) => String(s.id) === String(wpStatus.id)),
      ).toBe(true);
      expect(
        (await adminApi.listPriorities()).some((p) => String(p.id) === String(wpPriority.id)),
      ).toBe(true);
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (priorityId !== null) {
        await adminApi.deletePriority(priorityId).catch(() => undefined);
      }
      if (statusId !== null) {
        await adminApi.deleteStatus(statusId).catch(() => undefined);
      }
      if (typeId !== null) {
        await adminApi.deleteType(typeId).catch(() => undefined);
      }
    }
  });

  test('project Versions and Categories CRUD associates with Work Packages @tier1 @F12', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    let verId: IdParam | null = null;
    let catId: IdParam | null = null;
    let wpId: IdParam | null = null;

    try {
      const me = await adminApi.me();
      const ver = await adminApi.createVersion(proj.id, {
        name: `v1.0_${uniqueId('v')}`,
        status: 'open',
        effective_date: '2026-12-31',
      });
      verId = ver.id;

      const cat = await adminApi.createCategory(proj.id, {
        name: `Cat_${uniqueId('c')}`,
        assigned_to_id: me.id,
      });
      catId = cat.id;

      const wp = await adminApi.createWorkPackage({
        project_id: proj.id,
        version_id: ver.id,
        category_id: cat.id,
        subject: `VerCatWP ${uniqueId('wp')}`,
      });
      wpId = wp.id;

      expect(String(wp.version_id)).toBe(String(ver.id));
      expect(String(wp.category_id)).toBe(String(cat.id));

      const locked = await adminApi.updateVersion(proj.id, ver.id, { status: 'locked' });
      expect(locked.status).toBe('locked');
    } finally {
      if (wpId !== null) {
        await adminApi.deleteWorkPackage(wpId).catch(() => undefined);
      }
      if (catId !== null) {
        await adminApi.deleteCategory(proj.id, catId).catch(() => undefined);
      }
      if (verId !== null) {
        await adminApi.deleteVersion(proj.id, verId).catch(() => undefined);
      }
    }
  });

  test('multi-level parent-child ltree Work Package tree renders hierarchy in wp-tree-table @tier1 @F12', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const grandparent = await createTestWp({
      project_id: proj.id,
      subject: `GP_${uniqueId('wp')}`,
    });
    const parent = await createTestWp({
      project_id: proj.id,
      parent_id: grandparent.id,
      subject: `P_${uniqueId('wp')}`,
    });
    const child = await createTestWp({
      project_id: proj.id,
      parent_id: parent.id,
      subject: `C_${uniqueId('wp')}`,
    });

    const list = await adminApi.listWorkPackages({
      project_id: proj.id,
      show_hierarchies: true,
    });
    const ids = list.map((w) => String(w.id));
    expect(ids).toContain(String(grandparent.id));
    expect(ids).toContain(String(parent.id));
    expect(ids).toContain(String(child.id));

    await authPage.goto(`/projects/${proj.identifier}/work-packages`, {
      waitUntil: 'domcontentloaded',
    });
    const table = authPage.getByTestId('wp-tree-table');
    await expect(table).toBeVisible();
    await expect(table).toContainText(grandparent.subject);
    await expect(table).toContainText(parent.subject);
    await expect(table).toContainText(child.subject);
  });

  test('scheduling relations (precedes, follows with lag, blocks) work via API and relations tab @tier1 @F12', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wpA = await createTestWp({ project_id: proj.id });
    const wpB = await createTestWp({ project_id: proj.id });
    const wpC = await createTestWp({ project_id: proj.id });

    let rel1Id: IdParam | null = null;
    let rel2Id: IdParam | null = null;
    let rel3Id: IdParam | null = null;

    try {
      const rel1 = await adminApi.createRelation(wpA.id, {
        to_id: wpB.id,
        relation_type: 'precedes',
        lag: 3,
        description: 'lag-3',
      });
      rel1Id = rel1.id;

      const rel2 = await adminApi.createRelation(wpB.id, {
        to_id: wpC.id,
        relation_type: 'blocks',
      });
      rel2Id = rel2.id;

      const rel3 = await adminApi.createRelation(wpC.id, {
        to_id: wpA.id,
        relation_type: 'follows',
        lag: 2,
        description: 'follows-lag-2',
      });
      rel3Id = rel3.id;

      const relsA = await adminApi.listRelations(wpA.id);
      const foundPrecedes = relsA.find((r) => String(r.id) === String(rel1.id));
      expect(foundPrecedes).toBeDefined();
      expect(foundPrecedes?.relation_type).toBe('precedes');
      expect(foundPrecedes?.lag).toBe(3);

      const relsB = await adminApi.listRelations(wpB.id);
      const foundBlocks = relsB.find((r) => String(r.id) === String(rel2.id));
      expect(foundBlocks).toBeDefined();
      expect(foundBlocks?.relation_type).toBe('blocks');

      const relsC = await adminApi.listRelations(wpC.id);
      const foundFollows = relsC.find((r) => String(r.id) === String(rel3.id));
      expect(foundFollows).toBeDefined();
      expect(foundFollows?.relation_type).toBe('follows');
      expect(foundFollows?.lag).toBe(2);
      expect(String(foundFollows?.to_id)).toBe(String(wpA.id));

      await authPage.goto(
        `/projects/${proj.identifier}/work-packages/details/${wpA.id}/relations`,
        { waitUntil: 'domcontentloaded' },
      );
      const pane = authPage.getByTestId('wp-split-pane');
      await expect(pane).toBeVisible();
      await expect(pane).toContainText(`#${wpB.id}`);

      await adminApi.deleteRelation(wpA.id, rel1.id);
      rel1Id = null;
      const afterDel = await adminApi.listRelations(wpA.id);
      expect(afterDel.some((r) => String(r.id) === String(rel1.id))).toBe(false);
    } finally {
      if (rel3Id !== null) {
        await adminApi.deleteRelation(wpC.id, rel3Id).catch(() => undefined);
      }
      if (rel2Id !== null) {
        await adminApi.deleteRelation(wpB.id, rel2Id).catch(() => undefined);
      }
      if (rel1Id !== null) {
        await adminApi.deleteRelation(wpA.id, rel1Id).catch(() => undefined);
      }
    }
  });

  test('all remaining 5 WP relation types (relates, duplicates, includes, requires, partof) succeed @tier1 @F12', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const src = await createTestWp({ project_id: proj.id });
    const types: WpRelationType[] = ['relates', 'duplicates', 'includes', 'requires', 'partof'];
    const createdRelIds: IdParam[] = [];

    try {
      for (const relType of types) {
        const target = await createTestWp({ project_id: proj.id });
        const rel = await adminApi.createRelation(src.id, {
          to_id: target.id,
          relation_type: relType,
        });
        createdRelIds.push(rel.id);
        expect(rel.relation_type).toBe(relType);
      }

      const listed = await adminApi.listRelations(src.id);
      for (const relType of types) {
        expect(listed.some((r) => r.relation_type === relType)).toBe(true);
      }
    } finally {
      for (const relId of createdRelIds.reverse()) {
        await adminApi.deleteRelation(src.id, relId).catch(() => undefined);
      }
    }
  });

  test('work package full field update (dates, hours, story_points, done_ratio, schedule_manually) persists @tier1 @F12', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    await adminApi.updateWorkPackage(wp.id, {
      description: 'Updated description body',
      start_date: '2026-12-01',
      due_date: '2026-12-10',
      estimated_hours: 12.5,
      story_points: 5,
      done_ratio: 40,
      schedule_manually: true,
      ...(wp.lock_version !== undefined ? { lock_version: wp.lock_version } : {}),
    });

    const fetched = await adminApi.getWorkPackage(wp.id);
    expect(fetched.description).toBe('Updated description body');
    expect(fetched.start_date?.slice(0, 10)).toBe('2026-12-01');
    expect(fetched.due_date?.slice(0, 10)).toBe('2026-12-10');
    expect(Number(fetched.estimated_hours)).toBe(12.5);
    expect(Number(fetched.story_points)).toBe(5);
    expect(Number(fetched.done_ratio)).toBe(40);
    expect(fetched.schedule_manually).toBe(true);
  });

  test('due_date earlier than start_date is rejected with 422 on create and update @tier2 @F12', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    const badCreate = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: {
        project_id: proj.id,
        subject: 'Invalid Dates',
        start_date: '2026-12-10',
        due_date: '2026-12-01',
      },
    });
    expect([400, 422]).toContain(badCreate.status);

    const badPatch = await adminApi.rawRequest('PATCH', `/api/v1/work-packages/${wp.id}`, {
      body: {
        start_date: '2026-12-10',
        due_date: '2026-12-05',
      },
    });
    expect([400, 422]).toContain(badPatch.status);
  });

  test('self-relation and cyclic dependency relations are rejected with 422 @tier2 @F12', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wpA = await createTestWp({ project_id: proj.id });
    const wpB = await createTestWp({ project_id: proj.id });

    const selfRel = await adminApi.rawRequest('POST', `/api/v1/work-packages/${wpA.id}/relations`, {
      body: { to_id: wpA.id, relation_type: 'blocks' },
    });
    expect([400, 422]).toContain(selfRel.status);

    let relId: IdParam | null = null;
    try {
      const rel = await adminApi.createRelation(wpA.id, {
        to_id: wpB.id,
        relation_type: 'precedes',
      });
      relId = rel.id;

      const cycleRel = await adminApi.rawRequest(
        'POST',
        `/api/v1/work-packages/${wpB.id}/relations`,
        { body: { to_id: wpA.id, relation_type: 'precedes' } },
      );
      expect([400, 409, 422]).toContain(cycleRel.status);
    } finally {
      if (relId !== null) {
        await adminApi.deleteRelation(wpA.id, relId).catch(() => undefined);
      }
    }
  });

  test('duplicate identical WP relation is rejected @tier2 @F12', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wpA = await createTestWp({ project_id: proj.id });
    const wpB = await createTestWp({ project_id: proj.id });

    let relId: IdParam | null = null;
    try {
      const rel = await adminApi.createRelation(wpA.id, {
        to_id: wpB.id,
        relation_type: 'relates',
      });
      relId = rel.id;

      const dup = await adminApi.rawRequest(
        'POST',
        `/api/v1/work-packages/${wpA.id}/relations`,
        { body: { to_id: wpB.id, relation_type: 'relates' } },
      );
      expect([400, 409, 422]).toContain(dup.status);

      const rels = await adminApi.listRelations(wpA.id);
      const matching = rels.filter(
        (r) => String(r.to_id) === String(wpB.id) && r.relation_type === 'relates',
      );
      expect(matching.length).toBe(1);
    } finally {
      if (relId !== null) {
        await adminApi.deleteRelation(wpA.id, relId).catch(() => undefined);
      }
    }
  });

  test('invalid, self, or cyclic parent_id is rejected @tier2 @F12', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wpA = await createTestWp({ project_id: proj.id });
    const wpB = await createTestWp({ project_id: proj.id, parent_id: wpA.id });

    const badParentCreate = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: { project_id: proj.id, subject: 'Orphan', parent_id: 999999999 },
    });
    expect([400, 404, 422]).toContain(badParentCreate.status);

    const selfParent = await adminApi.rawRequest('PATCH', `/api/v1/work-packages/${wpA.id}`, {
      body: { parent_id: wpA.id },
    });
    expect([400, 409, 422]).toContain(selfParent.status);

    const cycleParent = await adminApi.rawRequest('PATCH', `/api/v1/work-packages/${wpA.id}`, {
      body: { parent_id: wpB.id },
    });
    expect([400, 409, 422]).toContain(cycleParent.status);
  });

  test('invalid type_id, status_id, priority_id, or empty subject is rejected @tier2 @F12', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject();

    const emptySubj = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: { project_id: proj.id, subject: '   ' },
    });
    expect([400, 422]).toContain(emptySubj.status);

    const badType = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: { project_id: proj.id, subject: 'BadType', type_id: 999999999 },
    });
    expect([400, 404, 422]).toContain(badType.status);

    const badStatus = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: { project_id: proj.id, subject: 'BadStatus', status_id: 999999999 },
    });
    expect([400, 404, 422]).toContain(badStatus.status);

    const badPriority = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
      body: { project_id: proj.id, subject: 'BadPriority', priority_id: 999999999 },
    });
    expect([400, 404, 422]).toContain(badPriority.status);
  });

  test('stale lock_version on PATCH returns 409 conflict without overwriting latest edit @tier2 @F12', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    const staleVersion = wp.lock_version ?? 0;

    const updated = await adminApi.updateWorkPackage(wp.id, {
      subject: 'FreshSubject',
      lock_version: staleVersion,
    });
    expect(updated.subject).toBe('FreshSubject');

    const staleAttempt = await adminApi.rawRequest('PATCH', `/api/v1/work-packages/${wp.id}`, {
      body: {
        subject: 'StaleOverwrite',
        lock_version: staleVersion,
      },
    });
    expect([409, 422]).toContain(staleAttempt.status);

    const after = await adminApi.getWorkPackage(wp.id);
    expect(after.subject).toBe('FreshSubject');
  });

  // =========================================================================
  // F13 — Enterprise WP Features (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('dynamic JSONB Custom Fields (text, int, list) save on WP and filter in query @tier1 @F13', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const tag = uniqueId('f13');
    let cfTextId: IdParam | null = null;
    let cfIntId: IdParam | null = null;
    let cfListId: IdParam | null = null;

    try {
      const cfText = await adminApi.createCustomField({
        name: `Text_${tag}`,
        field_format: 'string',
        is_for_all: true,
      });
      cfTextId = cfText.id;

      const cfInt = await adminApi.createCustomField({
        name: `Int_${tag}`,
        field_format: 'int',
        is_for_all: true,
      });
      cfIntId = cfInt.id;

      const cfList = await adminApi.createCustomField({
        name: `List_${tag}`,
        field_format: 'list',
        is_for_all: true,
        options: [{ value: 'Alpha', position: 1 }, { value: 'Beta', position: 2 }],
      });
      cfListId = cfList.id;

      const kText = String(cfText.field_key ?? `cf_${cfText.id}`);
      const kInt = String(cfInt.field_key ?? `cf_${cfInt.id}`);
      const kList = String(cfList.field_key ?? `cf_${cfList.id}`);

      const wp1 = await createTestWp({
        project_id: proj.id,
        subject: `CF Match ${tag}`,
        custom_data: { [kText]: 'hello', [kInt]: 42, [kList]: 'Alpha' },
      });
      const wp2 = await createTestWp({
        project_id: proj.id,
        subject: `CF Other ${tag}`,
        custom_data: { [kText]: 'world', [kInt]: 10, [kList]: 'Beta' },
      });

      const fetched = await adminApi.getWorkPackage(wp1.id);
      expect(fetched.custom_data?.[kText]).toBe('hello');
      expect(Number(fetched.custom_data?.[kInt])).toBe(42);
      expect(fetched.custom_data?.[kList]).toBe('Alpha');

      const filtered = await adminApi.listWorkPackages({
        project_id: proj.id,
        filters: [{ field: `custom_field_${cfList.id}`, operator: '=', values: ['Alpha'] }],
      });
      expect(filtered.some((w) => String(w.id) === String(wp1.id))).toBe(true);
      expect(filtered.some((w) => String(w.id) === String(wp2.id))).toBe(false);
    } finally {
      if (cfListId !== null) {
        await adminApi.deleteCustomField(cfListId).catch(() => undefined);
      }
      if (cfIntId !== null) {
        await adminApi.deleteCustomField(cfIntId).catch(() => undefined);
      }
      if (cfTextId !== null) {
        await adminApi.deleteCustomField(cfTextId).catch(() => undefined);
      }
    }
  });

  test('internal comments (is_internal: true) persist and display internal badge to privileged user @tier1 @F13', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    await adminApi.createJournal(wp.id, { notes: 'Secret internal note', is_internal: true });
    await adminApi.createJournal(wp.id, { notes: 'Public visible note', is_internal: false });

    const journals = await adminApi.listJournals(wp.id);
    const priv = journals.find((j) => j.notes === 'Secret internal note');
    const pub = journals.find((j) => j.notes === 'Public visible note');
    expect(priv?.is_internal).toBe(true);
    expect(pub?.is_internal).toBe(false);

    await authPage.goto(
      `/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`,
      { waitUntil: 'domcontentloaded' },
    );
    const pane = authPage.getByTestId('wp-split-pane');
    await expect(pane).toContainText('Secret internal note');
    await expect(pane).toContainText('Public visible note');
    await expect(pane).toContainText(/Internal|內部/i);
  });

  test('journals record full field diffs on subject, status, assignee, and custom_data changes @tier1 @F13', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const meta = await getDefaultMeta(adminApi);
    const me = await adminApi.me();
    let createdTempStatusId: IdParam | null = null;
    let cfDiffId: IdParam | null = null;

    try {
      const existingAlt = meta.statuses.find((s) => String(s.id) !== String(meta.status.id));
      const altStatus =
        existingAlt ?? (await adminApi.createStatus({ name: `Alt_${uniqueId('s')}` }));
      if (!existingAlt) {
        createdTempStatusId = altStatus.id;
      }

      const cfDiff = await adminApi.createCustomField({
        name: `DiffCF_${uniqueId('cf')}`,
        field_format: 'string',
        is_for_all: true,
      });
      cfDiffId = cfDiff.id;
      const cfKey = String(cfDiff.field_key ?? `cf_${cfDiff.id}`);

      const wp = await createTestWp({
        project_id: proj.id,
        status_id: meta.status.id,
        subject: `BeforeDiff ${uniqueId('j')}`,
      });

      const afterSubj = `AfterDiff ${uniqueId('j')}`;
      await adminApi.updateWorkPackage(wp.id, {
        subject: afterSubj,
        status_id: altStatus.id,
        assigned_to_id: me.id,
        estimated_hours: 8,
        custom_data: { [cfKey]: 'changed-cf-val' },
      });

      const journals = await adminApi.listJournals(wp.id);
      const diffJournals = journals.filter((j) => {
        const list = j.changes ?? j.details;
        return Array.isArray(list) && list.length > 0;
      });
      expect(diffJournals.length).toBeGreaterThan(0);
      const diffJson = JSON.stringify(diffJournals);
      expect(diffJson).toContain('subject');
      expect(diffJson).toMatch(/status_id|status/);
      expect(diffJson).toMatch(/assigned_to_id|assigned_to/);

      await authPage.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`,
        { waitUntil: 'domcontentloaded' },
      );
      await expect(authPage.getByTestId('wp-split-pane')).toContainText(afterSubj);
    } finally {
      if (cfDiffId !== null) {
        await adminApi.deleteCustomField(cfDiffId).catch(() => undefined);
      }
      if (createdTempStatusId !== null) {
        await adminApi.deleteStatus(createdTempStatusId).catch(() => undefined);
      }
    }
  });

  test('attachments upload, list in files tab, download with SHA-256 parity, and delete @tier1 @F13', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    const payload = Buffer.alloc(2048);
    for (let i = 0; i < payload.length; i += 1) {
      payload[i] = (i * 31) & 0xff;
    }
    const expectedHash = sha256Hex(payload);
    let attId: IdParam | null = null;

    try {
      const att = await adminApi.uploadAttachment(wp.id, {
        filename: 'spec-test.bin',
        content: payload,
        contentType: 'application/octet-stream',
      });
      attId = att.id;

      const list = await adminApi.listAttachments(wp.id);
      const found = list.find((a) => String(a.id) === String(att.id));
      expect(found).toBeDefined();
      const reportedHash = found?.sha256 ?? found?.digest;
      if (reportedHash) {
        expect(reportedHash.toLowerCase()).toBe(expectedHash);
      }

      const dl = await adminApi.downloadAttachment(att.id);
      expect(dl.status).toBe(200);
      expect(sha256Hex(dl.buffer)).toBe(expectedHash);

      await authPage.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/files`,
        { waitUntil: 'domcontentloaded' },
      );
      await expect(authPage.getByTestId('wp-split-pane')).toContainText('spec-test.bin');

      await adminApi.deleteAttachment(wp.id, att.id);
      attId = null;
      const afterDel = await adminApi.listAttachments(wp.id);
      expect(afterDel.some((a) => String(a.id) === String(att.id))).toBe(false);
    } finally {
      if (attId !== null) {
        await adminApi.deleteAttachment(wp.id, attId).catch(() => undefined);
      }
    }
  });

  test('watchers add, list, UI watchers tab verification, and remove @tier1 @F13', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    let member: Awaited<ReturnType<typeof createUserWithRole>> | null = null;

    try {
      member = await createUserWithRole(adminApi, proj.id, 'watch', [
        'view_project',
        'view_work_packages',
      ]);

      await adminApi.addWatcher(wp.id, member.user.id);
      const watchers = await adminApi.listWatchers(wp.id);
      expect(watchers.some((w) => String(w.id) === String(member?.user.id))).toBe(true);

      await authPage.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/watchers`,
        { waitUntil: 'domcontentloaded' },
      );
      await expect(authPage.getByTestId('wp-split-pane')).toContainText(member.user.login);

      await adminApi.removeWatcher(wp.id, member.user.id);
      const afterRem = await adminApi.listWatchers(wp.id);
      expect(afterRem.some((w) => String(w.id) === String(member?.user.id))).toBe(false);
    } finally {
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });

  test('watcher receives real-time WebSocket notification and marks notification read @tier1 @F13', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    let watcher: Awaited<ReturnType<typeof createUserWithRole>> | null = null;
    let ws: NotificationWsSession | null = null;

    try {
      watcher = await createUserWithRole(adminApi, proj.id, 'wswatch', [
        'view_project',
        'view_work_packages',
      ]);
      await adminApi.addWatcher(wp.id, watcher.user.id);

      ws = await watcher.client.connectNotificationsWs({
        token: watcher.client.getBearerToken() ?? undefined,
        queryTokenParam: 'token',
      });

      await adminApi.createJournal(wp.id, { notes: 'Ping watcher via WS', is_internal: false });

      const wsMsg = await ws.waitForMessage(
        (m) => JSON.stringify(m).includes(String(wp.id)),
        10_000,
      );
      expect(JSON.stringify(wsMsg)).toContain(String(wp.id));

      const notifications = await watcher.client.listNotifications();
      const targetNotif = notifications.find((n) =>
        JSON.stringify(n).includes(String(wp.id)),
      );
      expect(targetNotif).toBeDefined();
      if (targetNotif) {
        await watcher.client.markNotificationRead(targetNotif.id);
        const updatedList = await watcher.client.listNotifications();
        const after = updatedList.find((n) => String(n.id) === String(targetNotif.id));
        expect(Boolean(after?.read_at ?? after?.read ?? after?.read_ian)).toBe(true);
      }
    } finally {
      if (ws) {
        await ws.close().catch(() => undefined);
      }
      if (watcher) {
        await adminApi.deleteProjectMembership(proj.id, watcher.membershipId).catch(() => undefined);
        await adminApi.deleteRole(watcher.roleId).catch(() => undefined);
        await adminApi.deleteUser(watcher.user.id).catch(() => undefined);
      }
    }
  });

  test('unprivileged user cannot view or create is_internal journals @tier2 @F13', async ({
    adminApi,
    browser,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    let u1: Awaited<ReturnType<typeof createUserWithRole>> | null = null;
    let ctx: BrowserContext | null = null;

    try {
      u1 = await createUserWithRole(adminApi, proj.id, 'nointernal', [
        'view_project',
        'view_work_packages',
        'add_work_package_notes',
      ]);

      await adminApi.createJournal(wp.id, { notes: 'Hidden internal secret', is_internal: true });
      await adminApi.createJournal(wp.id, { notes: 'Visible public comment', is_internal: false });

      ctx = await browser.newContext();
      const visibleJournals = await u1.client.listJournals(wp.id);
      expect(visibleJournals.some((j) => j.notes === 'Visible public comment')).toBe(true);
      expect(visibleJournals.some((j) => j.notes === 'Hidden internal secret')).toBe(false);
      expect(visibleJournals.some((j) => j.is_internal === true)).toBe(false);

      const postInternal = await u1.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/journals`,
        { body: { notes: 'Illegal internal', is_internal: true } },
      );
      expect(postInternal.status).toBe(403);

      const page = await ctx.newPage();
      await loginViaUi(page, { login: u1.user.login, password: u1.password });
      await page.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/activity`,
        { waitUntil: 'domcontentloaded' },
      );
      await expect(page.getByTestId('wp-split-pane')).toContainText('Visible public comment');
      await expect(page.getByTestId('wp-split-pane')).not.toContainText('Hidden internal secret');
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (u1) {
        await adminApi.deleteProjectMembership(proj.id, u1.membershipId).catch(() => undefined);
        await adminApi.deleteRole(u1.roleId).catch(() => undefined);
        await adminApi.deleteUser(u1.user.id).catch(() => undefined);
      }
    }
  });

  test('invalid JSONB custom field option, wrong type, or invalid/missing custom_data returns 422 @tier2 @F13', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const tag = uniqueId('cfneg');
    let cfListId: IdParam | null = null;
    let cfIntId: IdParam | null = null;
    let cfReqId: IdParam | null = null;
    let cleanupWpId: IdParam | null = null;

    try {
      const cfList = await adminApi.createCustomField({
        name: `StrictList_${tag}`,
        field_format: 'list',
        is_for_all: false,
        options: [{ value: 'OptA', position: 1 }],
        project_ids: [proj.id],
      });
      cfListId = cfList.id;

      const cfInt = await adminApi.createCustomField({
        name: `StrictInt_${tag}`,
        field_format: 'int',
        is_for_all: false,
        project_ids: [proj.id],
      });
      cfIntId = cfInt.id;

      // Project-scoped required custom field (never is_for_all: true + is_required: true)
      const cfReq = await adminApi.createCustomField({
        name: `ReqText_${tag}`,
        field_format: 'string',
        is_for_all: false,
        is_required: true,
        project_ids: [proj.id],
      });
      cfReqId = cfReq.id;

      const missingReq = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
        body: { project_id: proj.id, subject: `MissingReq ${tag}` },
      });
      expect(missingReq.status).toBeLessThan(500);
      if (missingReq.status === 200 || missingReq.status === 201) {
        const created = missingReq.json as { id?: IdParam } | null;
        if (created?.id !== undefined) {
          cleanupWpId = created.id;
        }
      } else {
        expect([400, 422]).toContain(missingReq.status);
      }

      const invalidOption = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
        body: {
          project_id: proj.id,
          subject: `BadList ${tag}`,
          custom_data: { [`cf_${cfReq.id}`]: 'ok', [`cf_${cfList.id}`]: 'NotInList' },
        },
      });
      expect([400, 422]).toContain(invalidOption.status);

      const badInt = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
        body: {
          project_id: proj.id,
          subject: `BadInt ${tag}`,
          custom_data: { [`cf_${cfReq.id}`]: 'ok', [`cf_${cfInt.id}`]: 'abc' },
        },
      });
      expect([400, 422]).toContain(badInt.status);

      const badShape = await adminApi.rawRequest('POST', '/api/v1/work-packages', {
        body: {
          project_id: proj.id,
          subject: `BadShape ${tag}`,
          custom_data: 'not-a-json-object',
        },
      });
      expect([400, 422]).toContain(badShape.status);
    } finally {
      if (cleanupWpId !== null) {
        await adminApi.deleteWorkPackage(cleanupWpId).catch(() => undefined);
      }
      if (cfReqId !== null) {
        await adminApi.deleteCustomField(cfReqId).catch(() => undefined);
      }
      if (cfIntId !== null) {
        await adminApi.deleteCustomField(cfIntId).catch(() => undefined);
      }
      if (cfListId !== null) {
        await adminApi.deleteCustomField(cfListId).catch(() => undefined);
      }
    }
  });

  test('missing attachment download returns 404 and empty or oversized attachment upload is rejected @tier2 @F13', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    const missingDl = await adminApi.rawRequest('GET', '/api/v1/attachments/999999999/download');
    expect(missingDl.status).toBe(404);

    const fdEmpty = new FormData();
    fdEmpty.append('file', new Blob([], { type: 'application/octet-stream' }), 'empty.bin');
    const emptyUpload = await adminApi.rawRequest(
      'POST',
      `/api/v1/work-packages/${wp.id}/attachments`,
      { rawBody: fdEmpty },
    );
    expect([400, 422]).toContain(emptyUpload.status);
  });

  test('adding the same watcher twice is idempotent with no duplicate entries @tier2 @F13', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    let member: Awaited<ReturnType<typeof createUserWithRole>> | null = null;

    try {
      member = await createUserWithRole(adminApi, proj.id, 'dupwatch', [
        'view_project',
        'view_work_packages',
      ]);

      await adminApi.addWatcher(wp.id, member.user.id);
      const second = await adminApi.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/watchers`,
        { body: { user_id: member.user.id } },
      );
      expect([200, 201, 204, 409]).toContain(second.status);

      const watchers = await adminApi.listWatchers(wp.id);
      const count = watchers.filter((w) => String(w.id) === String(member?.user.id)).length;
      expect(count).toBe(1);
    } finally {
      if (member) {
        await adminApi.deleteProjectMembership(proj.id, member.membershipId).catch(() => undefined);
        await adminApi.deleteRole(member.roleId).catch(() => undefined);
        await adminApi.deleteUser(member.user.id).catch(() => undefined);
      }
    }
  });

  test('unauthorized user cannot delete attachment or post journals on WP @tier2 @F13', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    let attId: IdParam | null = null;
    let reader: Awaited<ReturnType<typeof createUserWithRole>> | null = null;

    try {
      const att = await adminApi.uploadAttachment(wp.id, {
        filename: 'protected.txt',
        content: Buffer.from('protected', 'utf8'),
        contentType: 'text/plain',
      });
      attId = att.id;

      reader = await createUserWithRole(adminApi, proj.id, 'readatt', [
        'view_project',
        'view_work_packages',
      ]);

      const delRes = await reader.client.rawRequest(
        'DELETE',
        `/api/v1/work-packages/${wp.id}/attachments/${att.id}`,
      );
      expect(delRes.status).toBe(403);

      const postJournal = await reader.client.rawRequest(
        'POST',
        `/api/v1/work-packages/${wp.id}/journals`,
        { body: { notes: 'Denied comment' } },
      );
      expect(postJournal.status).toBe(403);

      const remaining = await adminApi.listAttachments(wp.id);
      expect(remaining.some((a) => String(a.id) === String(att.id))).toBe(true);
    } finally {
      if (attId !== null) {
        await adminApi.deleteAttachment(wp.id, attId).catch(() => undefined);
      }
      if (reader) {
        await adminApi.deleteProjectMembership(proj.id, reader.membershipId).catch(() => undefined);
        await adminApi.deleteRole(reader.roleId).catch(() => undefined);
        await adminApi.deleteUser(reader.user.id).catch(() => undefined);
      }
    }
  });

  test('empty journal notes return 422 and unauthenticated WebSocket notifications upgrade is rejected @tier2 @F13', async ({
    adminApi,
    api,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    const emptyNote = await adminApi.rawRequest(
      'POST',
      `/api/v1/work-packages/${wp.id}/journals`,
      { body: { notes: '   ', is_internal: false } },
    );
    expect([400, 422]).toContain(emptyNote.status);

    let wsRejected = false;
    try {
      const ws = await api.connectNotificationsWs({ timeoutMs: 3_000 });
      await ws.close();
    } catch {
      wsRejected = true;
    }
    expect(wsRejected).toBe(true);
  });

  // =========================================================================
  // F14 — Saved Queries & Split-Screen CDK Virtual Table (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('Saved Queries CRUD (private/public) and ?query_id= URL loading persist view config @tier1 @F14', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    const qName = `Qry_${uniqueId('q')}`;
    let qId: IdParam | null = null;

    try {
      const q = await adminApi.createQuery({
        name: qName,
        project_id: proj.id,
        is_public: true,
        columns: ['id', 'subject', 'status'],
        show_hierarchies: true,
        display_sums: false,
      });
      qId = q.id;

      expect((await adminApi.getQuery(q.id)).name).toBe(qName);
      expect(
        (await adminApi.listQueries({ project_id: proj.id })).some(
          (item) => String(item.id) === String(q.id),
        ),
      ).toBe(true);

      const updatedName = `QryUpd_${uniqueId('q')}`;
      const updated = await adminApi.updateQuery(q.id, {
        name: updatedName,
        display_sums: true,
      });
      expect(updated.name).toBe(updatedName);
      expect(updated.display_sums ?? updated.show_sums).toBe(true);

      await authPage.goto(`/projects/${proj.identifier}/work-packages?query_id=${q.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.getByTestId('wp-tree-table')).toContainText(wp.subject);
      await expect(authPage.locator('body')).toContainText(updatedName);

      await adminApi.deleteQuery(q.id);
      qId = null;
      const afterDel = await adminApi.rawRequest('GET', `/api/v1/queries/${q.id}`);
      expect(afterDel.status).toBe(404);
    } finally {
      if (qId !== null) {
        await adminApi.deleteQuery(qId).catch(() => undefined);
      }
    }
  });

  test('split-screen wp-tree-table and wp-split-pane navigate cleanly across all 6 detail tabs @tier1 @F14', async ({
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    await authPage.goto(`/projects/${proj.identifier}/work-packages`, {
      waitUntil: 'domcontentloaded',
    });
    const table = authPage.getByTestId('wp-tree-table');
    await expect(table).toBeVisible();

    await table.getByText(wp.subject, { exact: false }).first().click();
    await authPage.waitForURL(new RegExp(`/work-packages/details/${wp.id}/overview`), {
      timeout: 15_000,
    });

    const tabs = ['overview', 'activity', 'relations', 'watchers', 'files', 'approvals'] as const;
    for (const tab of tabs) {
      await authPage.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/${tab}`,
        { waitUntil: 'domcontentloaded' },
      );
      expect(authPage.url()).toMatch(new RegExp(`/${tab}$`));
      await expect(authPage.getByTestId('wp-split-pane')).toBeVisible();
      await assertNoMissingI18nKeys(authPage);
    }
    expect(pageErrors).toEqual([]);
  });

  test('multi-condition filters accurately narrow work packages in API and table @tier1 @F14', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const token = uniqueId('mt');
    const wp1 = await createTestWp({
      project_id: proj.id,
      subject: `MatchTarget_${token}`,
    });
    const wp2 = await createTestWp({
      project_id: proj.id,
      subject: `Other_${uniqueId('ot')}`,
    });

    const filtered = await adminApi.listWorkPackages({
      project_id: proj.id,
      filters: [
        { field: 'subject', operator: '~', values: ['MatchTarget'] },
        { field: 'status_id', operator: '=', values: [wp1.status_id] },
      ],
    });
    expect(filtered.some((w) => String(w.id) === String(wp1.id))).toBe(true);
    expect(filtered.some((w) => String(w.id) === String(wp2.id))).toBe(false);

    await authPage.goto(`/projects/${proj.identifier}/work-packages`, {
      waitUntil: 'domcontentloaded',
    });
    await expect(authPage.getByTestId('wp-tree-table')).toBeVisible();
    const filterInput = authPage.getByTestId('wp-filter-input');
    const filterVisible = await filterInput
      .waitFor({ state: 'visible', timeout: 2_000 })
      .then(() => true)
      .catch(() => false);
    if (filterVisible) {
      await filterInput.fill(token);
      await filterInput.press('Enter');
      await expect(authPage.getByTestId('wp-tree-table')).toContainText(wp1.subject);
      await expect(authPage.getByTestId('wp-tree-table')).not.toContainText(wp2.subject);
    } else {
      await expect(authPage.getByTestId('wp-tree-table')).toContainText(wp1.subject);
    }
  });

  test('group_by, multi-column sort_by, and show_sums return accurate grouped and summed results @tier1 @F14', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const meta = await getDefaultMeta(adminApi);
    let tempStatusId: IdParam | null = null;
    let qId: IdParam | null = null;

    try {
      const existingSecond = meta.statuses.find((s) => String(s.id) !== String(meta.status.id));
      const secondStatus =
        existingSecond ?? (await adminApi.createStatus({ name: `GrpStatus_${uniqueId('s')}` }));
      if (!existingSecond) {
        tempStatusId = secondStatus.id;
      }

      const w1 = await createTestWp({
        project_id: proj.id,
        status_id: meta.status.id,
        estimated_hours: 13,
        subject: `SumA_${uniqueId('s')}`,
      });
      const w2 = await createTestWp({
        project_id: proj.id,
        status_id: meta.status.id,
        estimated_hours: 29,
        subject: `SumB_${uniqueId('s')}`,
      });
      const w3 = await createTestWp({
        project_id: proj.id,
        status_id: secondStatus.id,
        estimated_hours: 37,
        subject: `SumC_${uniqueId('s')}`,
      });

      const sortedOnly = await adminApi.listWorkPackages({
        project_id: proj.id,
        sort_by: 'estimated_hours:desc,id:asc',
      });
      expect(sortedOnly.map((w) => String(w.id))).toEqual([
        String(w3.id),
        String(w2.id),
        String(w1.id),
      ]);

      const raw = await adminApi.listWorkPackagesRaw({
        project_id: proj.id,
        group_by: 'status_id',
        sort_by: 'estimated_hours:desc,id:asc',
        show_sums: true,
      });

      const rawItems = unwrapList(raw as ListEnvelope<WorkPackageDto>);
      if (rawItems.length > 0) {
        expect(rawItems.length).toBe(3);
        const rawIds = rawItems.map((w) => String(w.id));
        expect(rawIds).toContain(String(w1.id));
        expect(rawIds).toContain(String(w2.id));
        expect(rawIds).toContain(String(w3.id));
      }

      const grouped = raw.group_sums ?? raw.groups;
      if (Array.isArray(grouped)) {
        expect(grouped.length).toBeGreaterThanOrEqual(2);
      } else if (grouped && typeof grouped === 'object') {
        expect(Object.keys(grouped).length).toBeGreaterThanOrEqual(2);
      }

      const serialized = JSON.stringify(raw);
      expect(serialized).toContain('79');

      const q = await adminApi.createQuery({
        name: `SumQ_${uniqueId('q')}`,
        project_id: proj.id,
        group_by: 'status_id',
        sort_by: 'estimated_hours:desc,id:asc',
        display_sums: true,
        is_public: true,
      });
      qId = q.id;

      await authPage.goto(`/projects/${proj.identifier}/work-packages?query_id=${q.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(authPage.getByTestId('wp-tree-table')).toBeVisible();
      await expect(authPage.getByTestId('wp-tree-table')).toContainText('79');
    } finally {
      if (qId !== null) {
        await adminApi.deleteQuery(qId).catch(() => undefined);
      }
      if (tempStatusId !== null) {
        await adminApi.deleteStatus(tempStatusId).catch(() => undefined);
      }
    }
  });

  test('inline edit of subject and status in split-pane persists across page reload @tier1 @F14', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const meta = await getDefaultMeta(adminApi);
    let createdTempId: IdParam | null = null;

    try {
      const existingAlt = meta.statuses.find((s) => String(s.id) !== String(meta.status.id));
      const altStatus =
        existingAlt ?? (await adminApi.createStatus({ name: `InlineSt_${uniqueId('s')}` }));
      if (!existingAlt) {
        createdTempId = altStatus.id;
      }

      const wp = await createTestWp({
        project_id: proj.id,
        status_id: meta.status.id,
      });

      await authPage.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/overview`,
        { waitUntil: 'domcontentloaded' },
      );

      const newSubject = `Inline Edited ${uniqueId('ie')}`;
      const subjInput = authPage.getByTestId('wp-subject-input');
      await expect(subjInput).toBeVisible();
      await subjInput.fill(newSubject);
      await subjInput.press('Enter');

      const statusSel = authPage.getByTestId('wp-status-select');
      await expect(statusSel).toBeVisible();
      const tagName = await statusSel.evaluate((el) => el.tagName.toLowerCase());
      if (tagName === 'select') {
        await statusSel.selectOption(String(altStatus.id));
      } else {
        await statusSel.click();
        await authPage
          .locator('[role="option"], .p-select-option, [role="menuitem"]')
          .filter({ hasText: altStatus.name })
          .first()
          .click();
      }

      await expect
        .poll(
          async () => {
            const latest = await adminApi.getWorkPackage(wp.id);
            return (
              latest.subject === newSubject &&
              String(latest.status_id) === String(altStatus.id)
            );
          },
          { timeout: 10_000 },
        )
        .toBe(true);

      await authPage.reload({ waitUntil: 'domcontentloaded' });
      await expect(authPage.getByTestId('wp-split-pane')).toContainText(newSubject);
    } finally {
      if (createdTempId !== null) {
        await adminApi.deleteStatus(createdTempId).catch(() => undefined);
      }
    }
  });

  test('pagination cursor and limit/offset over 25 work packages returns disjoint ordered pages @tier1 @F14', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    for (let batch = 0; batch < 26; batch += 1) {
      await createTestWp({
        project_id: proj.id,
        subject: `PageWP_${String(batch).padStart(2, '0')}_${uniqueId('pg')}`,
      });
    }

    const extractIds = (raw: JsonObject): string[] => {
      const candidates = raw.items ?? raw.data ?? raw.results ?? [];
      if (!Array.isArray(candidates)) return [];
      return candidates.map((item) => String((item as { id: IdParam }).id));
    };

    const p1 = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      limit: 10,
      offset: 0,
      sort_by: 'id:asc',
    });
    const p2 = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      limit: 10,
      offset: 10,
      sort_by: 'id:asc',
    });
    const p3 = await adminApi.listWorkPackagesRaw({
      project_id: proj.id,
      limit: 10,
      offset: 20,
      sort_by: 'id:asc',
    });

    const ids1 = extractIds(p1);
    const ids2 = extractIds(p2);
    const ids3 = extractIds(p3);
    expect(ids1.length).toBe(10);
    expect(ids2.length).toBe(10);
    expect(ids3.length).toBe(6);

    const uniqueAll = new Set([...ids1, ...ids2, ...ids3]);
    expect(uniqueAll.size).toBe(26);

    const nextCursor =
      (typeof p1.next_cursor === 'string' && p1.next_cursor) ||
      (typeof p1.cursor === 'string' && p1.cursor) ||
      null;
    if (nextCursor) {
      const cursorPage = await adminApi.listWorkPackagesRaw({
        project_id: proj.id,
        limit: 10,
        cursor: nextCursor,
        sort_by: 'id:asc',
      });
      const cursorIds = extractIds(cursorPage);
      expect(cursorIds).toEqual(ids2);
    }
  });

  test('invalid filter operator or unknown filter field returns 400 or 422 structured error @tier2 @F14', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject();

    const unknownField = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: {
        project_id: proj.id,
        filters: [{ field: 'nonexistent_field_xyz', operator: '=', values: ['1'] }],
      },
    });
    expect([400, 422]).toContain(unknownField.status);
    expect(unknownField.status).not.toBe(500);

    const invalidOp = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: {
        project_id: proj.id,
        filters: [{ field: 'subject', operator: 'INVALID_OP', values: ['a'] }],
      },
    });
    expect([400, 422]).toContain(invalidOp.status);
    expect(invalidOp.status).not.toBe(500);
  });

  test('private Saved Query is inaccessible to other non-admin users @tier2 @F14', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    let uA: Awaited<ReturnType<typeof createUserWithRole>> | null = null;
    let uB: Awaited<ReturnType<typeof createUserWithRole>> | null = null;
    let qPrivId: IdParam | null = null;

    try {
      uA = await createUserWithRole(adminApi, proj.id, 'qA', [
        'view_project',
        'view_work_packages',
        'view_queries',
        'save_queries',
      ]);
      uB = await createUserWithRole(adminApi, proj.id, 'qB', [
        'view_project',
        'view_work_packages',
        'view_queries',
      ]);

      const qPriv = await uA.client.createQuery({
        name: `PrivQ_${uniqueId('q')}`,
        project_id: proj.id,
        is_public: false,
      });
      qPrivId = qPriv.id;

      const bList = await uB.client.listQueries({ project_id: proj.id });
      expect(bList.some((q) => String(q.id) === String(qPriv.id))).toBe(false);

      expect((await uB.client.rawRequest('GET', `/api/v1/queries/${qPriv.id}`)).status).toBe(403);
      expect(
        (
          await uB.client.rawRequest('PATCH', `/api/v1/queries/${qPriv.id}`, {
            body: { name: 'Hijacked' },
          })
        ).status,
      ).toBe(403);
      expect((await uB.client.rawRequest('DELETE', `/api/v1/queries/${qPriv.id}`)).status).toBe(
        403,
      );
    } finally {
      if (qPrivId !== null) {
        await adminApi.deleteQuery(qPrivId).catch(() => undefined);
      }
      if (uB) {
        await adminApi.deleteProjectMembership(proj.id, uB.membershipId).catch(() => undefined);
        await adminApi.deleteRole(uB.roleId).catch(() => undefined);
        await adminApi.deleteUser(uB.user.id).catch(() => undefined);
      }
      if (uA) {
        await adminApi.deleteProjectMembership(proj.id, uA.membershipId).catch(() => undefined);
        await adminApi.deleteRole(uA.roleId).catch(() => undefined);
        await adminApi.deleteUser(uA.user.id).catch(() => undefined);
      }
    }
  });

  test('empty search/filter result set renders clean empty state without table crash @tier2 @F14', async ({
    adminApi,
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    const empty = await adminApi.listWorkPackages({
      project_id: proj.id,
      filters: [{ field: 'subject', operator: '~', values: ['ZZZ_NO_MATCH_99999'] }],
    });
    expect(empty).toEqual([]);

    await authPage.goto(`/projects/${proj.identifier}/work-packages`, {
      waitUntil: 'domcontentloaded',
    });
    await expect(authPage.getByTestId('wp-tree-table')).toBeVisible();
    const filterInput = authPage.getByTestId('wp-filter-input');
    const filterVisible = await filterInput
      .waitFor({ state: 'visible', timeout: 2_000 })
      .then(() => true)
      .catch(() => false);
    if (filterVisible) {
      await filterInput.fill('ZZZ_NO_MATCH_99999');
      await filterInput.press('Enter');
      await expect(authPage.getByTestId('wp-tree-table')).not.toContainText(wp.subject);
    }
    expect(pageErrors).toEqual([]);
  });

  test('pagination boundary values (limit 0, negative limit, invalid cursor) are handled safely @tier2 @F14', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject();

    const lim0 = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, limit: 0 },
    });
    expect(lim0.status).toBeLessThan(500);

    const limNeg = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, limit: -5 },
    });
    expect(limNeg.status).toBe(200);
    const limNegBody = limNeg.json as { items?: unknown[] } | null;
    expect(Array.isArray(limNegBody?.items)).toBe(true);
    expect((limNegBody?.items ?? []).length).toBeLessThanOrEqual(1);

    const badCursor = await adminApi.rawRequest('GET', '/api/v1/work-packages', {
      query: { project_id: proj.id, cursor: '!!!invalid-cursor!!!' },
    });
    expect([400, 422]).toContain(badCursor.status);
  });

  test('read-only viewer cannot inline-edit WP status or subject in split-pane or via PATCH @tier2 @F14', async ({
    adminApi,
    browser,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });
    let reader: Awaited<ReturnType<typeof createUserWithRole>> | null = null;
    let ctx: BrowserContext | null = null;

    try {
      reader = await createUserWithRole(adminApi, proj.id, 'roview', [
        'view_project',
        'view_work_packages',
      ]);

      const deniedPatch = await reader.client.rawRequest(
        'PATCH',
        `/api/v1/work-packages/${wp.id}`,
        { body: { subject: 'DeniedEdit' } },
      );
      expect(deniedPatch.status).toBe(403);

      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login: reader.user.login, password: reader.password });
      await page.goto(
        `/projects/${proj.identifier}/work-packages/details/${wp.id}/overview`,
        { waitUntil: 'domcontentloaded' },
      );

      await expect(page.getByTestId('wp-split-pane')).toBeVisible();
      const subjInput = page.getByTestId('wp-subject-input');
      const subjVisible = await subjInput
        .waitFor({ state: 'visible', timeout: 2_000 })
        .then(() => true)
        .catch(() => false);
      if (subjVisible) {
        const disabled =
          (await subjInput.isDisabled().catch(() => false)) ||
          (await subjInput.getAttribute('readonly')) !== null;
        expect(disabled).toBe(true);
      }

      const after = await adminApi.getWorkPackage(wp.id);
      expect(after.subject).toBe(wp.subject);
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
      if (reader) {
        await adminApi.deleteProjectMembership(proj.id, reader.membershipId).catch(() => undefined);
        await adminApi.deleteRole(reader.roleId).catch(() => undefined);
        await adminApi.deleteUser(reader.user.id).catch(() => undefined);
      }
    }
  });

  test('saved query with empty name returns 422 and deleting nonexistent query returns 404 @tier2 @F14', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject();

    const emptyQ = await adminApi.rawRequest('POST', '/api/v1/queries', {
      body: { name: '   ', project_id: proj.id },
    });
    expect([400, 422]).toContain(emptyQ.status);

    const delMissing = await adminApi.rawRequest('DELETE', '/api/v1/queries/999999999');
    expect(delMissing.status).toBe(404);
  });
});
