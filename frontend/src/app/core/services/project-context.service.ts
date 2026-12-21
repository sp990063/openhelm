import { computed, inject, Injectable, signal } from '@angular/core';
import { catchError, firstValueFrom, of } from 'rxjs';
import { MyProjectPermissionsDto } from '../models/project.models';
import { EnabledModule, ProjectDto } from '../models/shell.models';
import { ApiClientService } from './api-client.service';

export const PROJECT_SETTINGS_PERMISSIONS = [
  'edit_project',
  'select_project_modules',
  'manage_members',
  'manage_project_supervisors',
  'manage_versions',
  'manage_categories',
  'manage_project_activities',
] as const;

@Injectable({ providedIn: 'root' })
export class ProjectContextService {
  private readonly api = inject(ApiClientService);

  readonly projects = signal<ProjectDto[]>([]);
  readonly activeProjects = computed(() => this.projects().filter((p) => p.active));
  readonly loadingProjects = signal(false);

  readonly currentProject = signal<ProjectDto | null>(null);
  readonly currentPermissions = signal<MyProjectPermissionsDto | null>(null);
  readonly permissionsByProjectId = signal<Record<number, MyProjectPermissionsDto>>({});
  readonly loadingCurrentProject = signal(false);
  readonly projectNotFound = signal(false);

  private readonly inflightProjectLoads = new Map<string, Promise<ProjectDto | null>>();
  private readonly inflightPermissionLoads = new Map<number, Promise<MyProjectPermissionsDto | null>>();

  async loadProjects(): Promise<ProjectDto[]> {
    this.loadingProjects.set(true);
    try {
      const list = await firstValueFrom(
        this.api.get<ProjectDto[]>('/projects').pipe(catchError(() => of<ProjectDto[]>([]))),
      );
      this.projects.set(list);
      const curr = this.currentProject();
      if (curr) {
        const refreshed = list.find((p) => p.id === curr.id);
        if (refreshed) {
          this.currentProject.set(refreshed);
        }
      }
      return list;
    } finally {
      this.loadingProjects.set(false);
    }
  }

  async loadProject(idOrIdentifier: string, force = false): Promise<ProjectDto | null> {
    const trimmed = idOrIdentifier.trim();
    if (!trimmed) {
      this.clearCurrentProject();
      return null;
    }
    const existing = this.currentProject();
    if (
      !force &&
      existing &&
      (existing.identifier === trimmed || String(existing.id) === trimmed) &&
      (this.currentPermissions()?.project_id === existing.id ||
        !!this.permissionsByProjectId()[existing.id])
    ) {
      const cachedPerms = this.permissionsByProjectId()[existing.id];
      if (cachedPerms && this.currentPermissions()?.project_id !== existing.id) {
        this.currentPermissions.set(cachedPerms);
      }
      this.projectNotFound.set(false);
      return existing;
    }

    if (!force) {
      const inflight = this.inflightProjectLoads.get(trimmed);
      if (inflight) {
        return inflight;
      }
    }

    const promise = (async (): Promise<ProjectDto | null> => {
      this.loadingCurrentProject.set(true);
      this.projectNotFound.set(false);
      try {
        const proj = await firstValueFrom(
          this.api.get<ProjectDto>(`/projects/${encodeURIComponent(trimmed)}`),
        );
        this.currentProject.set(proj);
        this.upsertProjectInList(proj);
        await this.loadPermissions(proj.id, true, force);
        return proj;
      } catch {
        this.currentProject.set(null);
        this.currentPermissions.set(null);
        this.projectNotFound.set(true);
        return null;
      } finally {
        this.loadingCurrentProject.set(false);
        this.inflightProjectLoads.delete(trimmed);
      }
    })();

    this.inflightProjectLoads.set(trimmed, promise);
    return promise;
  }

