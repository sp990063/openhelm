import { test as base, expect, type Locator, type Page } from '@playwright/test';
import {
  type CreateWorkPackageRequest,
  type EnabledModule,
  type IdParam,
  OpenHelmApiClient,
  type ProjectDto,
  type WorkPackageDto,
} from './api';
import { loginViaApi, loginViaUi, uniqueIdentifier, uniqueSuffix } from './auth';
import { type BilingualPair, expectBilingualText, type LocaleCode } from './i18n';

export interface CreateTestProjectOptions {
  identifier?: string;
  name?: string;
  description?: string;
  parent_id?: IdParam | null;
  public?: boolean;
  modules?: EnabledModule[];
}

export interface CreateTestWpOptions extends Partial<CreateWorkPackageRequest> {
  project_id?: IdParam;
  subject?: string;
}

export interface OpenHelmFixtures {
  api: OpenHelmApiClient;
  adminApi: OpenHelmApiClient;
  apiClient: OpenHelmApiClient;
  uniqueId: (prefix?: string) => string;
  createTestProject: (opts?: CreateTestProjectOptions) => Promise<ProjectDto>;
  createTestWp: (opts?: CreateTestWpOptions) => Promise<WorkPackageDto>;
  authPage: Page;
  bilingualAssert: (
    locator: Locator,
    expected: BilingualPair,
    locale?: LocaleCode,
  ) => Promise<void>;
}

function getAdminCredentials(): { login: string; password: string } {
  return {
    login: process.env.OPENHELM_ADMIN_USER || 'admin',
    password: process.env.OPENHELM_ADMIN_PASSWORD || 'admin1234',
  };
}

export const test = base.extend<OpenHelmFixtures>({
  api: async ({}, use) => {
    const client = new OpenHelmApiClient();
    await use(client);
  },

  apiClient: async ({ api }, use) => {
    await use(api);
  },

  adminApi: async ({}, use) => {
    const client = new OpenHelmApiClient();
    const creds = getAdminCredentials();
    await loginViaApi(client, {
      login: creds.login,
      password: creds.password,
    });
    await use(client);
  },

  uniqueId: async ({}, use) => {
    await use((prefix?: string) => uniqueSuffix(prefix));
  },

  createTestProject: async ({ adminApi }, use) => {
    const createdProjectIds: IdParam[] = [];

    const createProject = async (opts?: CreateTestProjectOptions): Promise<ProjectDto> => {
      const identifier = opts?.identifier ?? uniqueIdentifier('proj');
      const project = await adminApi.createProject({
        identifier,
        name: opts?.name ?? `E2E Project ${identifier}`,
        description: opts?.description,
        parent_id: opts?.parent_id ?? null,
        public: opts?.public ?? false,
      });
      createdProjectIds.push(project.id);

      if (opts?.modules && opts.modules.length > 0) {
        await adminApi.updateProjectModules(project.id, opts.modules);
      }

      return project;
    };

    await use(createProject);

    for (let i = createdProjectIds.length - 1; i >= 0; i -= 1) {
      const id = createdProjectIds[i];
      if (id === undefined) {
        continue;
      }
      try {
        await adminApi.deleteProject(id);
      } catch {
        // Ignore already-deleted projects during reverse-order cleanup
      }
    }
  },

  createTestWp: async ({ adminApi, createTestProject }, use) => {
    const createdWpIds: IdParam[] = [];

    const createWp = async (opts?: CreateTestWpOptions): Promise<WorkPackageDto> => {
      let projectId = opts?.project_id;
      if (projectId === undefined) {
        const project = await createTestProject();
        projectId = project.id;
      }

      const { project_id: _ignoredProjectId, subject, ...rest } = opts ?? {};
      const wp = await adminApi.createWorkPackage({
        ...rest,
        project_id: projectId,
        subject: subject ?? `E2E WP ${uniqueSuffix('wp')}`,
      });
      createdWpIds.push(wp.id);
      return wp;
    };

    await use(createWp);

    for (let i = createdWpIds.length - 1; i >= 0; i -= 1) {
      const id = createdWpIds[i];
      if (id === undefined) {
        continue;
      }
      try {
        await adminApi.deleteWorkPackage(id);
      } catch {
        // Ignore already-deleted work packages during reverse-order cleanup
      }
    }
  },

  authPage: async ({ page }, use) => {
    const creds = getAdminCredentials();
    await loginViaUi(page, {
      login: creds.login,
      password: creds.password,
    });
    await use(page);
  },

  bilingualAssert: async ({}, use) => {
    await use(async (locator: Locator, expected: BilingualPair, locale?: LocaleCode) => {
      await expectBilingualText(locator, expected, locale);
    });
  },
});

export { expect };
