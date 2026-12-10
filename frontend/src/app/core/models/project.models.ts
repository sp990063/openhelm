import { EnabledModule } from './shell.models';

export type ProjectStatusCode =
  | 'on_track'
  | 'at_risk'
  | 'off_track'
  | 'not_started'
  | 'finished'
  | 'discontinued';

export const PROJECT_STATUS_CODES: readonly ProjectStatusCode[] = [
  'on_track',
  'at_risk',
  'off_track',
  'not_started',
  'finished',
  'discontinued',
] as const;

export type VersionStatus = 'open' | 'locked' | 'closed';
export type VersionSharing = 'none' | 'descendants' | 'hierarchy' | 'tree' | 'system';

export interface CreateProjectRequest {
  identifier: string;
  name: string;
  description?: string | null;
  public?: boolean;
  active?: boolean;
  parent_id?: number | null;
  status_code?: ProjectStatusCode | null;
  status_explanation?: string | null;
  enabled_modules?: EnabledModule[];
  custom_data?: Record<string, unknown>;
  settings?: Record<string, unknown>;
}

export interface UpdateProjectRequest {
  identifier?: string;
  name?: string;
  description?: string | null;
  public?: boolean;
  active?: boolean;
  parent_id?: number | null;
  status_code?: ProjectStatusCode | null;
  status_explanation?: string | null;
  enabled_modules?: EnabledModule[];
  custom_data?: Record<string, unknown>;
  settings?: Record<string, unknown>;
}

export interface ProjectModulesDto {
  project_id: number;
  enabled_modules: EnabledModule[];
  available_modules: EnabledModule[];
}

export interface MyProjectPermissionsDto {
  project_id: number;
  is_admin: boolean;
  permissions: string[];
}

export interface ProjectMembershipRoleDto {
  role_id: number;
  role_name: string;
}

export interface ProjectMembershipDto {
  id: number;
  org_id: number;
  project_id: number;
  user_id: number | null;
  user_login: string | null;
  user_name: string | null;
  group_id: number | null;
  group_name: string | null;
  roles: ProjectMembershipRoleDto[];
  created_at: string;
  updated_at: string;
}

export interface CreateProjectMembershipRequest {
  user_id?: number | null;
  group_id?: number | null;
  role_ids: number[];
}

export interface UpdateProjectMembershipRequest {
  role_ids: number[];
}

export interface ProjectSupervisorOverrideDto {
  id: number;
  org_id: number;
  project_id: number;
  user_id: number;
  user_login: string;
  supervisor_user_id: number;
  supervisor_login: string;
  created_at: string;
  updated_at: string;
}

export interface UpsertProjectSupervisorOverrideRequest {
  user_id: number;
  supervisor_user_id: number;
}

export interface VersionDto {
  id: number;
  org_id: number;
  project_id: number;
  name: string;
  description: string | null;
  start_date: string | null;
  effective_date: string | null;
  status: VersionStatus;
  sharing: VersionSharing;
  wiki_page_title: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateVersionRequest {
  name: string;
  description?: string | null;
  start_date?: string | null;
  effective_date?: string | null;
  status?: VersionStatus;
  sharing?: VersionSharing;
  wiki_page_title?: string | null;
}

export interface UpdateVersionRequest {
  name?: string;
  description?: string | null;
  start_date?: string | null;
  effective_date?: string | null;
  status?: VersionStatus;
  sharing?: VersionSharing;
  wiki_page_title?: string | null;
}

export interface CategoryDto {
  id: number;
  org_id: number;
  project_id: number;
  name: string;
  assigned_to_id: number | null;
  created_at: string;
  updated_at: string;
}

export interface CreateCategoryRequest {
  name: string;
  assigned_to_id?: number | null;
}

export interface UpdateCategoryRequest {
  name?: string;
  assigned_to_id?: number | null;
}

export interface UserSummaryDto {
  id: number;
  login: string;
  firstname: string;
  lastname: string;
  status: string;
}

export interface PagedUserSummariesDto {
  items: UserSummaryDto[];
  total: number;
  page: number;
  page_size: number;
}

export interface GroupSummaryDto {
  id: number;
  name: string;
  description: string | null;
  organizational_unit: boolean;
  parent_id: number | null;
  member_count: number;
}

export interface PagedGroupSummariesDto {
  items: GroupSummaryDto[];
  total: number;
  page: number;
  page_size: number;
}