  async loadPermissions(
    projectId: number,
    setAsCurrent = true,
    force = false,
  ): Promise<MyProjectPermissionsDto | null> {
    if (!force) {
      const cached = this.permissionsByProjectId()[projectId];
      if (cached) {
        if (setAsCurrent) {
          this.currentPermissions.set(cached);
        }
        return cached;
      }
      const inflight = this.inflightPermissionLoads.get(projectId);
      if (inflight) {
        const res = await inflight;
        if (setAsCurrent) {
          this.currentPermissions.set(res);
        }
        return res;
      }
    }

    const promise = (async (): Promise<MyProjectPermissionsDto | null> => {
      try {
        const perms = await firstValueFrom(
          this.api
            .get<MyProjectPermissionsDto>(`/projects/${projectId}/my-permissions`)
            .pipe(catchError(() => of(null))),
        );
        if (perms) {
          this.permissionsByProjectId.update((map) => ({ ...map, [projectId]: perms }));
        }
        if (setAsCurrent || this.currentProject()?.id === projectId) {
          this.currentPermissions.set(perms);
        }
        return perms;
      } finally {
        this.inflightPermissionLoads.delete(projectId);
      }
    })();

    this.inflightPermissionLoads.set(projectId, promise);
    return promise;
  }

  async ensurePermissionsLoaded(projectIds: readonly (number | null | undefined)[]): Promise<void> {
    const cache = this.permissionsByProjectId();
    const unique = Array.from(
      new Set(projectIds.filter((id): id is number => typeof id === 'number' && id > 0)),
    ).filter((id) => !cache[id]);
    if (unique.length === 0) {
      return;
    }
    await Promise.all(unique.map((id) => this.loadPermissions(id, false)));
  }

  setCurrentProject(proj: ProjectDto): void {
    this.currentProject.set(proj);
    this.projectNotFound.set(false);
    this.upsertProjectInList(proj);
  }

  updateCurrentModules(modules: EnabledModule[]): void {
    const curr = this.currentProject();
    if (!curr) {
      return;
    }
    const updated: ProjectDto = { ...curr, enabled_modules: modules };
    this.currentProject.set(updated);
    this.upsertProjectInList(updated);
  }

  hasPermission(permission: string): boolean {
    const currProj = this.currentProject();
    const perms =
      this.currentPermissions() ??
      (currProj ? (this.permissionsByProjectId()[currProj.id] ?? null) : null);
    if (!perms) {
      return false;
    }
    return perms.is_admin || perms.permissions.includes(permission);
  }

  hasPermissionForProject(projectId: number | null | undefined, permission: string): boolean {
    if (projectId == null) {
      return false;
    }
    const cached = this.permissionsByProjectId()[projectId];
    const curr = this.currentPermissions();
    const perms = cached ?? (curr?.project_id === projectId ? curr : null);
    if (!perms) {
      return false;
    }
    return perms.is_admin || perms.permissions.includes(permission);
  }

  hasAnyProjectPermission(permission: string): boolean {
    const cache = this.permissionsByProjectId();
    for (const perms of Object.values(cache)) {
      if (perms.is_admin || perms.permissions.includes(permission)) {
        return true;
      }
    }
    const curr = this.currentPermissions();
    if (curr && (curr.is_admin || curr.permissions.includes(permission))) {
      return true;
    }
    return false;
  }

  hasAnySettingsPermission(projectId: number | null | undefined): boolean {
    return PROJECT_SETTINGS_PERMISSIONS.some((perm) =>
      this.hasPermissionForProject(projectId, perm),
    );
  }

  async invalidate(idOrIdentifier?: string): Promise<void> {
    await this.loadProjects();
    if (idOrIdentifier) {
      await this.loadProject(idOrIdentifier, true);
    } else if (this.currentProject()) {
      await this.loadProject(this.currentProject()!.identifier, true);
    }
  }

  clearCurrentProject(): void {
    this.currentProject.set(null);
    this.currentPermissions.set(null);
    this.projectNotFound.set(false);
  }

  clear(): void {
    this.projects.set([]);
    this.permissionsByProjectId.set({});
    this.inflightProjectLoads.clear();
    this.inflightPermissionLoads.clear();
    this.clearCurrentProject();
  }

  private upsertProjectInList(proj: ProjectDto): void {
    this.projects.update((list) => {
      const idx = list.findIndex((p) => p.id === proj.id);
      if (idx === -1) {
        return [...list, proj];
      }
      const next = [...list];
      next[idx] = proj;
      return next;
    });
  }
}
