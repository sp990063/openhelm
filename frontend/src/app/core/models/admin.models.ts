export type UserStatus = 'active' | 'registered' | 'locked' | 'invited' | 'deleted';
export type RoleType = 'project' | 'global' | 'work_package';
export type StatusCategory = 'to_do' | 'in_progress' | 'closed';
export type CustomFieldTarget = 'WorkPackage' | 'Project' | 'User' | 'Group' | 'Version' | 'TimeEntry';
export type CustomFieldFormat =
  | 'string'
  | 'text'
  | 'link'
  | 'int'
  | 'float'
  | 'list'
  | 'date'
  | 'datetime'
  | 'bool'
  | 'user'
  | 'version';
export type ApproverType =
  | 'submitter_supervisor'
  | 'assignee_supervisor'
  | 'project_supervisor'
  | 'project_role'
  | 'specific_user';
export type AuthProviderKind = 'oidc' | 'ldap' | 'saml' | 'scim';
export type LdapTlsMode = 'plain' | 'start_tls' | 'ldaps';

export interface AdminUserDto {
  id: number;
  org_id: number;
  login: string;
  email: string;
  firstname: string;
  lastname: string;
  is_admin: boolean;
  status: UserStatus;
  language: string;
  last_login_on: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateAdminUserRequest {
  login: string;
  email: string;
  firstname: string;
  lastname: string;
  password?: string;
  is_admin?: boolean;
  status?: UserStatus;
  language?: string;
}

export interface UpdateAdminUserRequest {
  firstname?: string;
  lastname?: string;
  email?: string;
  is_admin?: boolean;
  status?: UserStatus;
  language?: string;
  password?: string;
}

export interface GroupDto {
  id: number;
  org_id: number;
  name: string;
  description: string | null;
  organizational_unit: boolean;
  parent_id: number | null;
  member_count: number;
  created_at: string;
  updated_at: string;
}

export interface CreateGroupRequest {
  name: string;
  description?: string | null;
  organizational_unit?: boolean;
  parent_id?: number | null;
}

export interface UpdateGroupRequest {
  name?: string;
  description?: string | null;
  organizational_unit?: boolean;
  parent_id?: number | null;
}

export interface GroupMemberDto {
  user_id: number;
  org_id: number;
  group_id: number;
  login: string;
  firstname: string;
  lastname: string;
  email: string;
  added_at: string;
}

export interface OrgMembershipDto {
  id: number | null;
  org_id: number;
  user_id: number;
  login: string;
  firstname: string;
  lastname: string;
  email: string;
  department: string | null;
  job_title: string | null;
  employee_code: string | null;
  supervisor_user_id: number | null;
  supervisor_login: string | null;
  updated_at: string | null;
}

export interface OrgMembershipItemRequest {
  user_id: number;
  supervisor_user_id?: number | null;
  department?: string | null;
  job_title?: string | null;
  employee_code?: string | null;
}

export interface BatchOrgMembershipResultDto {
  total_rows: number;
  created: number;
  updated: number;
  errors: { row: number; column: string; message: string }[];
}

export interface ApprovalDelegationDto {
  id: number;
  org_id: number;
  delegator_id: number;
  delegator_login: string | null;
  delegate_id: number;
  delegate_login: string | null;
  project_id: number | null;
  valid_from: string;
  valid_until: string;
  reason: string | null;
  active: boolean;
  created_by: number | null;
  created_at: string;
}

export interface CreateApprovalDelegationRequest {
  delegator_id: number;
  delegate_id: number;
  project_id?: number | null;
  valid_from: string;
  valid_until: string;
  reason?: string | null;
}

export interface RoleDto {
  id: number;
  org_id: number;
  name: string;
  role_type: RoleType;
  builtin: number;
  position: number;
  permissions: string[];
  created_at: string;
  updated_at: string;
}

export interface CreateRoleRequest {
  name: string;
  role_type?: RoleType;
  position?: number;
  permissions: string[];
}

export interface UpdateRoleRequest {
  name?: string;
  position?: number;
  permissions?: string[];
}

export interface WpTypeDto {
  id: number;
  org_id: number;
  name: string;
  color: string;
  position: number;
  is_default: boolean;
  is_milestone: boolean;
  is_in_roadmap: boolean;
  is_standard: boolean;
  description: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateWpTypeRequest {
  name: string;
  color?: string;
  position?: number;
  is_default?: boolean;
  is_milestone?: boolean;
  is_in_roadmap?: boolean;
  is_standard?: boolean;
  description?: string | null;
}

export interface UpdateWpTypeRequest {
  name?: string;
  color?: string;
  position?: number;
  is_default?: boolean;
  is_milestone?: boolean;
  is_in_roadmap?: boolean;
  description?: string | null;
}

export interface WpStatusDto {
  id: number;
  org_id: number;
  name: string;
  color: string;
  position: number;
  is_default: boolean;
  is_closed: boolean;
  is_readonly: boolean;
  excluded_from_totals: boolean;
  default_done_ratio: number;
  category: StatusCategory;
  created_at: string;
  updated_at: string;
}

export interface CreateWpStatusRequest {
  name: string;
  color?: string;
  position?: number;
  is_default?: boolean;
  is_closed?: boolean;
  is_readonly?: boolean;
  excluded_from_totals?: boolean;
  default_done_ratio?: number;
  category?: StatusCategory;
}

export interface UpdateWpStatusRequest {
  name?: string;
  color?: string;
  position?: number;
  is_default?: boolean;
  is_closed?: boolean;
  is_readonly?: boolean;
  excluded_from_totals?: boolean;
  default_done_ratio?: number;
  category?: StatusCategory;
}

export interface PriorityDto {
  id: number;
  org_id: number;
  name: string;
  color: string;
  position: number;
  is_default: boolean;
  active: boolean;
  created_at: string;
  updated_at: string;
}

export interface CreatePriorityRequest {
  name: string;
  color?: string;
  position?: number;
  is_default?: boolean;
  active?: boolean;
}

export interface UpdatePriorityRequest {
  name?: string;
  color?: string;
  position?: number;
  is_default?: boolean;
  active?: boolean;
}

export interface CustomFieldOptionDto {
  id?: number | null;
  value: string;
  position: number;
  is_default: boolean;
}

export interface CustomFieldDto {
  id: number;
  org_id: number;
  customized_type: CustomFieldTarget;
  name: string;
  field_key: string;
  field_format: CustomFieldFormat;
  is_required: boolean;
  is_for_all: boolean;
  is_filter: boolean;
  searchable: boolean;
  editable: boolean;
  multi_value: boolean;
  admin_only: boolean;
  default_value: string | null;
  position: number;
  settings: Record<string, unknown>;
  options: CustomFieldOptionDto[];
  project_ids: number[];
  type_ids: number[];
  created_at: string;
  updated_at: string;
}

export interface CreateCustomFieldRequest {
  customized_type?: CustomFieldTarget;
  name: string;
  field_key?: string;
  field_format: CustomFieldFormat;
  is_required?: boolean;
  is_for_all?: boolean;
  is_filter?: boolean;
  searchable?: boolean;
  editable?: boolean;
  multi_value?: boolean;
  admin_only?: boolean;
  default_value?: string | null;
  position?: number;
  settings?: Record<string, unknown>;
  options?: CustomFieldOptionDto[];
  project_ids?: number[];
  type_ids?: number[];
}

export interface UpdateCustomFieldRequest {
  name?: string;
  is_required?: boolean;
  is_for_all?: boolean;
  is_filter?: boolean;
  searchable?: boolean;
  editable?: boolean;
  multi_value?: boolean;
  admin_only?: boolean;
  default_value?: string | null;
  position?: number;
  settings?: Record<string, unknown>;
  options?: CustomFieldOptionDto[];
  project_ids?: number[];
  type_ids?: number[];
}

export interface WorkflowDto {
  id: number;
  org_id: number;
  type_id: number;
  role_id: number;
  old_status_id: number;
  new_status_id: number;
  assignee: boolean;
  author: boolean;
  created_at: string;
}

export interface WorkflowTransitionInput {
  old_status_id: number;
  new_status_id: number;
  assignee_only?: boolean;
  author_only?: boolean;
}

export interface WorkflowApprovalStepDto {
  id: number;
  gate_id: number;
  step_order: number;
  approver_type: ApproverType;
  role_id: number | null;
  specific_user_id: number | null;
  name: string | null;
}

export interface ApprovalStepInput {
  step_order: number;
  approver_type: ApproverType;
  role_id?: number | null;
  specific_user_id?: number | null;
  name?: string | null;
}

export interface WorkflowApprovalGateDto {
  id: number;
  org_id: number;
  type_id: number;
  from_status_id: number;
  to_status_id: number;
  reject_to_status_id: number;
  name: string;
  enabled: boolean;
  require_comment_on_approve: boolean;
  steps: WorkflowApprovalStepDto[];
  created_at: string;
  updated_at: string;
}

export interface CreateApprovalGateRequest {
  type_id: number;
  from_status_id: number;
  to_status_id: number;
  reject_to_status_id: number;
  name?: string;
  enabled?: boolean;
  require_comment_on_approve?: boolean;
  steps: ApprovalStepInput[];
}

export interface UpdateApprovalGateRequest {
  reject_to_status_id?: number;
  name?: string;
  enabled?: boolean;
  require_comment_on_approve?: boolean;
  steps?: ApprovalStepInput[];
}

export interface AuthProviderDto {
  id: number;
  org_id: number;
  provider_type: AuthProviderKind;
  slug: string;
  display_name: string;
  enabled: boolean;
  limit_self_registration: boolean;
  options: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface CreateAuthProviderRequest {
  provider_type: AuthProviderKind;
  slug: string;
  display_name: string;
  enabled?: boolean;
  limit_self_registration?: boolean;
  options: Record<string, unknown>;
}

export interface UpdateAuthProviderRequest {
  display_name?: string;
  enabled?: boolean;
  limit_self_registration?: boolean;
  options?: Record<string, unknown>;
}

export interface ScimClientDto {
  id: number;
  org_id: number;
  auth_provider_id: number;
  name: string;
  token_prefix: string;
  enabled: boolean;
  last_used_at: string | null;
  created_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface CreateScimClientRequest {
  name: string;
  auth_provider_id?: number;
  enabled?: boolean;
}

export interface CreateScimClientResponse {
  client: ScimClientDto;
  token: string;
}

export interface UpdateScimClientRequest {
  name?: string;
  enabled?: boolean;
}

export interface CustomActionConditions {
  project_ids?: number[];
  role_ids?: number[];
  type_ids?: number[];
  status_ids?: number[];
}

export interface CustomActionDto {
  id: number;
  org_id: number;
  name: string;
  description: string | null;
  position: number;
  conditions: CustomActionConditions;
  actions: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface CreateCustomActionRequest {
  name: string;
  description?: string | null;
  position?: number;
  conditions?: CustomActionConditions;
  actions: Record<string, unknown> | Record<string, unknown>[];
}

export interface UpdateCustomActionRequest {
  name?: string;
  description?: string | null;
  position?: number;
  conditions?: CustomActionConditions;
  actions?: Record<string, unknown> | Record<string, unknown>[];
}

export interface PermissionGroup {
  groupKey: string;
  labelEn: string;
  labelZh: string;
  permissions: string[];
}

export const PERMISSION_GROUPS: PermissionGroup[] = [
  {
    groupKey: 'admin',
    labelEn: 'Admin & Org Governance',
    labelZh: '系統管理與組織治理',
    permissions: [
      'manage_users',
      'manage_groups',
      'manage_org_memberships',
      'manage_approval_delegations',
      'manage_roles',
      'manage_workflows',
      'manage_workflow_approval_gates',
      'manage_auth_providers',
      'manage_custom_fields',
      'manage_types_and_statuses',
    ],
  },
  {
    groupKey: 'project',
    labelEn: 'Project',
    labelZh: '專案管理',
    permissions: [
      'view_project',
      'edit_project',
      'manage_members',
      'manage_project_supervisors',
      'select_project_modules',
      'manage_versions',
      'manage_categories',
    ],
  },
  {
    groupKey: 'work_packages',
    labelEn: 'Work Packages & Journals',
    labelZh: '工作包與日誌',
    permissions: [
      'view_work_packages',
      'add_work_packages',
      'edit_work_packages',
      'delete_work_packages',
      'assign_work_packages',
      'add_work_package_notes',
      'edit_own_work_package_notes',
      'view_internal_comments',
      'add_internal_comments',
      'manage_work_package_relations',
      'view_work_package_watchers',
      'manage_work_package_watchers',
      'add_attachments',
      'delete_attachments',
    ],
  },
  {
    groupKey: 'queries_approvals',
    labelEn: 'Saved Queries & Approvals',
    labelZh: '儲存查詢與審批',
    permissions: [
      'view_queries',
      'save_queries',
      'manage_public_queries',
      'approve_work_packages',
    ],
  },
  {
    groupKey: 'modules',
    labelEn: 'Wiki, Time, Costs & Agile Modules',
    labelZh: '知識庫、工時成本與敏捷模組',
    permissions: [
      'view_wiki_pages',
      'edit_wiki_pages',
      'delete_wiki_pages',
      'protect_wiki_pages',
      'view_time_entries',
      'view_own_time_entries',
      'log_time',
      'edit_time_entries',
      'edit_own_time_entries',
      'manage_project_activities',
      'view_cost_entries',
      'view_own_cost_entries',
      'log_costs',
      'edit_cost_entries',
      'edit_own_cost_entries',
      'view_hourly_rates',
      'view_own_hourly_rates',
      'edit_hourly_rates',
      'view_cost_rates',
      'manage_boards',
      'manage_sprints',
    ],
  },
];
