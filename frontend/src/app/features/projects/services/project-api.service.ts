import { inject, Injectable } from '@angular/core';
import { Observable } from 'rxjs';
import {
  CategoryDto,
  CreateCategoryRequest,
  CreateProjectMembershipRequest,
  CreateProjectRequest,
  CreateVersionRequest,
  ProjectMembershipDto,
  ProjectModulesDto,
  ProjectSupervisorOverrideDto,
  UpdateCategoryRequest,
  UpdateProjectMembershipRequest,
  UpdateProjectRequest,
  UpdateVersionRequest,
  UpsertProjectSupervisorOverrideRequest,
  VersionDto,
} from '../../../core/models/project.models';
import {
  DashboardDto,
  EnabledModule,
  ProjectDto,
  UpdateDashboardRequest,
} from '../../../core/models/shell.models';
import { AssignableUserDto } from '../../../core/models/working-days.models';
import { ApiClientService } from '../../../core/services/api-client.service';

@Injectable({ providedIn: 'root' })
export class ProjectApiService {
  private readonly api = inject(ApiClientService);

  listProjects(params?: { q?: string; active?: boolean; parent_id?: number }): Observable<ProjectDto[]> {
    return this.api.get<ProjectDto[]>('/projects', params);
  }

  getProject(idOrIdentifier: string | number): Observable<ProjectDto> {
    return this.api.get<ProjectDto>(`/projects/${encodeURIComponent(String(idOrIdentifier))}`);
  }

  createProject(payload: CreateProjectRequest): Observable<ProjectDto> {
    return this.api.post<ProjectDto>('/projects', payload);
  }

  updateProject(idOrIdentifier: string | number, payload: UpdateProjectRequest): Observable<ProjectDto> {
    return this.api.patch<ProjectDto>(`/projects/${encodeURIComponent(String(idOrIdentifier))}`, payload);
  }

  deleteProject(idOrIdentifier: string | number): Observable<void> {
    return this.api.delete<void>(`/projects/${encodeURIComponent(String(idOrIdentifier))}`);
  }

  getModules(projectId: number): Observable<ProjectModulesDto> {
    return this.api.get<ProjectModulesDto>(`/projects/${projectId}/modules`);
  }

  updateModules(projectId: number, enabledModules: EnabledModule[]): Observable<ProjectModulesDto> {
    return this.api.put<ProjectModulesDto>(`/projects/${projectId}/modules`, {
      enabled_modules: enabledModules,
    });
  }

  listMemberships(projectId: number): Observable<ProjectMembershipDto[]> {
    return this.api.get<ProjectMembershipDto[]>(`/projects/${projectId}/memberships`);
  }

  listAssignableUsers(projectId: number): Observable<AssignableUserDto[]> {
    return this.api.get<AssignableUserDto[]>(`/projects/${projectId}/assignable-users`);
  }

  listGlobalAssignableUsers(): Observable<AssignableUserDto[]> {
    return this.api.get<AssignableUserDto[]>('/assignable-users');
  }

  createMembership(projectId: number, payload: CreateProjectMembershipRequest): Observable<ProjectMembershipDto> {
    return this.api.post<ProjectMembershipDto>(`/projects/${projectId}/memberships`, payload);
  }

  updateMembership(
    projectId: number,
    membershipId: number,
    payload: UpdateProjectMembershipRequest,
  ): Observable<ProjectMembershipDto> {
    return this.api.patch<ProjectMembershipDto>(`/projects/${projectId}/memberships/${membershipId}`, payload);
  }

  deleteMembership(projectId: number, membershipId: number): Observable<void> {
    return this.api.delete<void>(`/projects/${projectId}/memberships/${membershipId}`);
  }

  listSupervisorOverrides(projectId: number): Observable<ProjectSupervisorOverrideDto[]> {
    return this.api.get<ProjectSupervisorOverrideDto[]>(`/projects/${projectId}/supervisor-overrides`);
  }

  upsertSupervisorOverride(
    projectId: number,
    payload: UpsertProjectSupervisorOverrideRequest,
  ): Observable<ProjectSupervisorOverrideDto> {
    return this.api.put<ProjectSupervisorOverrideDto>(`/projects/${projectId}/supervisor-overrides`, payload);
  }

  deleteSupervisorOverride(projectId: number, userId: number): Observable<void> {
    return this.api.delete<void>(`/projects/${projectId}/supervisor-overrides/${userId}`);
  }

  listVersions(projectId: number): Observable<VersionDto[]> {
    return this.api.get<VersionDto[]>(`/projects/${projectId}/versions`);
  }

  createVersion(projectId: number, payload: CreateVersionRequest): Observable<VersionDto> {
    return this.api.post<VersionDto>(`/projects/${projectId}/versions`, payload);
  }

  updateVersion(projectId: number, versionId: number, payload: UpdateVersionRequest): Observable<VersionDto> {
    return this.api.patch<VersionDto>(`/projects/${projectId}/versions/${versionId}`, payload);
  }

  deleteVersion(projectId: number, versionId: number): Observable<void> {
    return this.api.delete<void>(`/projects/${projectId}/versions/${versionId}`);
  }

  listCategories(projectId: number): Observable<CategoryDto[]> {
    return this.api.get<CategoryDto[]>(`/projects/${projectId}/categories`);
  }

  createCategory(projectId: number, payload: CreateCategoryRequest): Observable<CategoryDto> {
    return this.api.post<CategoryDto>(`/projects/${projectId}/categories`, payload);
  }

  updateCategory(projectId: number, categoryId: number, payload: UpdateCategoryRequest): Observable<CategoryDto> {
    return this.api.patch<CategoryDto>(`/projects/${projectId}/categories/${categoryId}`, payload);
  }

  deleteCategory(projectId: number, categoryId: number): Observable<void> {
    return this.api.delete<void>(`/projects/${projectId}/categories/${categoryId}`);
  }

  getOverviewDashboard(projectId: number): Observable<DashboardDto> {
    return this.api.get<DashboardDto>(`/projects/${projectId}/overview`);
  }

  updateOverviewDashboard(projectId: number, payload: UpdateDashboardRequest): Observable<DashboardDto> {
    return this.api.put<DashboardDto>(`/projects/${projectId}/overview`, payload);
  }

  getMyPageDashboard(): Observable<DashboardDto> {
    return this.api.get<DashboardDto>('/dashboards/my-page');
  }

  updateMyPageDashboard(payload: UpdateDashboardRequest): Observable<DashboardDto> {
    return this.api.put<DashboardDto>('/dashboards/my-page', payload);
  }
}
