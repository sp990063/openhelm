import type { BrowserContext } from '@playwright/test';
import {
  type AdminUserDto,
  type IdParam,
  OpenHelmApiClient,
  type RoleDto,
  unwrapList,
} from '../../helpers/api';
import { loginViaApi, loginViaUi, uniqueIdentifier } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import { assertNoMissingI18nKeys, getCurrentLocale, switchLanguage } from '../../helpers/i18n';

interface MemberAccount {
  user: AdminUserDto;
  password: string;
  client: OpenHelmApiClient;
}

async function createMemberAccount(
  adminApi: OpenHelmApiClient,
  prefix: string,
  admin = false,
): Promise<MemberAccount> {
  const suffix = `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
  const password = 'MemberUser123!';
  const user = await adminApi.createUser({
    login: suffix,
    email: `${suffix}@openhelm.local`,
    password,
    first_name: 'Member',
    last_name: prefix,
    admin,
    active: true,
  });
  const client = new OpenHelmApiClient();
  await loginViaApi(client, { login: user.login, password });
  return { user, password, client };
}

async function createScopedRole(
  adminApi: OpenHelmApiClient,
  name: string,
  permissions: string[],
): Promise<RoleDto> {
  return adminApi.createRole({ name, permissions });
}

test.describe('F10–F11: OpenProject-Faithful Shell, Projects (ltree), Modules & RBAC', () => {
  // =========================================================================
  // F10 — OpenProject-Faithful Shell & Navigation (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('top navigation bar renders all shell controls and zero out-of-scope modules @tier1 @F10', async ({
    authPage,
  }) => {
    await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });

    await expect(authPage.getByTestId('project-switcher')).toBeVisible();
    await expect(authPage.getByTestId('quick-add-btn')).toBeVisible();
    await expect(authPage.getByTestId('notification-bell')).toBeVisible();
    await expect(authPage.getByTestId('lang-toggle')).toBeVisible();
    await expect(authPage.getByTestId('user-menu')).toBeVisible();

    const searchInput = authPage
      .locator(
        'header input[type="search"], header input[role="searchbox"], header [data-testid*="search"], input[placeholder*="Search" i], input[placeholder*="搜尋"]',
      )
      .first();
    await expect(searchInput).toBeVisible();

    const oosRegex =
      /\b(Meetings|News|Forums|Documents|Budgets|Storages|GitHub|GitLab|BIM|Repositories)\b/i;

    for (const locale of ['en', 'zh-HK'] as const) {
      await switchLanguage(authPage, locale);
      const navText = await authPage.locator('header, nav, aside').allInnerTexts();
      const joined = navText.join(' ');
      expect(joined).not.toMatch(oosRegex);
      await assertNoMissingI18nKeys(authPage);
    }
  });

  test('project switcher dropdown lists accessible projects and switches route to selected project @tier1 @F10', async ({
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const p1 = await createTestProject({ name: `SwitcherAlpha_${uniqueId('p1')}` });
    const p2 = await createTestProject({ name: `SwitcherBeta_${uniqueId('p2')}` });

    await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
    await authPage.getByTestId('project-switcher').click();

    const dropdown = authPage
      .locator('[role="listbox"], [role="menu"], [role="dialog"], .p-select-overlay, .p-popover')
      .first();
    await expect(dropdown).toBeVisible();
    await expect(dropdown).toContainText(p1.name);
    await expect(dropdown).toContainText(p2.name);

    await dropdown.getByText(p1.name, { exact: false }).first().click();
    await authPage.waitForURL(new RegExp(`/projects/${p1.identifier}/overview`), {
      timeout: 15_000,
    });
    await expect(authPage.locator('body')).toContainText(p1.name);
  });

  test('left sidebar displays all enabled in-scope module links and navigates between modules @tier1 @F10', async ({
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject({
      modules: [
        'work_package_tracking',
        'gantt',
        'boards',
        'backlogs',
        'calendar',
        'team_planner',
        'wiki',
        'time_and_costs',
      ],
    });

    await authPage.goto(`/projects/${proj.identifier}/overview`, {
      waitUntil: 'domcontentloaded',
    });

    const sidebar = authPage
      .locator('aside, nav[aria-label*="sidebar" i], [data-testid="sidebar"]')
      .first();
    await expect(sidebar).toBeVisible();

    const expectedRoutes = [
      `/projects/${proj.identifier}/overview`,
      `/projects/${proj.identifier}/work-packages`,
      `/projects/${proj.identifier}/gantt`,
      `/projects/${proj.identifier}/boards`,
      `/projects/${proj.identifier}/backlogs`,
      `/projects/${proj.identifier}/calendar`,
      `/projects/${proj.identifier}/team-planner`,
      `/projects/${proj.identifier}/wiki`,
      `/projects/${proj.identifier}/time-costs`,
      `/projects/${proj.identifier}/settings`,
    ];

    for (const hrefSub of expectedRoutes) {
      await expect(sidebar.locator(`a[href*="${hrefSub}"]`).first()).toBeVisible();
    }

    await sidebar
      .locator(`a[href*="/projects/${proj.identifier}/work-packages"]`)
      .first()
      .click();
    await authPage.waitForURL(new RegExp(`/projects/${proj.identifier}/work-packages`), {
      timeout: 15_000,
    });

    await sidebar
      .locator(`a[href*="/projects/${proj.identifier}/settings"]`)
      .first()
      .click();
    await authPage.waitForURL(new RegExp(`/projects/${proj.identifier}/settings`), {
      timeout: 15_000,
    });
  });

  test('Work Packages (#id) terminology and split-screen detail routes work consistently in en and zh-HK @tier1 @F10', async ({
    authPage,
    createTestProject,
    createTestWp,
  }) => {
    const proj = await createTestProject();
    const wp = await createTestWp({ project_id: proj.id });

    await authPage.goto(
      `/projects/${proj.identifier}/work-packages/details/${wp.id}/overview`,
      { waitUntil: 'domcontentloaded' },
    );

    await switchLanguage(authPage, 'en');
    await expect(authPage.getByTestId('wp-split-pane')).toContainText(`#${wp.id}`);
    await expect(authPage.locator('body')).toContainText(/Work Packages/i);
    await assertNoMissingI18nKeys(authPage);

    await switchLanguage(authPage, 'zh-HK');
    await expect(authPage.getByTestId('wp-split-pane')).toContainText(`#${wp.id}`);
    await assertNoMissingI18nKeys(authPage);
  });

  test('quick-add button creates a work package and top-bar search locates it by #id and subject @tier1 @F10', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const proj = await createTestProject();
    const subject = `QuickAdd ${uniqueId('qa')}`;

    try {
      await authPage.goto(`/projects/${proj.identifier}/work-packages`, {
        waitUntil: 'domcontentloaded',
      });
      await authPage.getByTestId('quick-add-btn').click();

      const wpMenuOption = authPage
        .locator('[role="menuitem"], [role="option"]')
        .filter({ hasText: /Work\s*Package|任務|工作包/i })
        .first();
      const subjectInput = authPage
        .locator(
          '[data-testid="wp-subject-input"], input[name="subject"], [role="dialog"] input[type="text"]',
        )
        .first();
      await expect(wpMenuOption.or(subjectInput).first()).toBeVisible({ timeout: 5_000 });
      if (await wpMenuOption.isVisible().catch(() => false)) {
        await wpMenuOption.click();
      }

      await expect(subjectInput).toBeVisible();
      await subjectInput.fill(subject);

      const submitBtn = authPage
        .locator('[role="dialog"] button[type="submit"], button[data-testid="wp-save-btn"], button[type="submit"]')
        .first();
      await submitBtn.click();

      await expect(authPage.getByTestId('wp-tree-table')).toContainText(subject);

      const wps = await adminApi.listWorkPackages({ project_id: proj.id });
      const created = wps.find((w) => w.subject === subject);
      expect(created).toBeDefined();
      if (!created) return;

      const searchInput = authPage
        .locator(
          'header input[type="search"], header input[role="searchbox"], header [data-testid*="search"]',
        )
        .first();
      await searchInput.fill(`#${created.id}`);
      await searchInput.press('Enter');

      await expect(authPage.locator('body')).toContainText(subject);
    } finally {
      const wps = await adminApi.listWorkPackages({ project_id: proj.id }).catch(() => []);
      for (const w of wps) {
        if (w.subject === subject) {
          await adminApi.deleteWorkPackage(w.id).catch(() => undefined);
        }
      }
    }
  });

  test('notification bell opens notifications view and user menu supports profile and logout @tier1 @F10', async ({
    browser,
  }) => {
    const login = process.env.OPENHELM_ADMIN_USER || 'admin';
    const password = process.env.OPENHELM_ADMIN_PASSWORD || 'admin1234';

    let ctx: BrowserContext | null = null;
    try {
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      await loginViaUi(page, { login, password });
      await page.goto('/my/page', { waitUntil: 'domcontentloaded' });

      await page.getByTestId('notification-bell').click();
      const notifDrawer = page.locator('[role="dialog"], .p-drawer').first();
      await expect(notifDrawer).toBeVisible();
      const closeDrawerBtn = notifDrawer
        .locator('button[aria-label*="Close" i], .p-drawer-close-button')
        .first();
      if (await closeDrawerBtn.isVisible().catch(() => false)) {
        await closeDrawerBtn.click();
      } else {
        await page.keyboard.press('Escape');
      }
      await expect(notifDrawer).not.toBeVisible();
      await expect(page.locator('.p-drawer-mask')).toHaveCount(0);

      await page.getByTestId('user-menu').click();
      const menuPopup = page
        .locator('[role="menu"], .p-menu, .p-popover, [data-testid="user-menu-dropdown"]')
        .first();
      await expect(menuPopup).toBeVisible();
      await expect(menuPopup).toContainText(new RegExp(login, 'i'));

      const logoutBtn = page
        .locator('[data-testid="logout-btn"], [role="menuitem"], button, a')
        .filter({ hasText: /Log\s*out|Sign\s*out|登出/i })
        .first();
      await logoutBtn.click();
      await page.waitForURL(/\/login/, { timeout: 15_000 });

      await page.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await page.waitForURL(/\/login/, { timeout: 15_000 });
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
    }
  });

  test('unauthenticated access to protected shell routes redirects to /login @tier2 @F10', async ({
    browser,
  }) => {
    let ctx: BrowserContext | null = null;
    try {
      ctx = await browser.newContext();
      const page = await ctx.newPage();
      const protectedRoutes = [
        '/my/page',
        '/projects',
        '/work-packages',
        '/admin/users',
        '/notifications',
      ];
      for (const route of protectedRoutes) {
        await page.goto(route, { waitUntil: 'domcontentloaded' });
        await page.waitForURL(/\/login/, { timeout: 15_000 });
        await expect(page.locator('form').first()).toBeVisible();
        await expect(page.getByTestId('wp-tree-table')).toHaveCount(0);
      }
    } finally {
      if (ctx) {
        await ctx.close().catch(() => undefined);
      }
    }
  });

  test('navigating to an unknown project identifier renders 404 not-found UI without pageerror @tier2 @F10', async ({
    authPage,
  }) => {
    const pageErrors: string[] = [];
    authPage.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    const missingIdent = uniqueIdentifier('missing');
    await authPage.goto(`/projects/${missingIdent}/work-packages`, {
      waitUntil: 'domcontentloaded',
    });

    await expect(authPage.locator('body')).toContainText(/404|not\s*found|找不到/i);
    await expect(authPage.getByTestId('wp-tree-table')).toHaveCount(0);
    expect(pageErrors).toEqual([]);
  });

  test('disabling a project module hides its link from the left sidebar @tier2 @F10', async ({
    adminApi,
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    await adminApi.updateProjectModules(proj.id, ['work_package_tracking']);

    await authPage.goto(`/projects/${proj.identifier}/overview`, {
      waitUntil: 'domcontentloaded',
    });
    const sidebar = authPage
      .locator('aside, nav[aria-label*="sidebar" i], [data-testid="sidebar"]')
      .first();
    await expect(sidebar).toBeVisible();
    await expect(
      sidebar.locator(`a[href*="/projects/${proj.identifier}/work-packages"]`).first(),
    ).toBeVisible();
    await expect(sidebar.locator(`a[href*="/projects/${proj.identifier}/wiki"]`)).toHaveCount(0);
    await expect(sidebar.locator(`a[href*="/projects/${proj.identifier}/boards"]`)).toHaveCount(0);
    await expect(sidebar.locator(`a[href*="/projects/${proj.identifier}/gantt"]`)).toHaveCount(0);
  });

  test('responsive mobile and tablet viewports avoid horizontal overflow and keep top-bar controls accessible @tier2 @F10', async ({
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject();

    for (const vp of [
      { width: 390, height: 844 },
      { width: 768, height: 1024 },
    ]) {
      await authPage.setViewportSize(vp);
      await authPage.goto(`/projects/${proj.identifier}/work-packages`, {
        waitUntil: 'domcontentloaded',
      });

      const noOverflow = await authPage.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth + 2,
      );
      expect(noOverflow).toBe(true);
      await expect(authPage.getByTestId('lang-toggle')).toBeVisible();
      await expect(authPage.getByTestId('user-menu')).toBeVisible();
    }
  });

  test('keyboard navigation operates project-switcher, quick-add-btn, lang-toggle, and user-menu @tier2 @F10', async ({
    authPage,
  }) => {
    await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });

    const switcher = authPage.getByTestId('project-switcher');
    await switcher.focus();
    await expect(switcher).toBeFocused();
    await authPage.keyboard.press('Enter');
    const switcherPopup = authPage
      .locator('[role="listbox"], [role="menu"], [role="dialog"], .p-select-overlay, .p-popover')
      .first();
    await expect(switcherPopup).toBeVisible();
    await authPage.keyboard.press('Escape');
    await expect(switcherPopup).not.toBeVisible();

    const userMenu = authPage.getByTestId('user-menu');
    await userMenu.focus();
    await expect(userMenu).toBeFocused();
    await authPage.keyboard.press('Enter');
    const userPopup = authPage
      .locator('[role="menu"], .p-menu, .p-popover, [data-testid="user-menu-dropdown"]')
      .first();
    await expect(userPopup).toBeVisible();
    await authPage.keyboard.press('Escape');
    await expect(userPopup).not.toBeVisible();

    const quickAdd = authPage.getByTestId('quick-add-btn');
    await quickAdd.focus();
    await expect(quickAdd).toBeFocused();
    await authPage.keyboard.press('Enter');
    const quickAddPopup = authPage
      .locator('[role="menu"], [role="dialog"], .p-menu, .p-popover, [data-testid="wp-subject-input"]')
      .first();
    await expect(quickAddPopup).toBeVisible();
    await authPage.keyboard.press('Escape');
    await expect(quickAddPopup).not.toBeVisible();

    const localeBefore = await getCurrentLocale(authPage);
    const langToggle = authPage.getByTestId('lang-toggle');
    await langToggle.focus();
    await expect(langToggle).toBeFocused();
    await authPage.keyboard.press('Enter');
    const langPopup = authPage
      .locator('[role="listbox"], [role="menu"], .p-select-overlay, .p-menu, .p-popover')
      .first();
    const popupAppeared = await langPopup
      .waitFor({ state: 'visible', timeout: 2_000 })
      .then(() => true)
      .catch(() => false);
    if (popupAppeared) {
      await authPage.keyboard.press('Escape');
      await expect(langPopup).not.toBeVisible();
    } else {
      let activated = (await getCurrentLocale(authPage)) !== localeBefore;
      if (!activated) {
        await authPage.keyboard.press('Space');
        const spacePopup = await langPopup
          .waitFor({ state: 'visible', timeout: 2_000 })
          .then(() => true)
          .catch(() => false);
        activated = spacePopup || (await getCurrentLocale(authPage)) !== localeBefore;
      }
      expect(activated).toBe(true);
      if (await langPopup.isVisible().catch(() => false)) {
        await authPage.keyboard.press('Escape');
        await expect(langPopup).not.toBeVisible();
      }
      await switchLanguage(authPage, localeBefore === 'zh-HK' ? 'zh-HK' : 'en');
    }
  });

  test('zero missing i18n keys across shell and admin pages in zh-HK and en @tier2 @F10', async ({
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    const pages = [
      '/my/page',
      '/projects',
      `/projects/${proj.identifier}/work-packages`,
      '/admin/users',
    ];

    for (const locale of ['zh-HK', 'en'] as const) {
      await authPage.goto('/my/page', { waitUntil: 'domcontentloaded' });
      await switchLanguage(authPage, locale);
      for (const route of pages) {
        await authPage.goto(route, { waitUntil: 'domcontentloaded' });
        await expect(authPage.locator('body')).toBeVisible();
        await assertNoMissingI18nKeys(authPage);
      }
    }
  });

  // =========================================================================
  // F11 — Projects (ltree), Modules & RBAC (6 @tier1 + 6 @tier2)
  // =========================================================================

  test('unlimited nested ltree subprojects maintain ancestor-descendant path and list hierarchy @tier1 @F11', async ({
    adminApi,
    authPage,
    createTestProject,
    uniqueId,
  }) => {
    const root = await createTestProject({ name: `TreeRoot_${uniqueId('t')}` });
    const child = await createTestProject({
      name: `TreeChild_${uniqueId('t')}`,
      parent_id: root.id,
    });
    const grandchild = await createTestProject({
      name: `TreeGrand_${uniqueId('t')}`,
      parent_id: child.id,
    });
    const leaf = await createTestProject({
      name: `TreeLeaf_${uniqueId('t')}`,
      parent_id: grandchild.id,
    });

    const fetchedLeaf = await adminApi.getProject(leaf.id);
    expect(String(fetchedLeaf.parent_id)).toBe(String(grandchild.id));
    if (fetchedLeaf.path) {
      expect(fetchedLeaf.path.split('.').length).toBe(4);
    }

    const list = await adminApi.listProjects();
    for (const item of [root, child, grandchild, leaf]) {
      expect(list.some((p) => String(p.id) === String(item.id))).toBe(true);
    }

    await authPage.goto('/projects', { waitUntil: 'domcontentloaded' });
    const body = authPage.locator('body');
    await expect(body).toContainText(root.name);
    await expect(body).toContainText(leaf.name);
  });

  test('per-project enabled_modules toggle persists via API and settings modules UI @tier1 @F11', async ({
    adminApi,
    authPage,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    await adminApi.updateProjectModules(proj.id, ['work_package_tracking', 'wiki']);

    const getEnabledModuleList = async (): Promise<string[]> => {
      const m = await adminApi.getProjectModules(proj.id);
      if (Array.isArray(m)) {
        return m;
      }
      const obj = m as { enabled_modules?: unknown; items?: string[]; data?: string[]; results?: string[] };
      if (Array.isArray(obj.enabled_modules)) {
        return obj.enabled_modules.map(String);
      }
      return unwrapList(obj).map(String);
    };
    expect(await getEnabledModuleList()).toContain('wiki');

    await authPage.goto(`/projects/${proj.identifier}/settings/modules`, {
      waitUntil: 'domcontentloaded',
    });
    const boardsToggle = authPage
      .locator('label, [role="checkbox"], input[type="checkbox"]')
      .filter({ hasText: /Boards|看板/i })
      .first();
    await expect(boardsToggle).toBeVisible();
    await boardsToggle.click();

    const saveBtn = authPage
      .locator('button:visible')
      .filter({ hasText: /Save|Update|儲存/i })
      .first();
    await expect(saveBtn).toBeVisible();
    await saveBtn.click();

    await expect
      .poll(async () => (await getEnabledModuleList()).includes('boards'), { timeout: 10_000 })
      .toBe(true);

    await authPage.reload({ waitUntil: 'domcontentloaded' });
    expect(await getEnabledModuleList()).toContain('boards');
  });

  test('user project membership with custom RBAC role grants scoped WP read and write permissions @tier1 @F11', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const proj = await createTestProject({ public: false });
    let userId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let membershipId: IdParam | null = null;
    let createdWpId: IdParam | null = null;

    try {
      const u1 = await createMemberAccount(adminApi, 'f11u');
      userId = u1.user.id;

      const role = await createScopedRole(adminApi, `ScopedEdit_${uniqueId('r')}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
        'edit_work_packages',
      ]);
      roleId = role.id;

      const membership = await adminApi.createProjectMembership(proj.id, {
        user_id: u1.user.id,
        role_ids: [role.id],
      });
      membershipId = membership.id;

      const fetchedProj = await u1.client.getProject(proj.identifier);
      expect(String(fetchedProj.id)).toBe(String(proj.id));

      const wp = await u1.client.createWorkPackage({
        project_id: proj.id,
        subject: `MemberWP ${uniqueId('wp')}`,
      });
      createdWpId = wp.id;

      const updated = await u1.client.updateWorkPackage(wp.id, {
        subject: `MemberWP Updated ${uniqueId('wp')}`,
      });
      expect(updated.subject).toContain('MemberWP Updated');
    } finally {
      if (createdWpId !== null) {
        await adminApi.deleteWorkPackage(createdWpId).catch(() => undefined);
      }
      if (membershipId !== null) {
        await adminApi.deleteProjectMembership(proj.id, membershipId).catch(() => undefined);
      }
      if (roleId !== null) {
        await adminApi.deleteRole(roleId).catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('group project membership inherits RBAC permissions for all group members @tier1 @F11', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const proj = await createTestProject({ public: false });
    let userId: IdParam | null = null;
    let groupId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let membershipId: IdParam | null = null;
    let createdWpId: IdParam | null = null;

    try {
      const u1 = await createMemberAccount(adminApi, 'f11grp');
      userId = u1.user.id;

      const group = await adminApi.createGroup({ name: `ProjGrp_${uniqueId('g')}` });
      groupId = group.id;

      const role = await createScopedRole(adminApi, `GrpRole_${uniqueId('r')}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
      ]);
      roleId = role.id;

      await adminApi.addGroupMember(group.id, u1.user.id);
      const membership = await adminApi.createProjectMembership(proj.id, {
        group_id: group.id,
        role_ids: [role.id],
      });
      membershipId = membership.id;

      const projects = await u1.client.listProjects();
      expect(projects.some((p) => String(p.id) === String(proj.id))).toBe(true);

      const wp = await u1.client.createWorkPackage({
        project_id: proj.id,
        subject: `GrpMemberWP ${uniqueId('wp')}`,
      });
      createdWpId = wp.id;

      const wps = await u1.client.listWorkPackages({ project_id: proj.id });
      expect(wps.some((w) => String(w.id) === String(wp.id))).toBe(true);
    } finally {
      if (createdWpId !== null) {
        await adminApi.deleteWorkPackage(createdWpId).catch(() => undefined);
      }
      if (membershipId !== null) {
        await adminApi.deleteProjectMembership(proj.id, membershipId).catch(() => undefined);
      }
      if (roleId !== null) {
        await adminApi.deleteRole(roleId).catch(() => undefined);
      }
      if (groupId !== null) {
        await adminApi.deleteGroup(groupId).catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('public vs private project visibility controls non-member discovery @tier1 @F11', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const pubProj = await createTestProject({ public: true });
    const privProj = await createTestProject({ public: false });
    const pubWp = await createTestWp({ project_id: pubProj.id });
    let userId: IdParam | null = null;

    try {
      const u1 = await createMemberAccount(adminApi, 'f11vis');
      userId = u1.user.id;

      const visible = await u1.client.listProjects();
      expect(visible.some((p) => String(p.id) === String(pubProj.id))).toBe(true);
      expect(visible.some((p) => String(p.id) === String(privProj.id))).toBe(false);

      const gotPub = await u1.client.getProject(pubProj.identifier);
      expect(String(gotPub.id)).toBe(String(pubProj.id));

      const pubWps = await u1.client.listWorkPackages({ project_id: pubProj.id });
      expect(pubWps.some((w) => String(w.id) === String(pubWp.id))).toBe(true);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('project CRUD works by numeric ID and string identifier including update and delete @tier1 @F11', async ({
    adminApi,
    uniqueId,
  }) => {
    const identifier = uniqueIdentifier('crud');
    let createdId: IdParam | null = null;

    try {
      const created = await adminApi.createProject({
        identifier,
        name: `CRUD Proj ${uniqueId('p')}`,
        description: 'v1',
        public: false,
      });
      createdId = created.id;

      const byIdent = await adminApi.getProject(created.identifier);
      const byId = await adminApi.getProject(created.id);
      expect(String(byIdent.id)).toBe(String(byId.id));
      expect(byIdent.identifier).toBe(byId.identifier);

      const newName = `CRUD Updated ${uniqueId('p')}`;
      const updated = await adminApi.updateProject(created.identifier, {
        name: newName,
        public: true,
      });
      expect(updated.name).toBe(newName);
      expect(updated.public).toBe(true);

      await adminApi.deleteProject(created.identifier);
      createdId = null;
      const afterDel = await adminApi.rawRequest('GET', `/api/v1/projects/${created.id}`);
      expect(afterDel.status).toBe(404);
    } finally {
      if (createdId !== null) {
        await adminApi.deleteProject(createdId).catch(() => undefined);
      }
    }
  });

  test('non-member accessing private project or its work packages receives 403 or 404 @tier2 @F11', async ({
    adminApi,
    createTestProject,
    createTestWp,
  }) => {
    const privProj = await createTestProject({ public: false });
    const wp = await createTestWp({ project_id: privProj.id });
    let userId: IdParam | null = null;

    try {
      const u1 = await createMemberAccount(adminApi, 'f11non');
      userId = u1.user.id;

      const getProj = await u1.client.rawRequest('GET', `/api/v1/projects/${privProj.id}`);
      expect([403, 404]).toContain(getProj.status);

      const listWps = await u1.client.rawRequest('GET', '/api/v1/work-packages', {
        query: { project_id: privProj.id },
      });
      if (listWps.status === 200 && listWps.json !== null) {
        const items = unwrapList(listWps.json as Array<{ id: number | string }>);
        expect(items.some((w) => String(w.id) === String(wp.id))).toBe(false);
      } else {
        expect([403, 404]).toContain(listWps.status);
      }

      const getWp = await u1.client.rawRequest('GET', `/api/v1/work-packages/${wp.id}`);
      expect([403, 404]).toContain(getWp.status);

      const createWp = await u1.client.rawRequest('POST', '/api/v1/work-packages', {
        body: { project_id: privProj.id, subject: 'Unauthorized' },
      });
      expect([403, 404]).toContain(createWp.status);
    } finally {
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('accessing disabled module API endpoint on a project returns 403 or 404 @tier2 @F11', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject();
    await adminApi.updateProjectModules(proj.id, ['work_package_tracking']);

    const wikiGet = await adminApi.rawRequest('GET', `/api/v1/projects/${proj.id}/wiki/pages`);
    expect([403, 404]).toContain(wikiGet.status);

    const boardsGet = await adminApi.rawRequest('GET', `/api/v1/projects/${proj.id}/boards`);
    expect([403, 404]).toContain(boardsGet.status);

    const wikiPost = await adminApi.rawRequest('POST', `/api/v1/projects/${proj.id}/wiki/pages`, {
      body: { title: 'Blocked', slug: 'blocked', content: 'x' },
    });
    expect([403, 404]).toContain(wikiPost.status);
  });

  test('circular parent project assignment is rejected with 422 without corrupting ltree path @tier2 @F11', async ({
    adminApi,
    createTestProject,
  }) => {
    const root = await createTestProject();
    const child = await createTestProject({ parent_id: root.id });

    const selfParent = await adminApi.rawRequest('PATCH', `/api/v1/projects/${root.id}`, {
      body: { parent_id: root.id },
    });
    expect([400, 409, 422]).toContain(selfParent.status);

    const cycleParent = await adminApi.rawRequest('PATCH', `/api/v1/projects/${root.id}`, {
      body: { parent_id: child.id },
    });
    expect([400, 409, 422]).toContain(cycleParent.status);

    const fetchedRoot = await adminApi.getProject(root.id);
    expect(fetchedRoot.parent_id ?? null).toBeNull();
  });

  test('duplicate project identifier and invalid identifier format are rejected @tier2 @F11', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject();

    const dup = await adminApi.rawRequest('POST', '/api/v1/projects', {
      body: { identifier: proj.identifier, name: 'Duplicate Identifier' },
    });
    expect([400, 409, 422]).toContain(dup.status);

    const badFormat = await adminApi.rawRequest('POST', '/api/v1/projects', {
      body: { identifier: 'Invalid Upper Space!', name: 'Bad Identifier' },
    });
    expect([400, 422]).toContain(badFormat.status);
  });

  test('revoking user membership or stripping role permission immediately blocks mutations @tier2 @F11', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const proj = await createTestProject({ public: false });
    const wp = await createTestWp({ project_id: proj.id });
    let userId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let membershipId: IdParam | null = null;

    try {
      const u1 = await createMemberAccount(adminApi, 'f11rev');
      userId = u1.user.id;

      const role = await createScopedRole(adminApi, `RevokeEdit_${uniqueId('r')}`, [
        'view_project',
        'view_work_packages',
        'edit_work_packages',
      ]);
      roleId = role.id;

      const membership = await adminApi.createProjectMembership(proj.id, {
        user_id: u1.user.id,
        role_ids: [role.id],
      });
      membershipId = membership.id;

      const okUpdate = await u1.client.updateWorkPackage(wp.id, { subject: 'ok1' });
      expect(okUpdate.subject).toBe('ok1');

      await adminApi.updateRole(role.id, {
        permissions: ['view_project', 'view_work_packages'],
      });

      const blockedEdit = await u1.client.rawRequest('PATCH', `/api/v1/work-packages/${wp.id}`, {
        body: { subject: 'blocked' },
      });
      expect(blockedEdit.status).toBe(403);

      await adminApi.deleteProjectMembership(proj.id, membership.id);
      membershipId = null;
      const afterRevoke = await u1.client.rawRequest('GET', `/api/v1/projects/${proj.id}`);
      expect([403, 404]).toContain(afterRevoke.status);
    } finally {
      if (membershipId !== null) {
        await adminApi.deleteProjectMembership(proj.id, membershipId).catch(() => undefined);
      }
      if (roleId !== null) {
        await adminApi.deleteRole(roleId).catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });

  test('removing user from group revokes project permissions inherited via group membership @tier2 @F11', async ({
    adminApi,
    createTestProject,
    uniqueId,
  }) => {
    const proj = await createTestProject({ public: false });
    let userId: IdParam | null = null;
    let groupId: IdParam | null = null;
    let roleId: IdParam | null = null;
    let membershipId: IdParam | null = null;

    try {
      const u1 = await createMemberAccount(adminApi, 'f11grm');
      userId = u1.user.id;

      const group = await adminApi.createGroup({ name: `RevGrp_${uniqueId('g')}` });
      groupId = group.id;

      const role = await createScopedRole(adminApi, `RevGrpRole_${uniqueId('r')}`, [
        'view_project',
        'view_work_packages',
        'add_work_packages',
      ]);
      roleId = role.id;

      await adminApi.addGroupMember(group.id, u1.user.id);
      const membership = await adminApi.createProjectMembership(proj.id, {
        group_id: group.id,
        role_ids: [role.id],
      });
      membershipId = membership.id;

      const okProj = await u1.client.getProject(proj.id);
      expect(String(okProj.id)).toBe(String(proj.id));

      await adminApi.removeGroupMember(group.id, u1.user.id);

      const deniedGet = await u1.client.rawRequest('GET', `/api/v1/projects/${proj.id}`);
      expect([403, 404]).toContain(deniedGet.status);

      const deniedPost = await u1.client.rawRequest('POST', '/api/v1/work-packages', {
        body: { project_id: proj.id, subject: 'blocked' },
      });
      expect([403, 404]).toContain(deniedPost.status);
    } finally {
      if (membershipId !== null) {
        await adminApi.deleteProjectMembership(proj.id, membershipId).catch(() => undefined);
      }
      if (roleId !== null) {
        await adminApi.deleteRole(roleId).catch(() => undefined);
      }
      if (groupId !== null) {
        await adminApi.deleteGroup(groupId).catch(() => undefined);
      }
      if (userId !== null) {
        await adminApi.deleteUser(userId).catch(() => undefined);
      }
    }
  });
});
