import type { WorkPackageRelationDto } from './work-package.models';

export type EnabledModule =
  | 'work_package_tracking'
  | 'gantt'
  | 'boards'
  | 'backlogs'
  | 'calendar'
  | 'team_planner'
  | 'wiki'
  | 'time_and_costs';

export const ALLOWED_MODULES: readonly EnabledModule[] = [
  'work_package_tracking',
  'gantt',
  'boards',
  'backlogs',
  'calendar',
  'team_planner',
  'wiki',
  'time_and_costs',
] as const;

export interface ProjectDto {
  id: number;
  org_id: number;
  identifier: string;
  name: string;
  description: string | null;
  public: boolean;
  active: boolean;
  parent_id: number | null;
  path: string;
  status_code: string | null;
  status_explanation: string | null;
  enabled_modules: EnabledModule[];
  custom_data: Record<string, unknown>;
  settings: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface NotificationDto {
  id: number;
  org_id: number;
  recipient_id: number;
  actor_id: number | null;
  resource_type: string;
  resource_id: number;
  journal_id: number | null;
  reason: string;
  payload: Record<string, unknown>;
  read_at: string | null;
  created_at: string;
}

export interface NotificationListResponse {
  items: NotificationDto[];
  unread_count: number;
}

export interface PendingApprovalItemDto {
  request_id: number;
  work_package_id: number;
  work_package_subject: string;
  project_id: number;
  project_identifier: string;
  project_name: string;
  gate_id: number;
  gate_name: string;
  from_status_id: number;
  from_status_name: string;
  target_status_id: number;
  target_status_name: string;
  current_step_order: number;
  total_steps: number;
  approver_type: string;
  expected_approver_id: number | null;
  delegated_for_user_id: number | null;
  delegated_for_login: string | null;
  created_at: string;
}

export interface WorkPackageDto {
  id: number;
  org_id: number;
  project_id: number;
  project_identifier: string;
  project_name: string;
  type_id: number;
  type_name: string;
  type_color: string;
  status_id: number;
  status_name: string;
  status_color: string;
  status_is_closed: boolean;
  status_is_readonly: boolean;
  priority_id: number | null;
  priority_name: string | null;
  priority_color: string | null;
  category_id: number | null;
  category_name: string | null;
  version_id: number | null;
  version_name: string | null;
  author_id: number;
  author_login: string;
  author_name: string;
  assigned_to_id: number | null;
  assigned_to_login: string | null;
  assigned_to_name: string | null;
  responsible_id: number | null;
  parent_id: number | null;
  hierarchy_path: string;
  depth: number;
  subject: string;
  description: string | null;
  start_date: string | null;
  due_date: string | null;
  duration: number | null;
  done_ratio: number;
  derived_done_ratio: number | null;
  estimated_hours: number | null;
  derived_estimated_hours: number | null;
  remaining_hours: number | null;
  schedule_manually: boolean;
  ignore_non_working_days: boolean;
  story_points: number | null;
  sprint_id: number | null;
  backlog_bucket_id?: number | null;
  position: number;
  lock_version: number;
  custom_data: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface WpSumsDto {
  count: number;
  estimated_hours: number;
  remaining_hours: number;
  story_points: number;
}

export interface WpGroupSumDto {
  group_key: string | null;
  count: number;
  estimated_hours: number;
  remaining_hours: number;
  story_points: number;
}

export interface WpBaselineSnapshotDto {
  timestamp: string;
  existed: boolean;
  status_id: number | null;
  type_id: number | null;
  priority_id: number | null;
  assigned_to_id: number | null;
  subject: string | null;
  start_date: string | null;
  due_date: string | null;
  duration: number | null;
  schedule_manually: boolean | null;
  done_ratio: number | null;
  estimated_hours: number | null;
  remaining_hours: number | null;
  story_points: number | null;
  custom_data: Record<string, unknown> | null;
}

export interface WorkPackageListResponse {
  items: WorkPackageDto[];
  total: number | null;
  has_more: boolean;
  next_cursor: string | null;
  sums?: WpSumsDto | null;
  group_sums?: WpGroupSumDto[];
  baselines_by_wp?: Record<string, WpBaselineSnapshotDto[]>;
  relations?: WorkPackageRelationDto[];
}

export interface DashboardWidgetDto {
  id: string;
  identifier: string;
  title?: string;
  start_row?: number;
  end_row?: number;
  start_column?: number;
  end_column?: number;
  options?: Record<string, unknown>;
}

export interface DashboardDto {
  id: number | null;
  org_id: number;
  dashboard_type: string;
  project_id: number | null;
  user_id: number | null;
  name: string;
  row_count: number;
  column_count: number;
  widgets: DashboardWidgetDto[] | unknown;
  updated_at: string | null;
}

export interface UpdateDashboardRequest {
  name?: string;
  row_count?: number;
  column_count?: number;
  widgets: DashboardWidgetDto[];
}
