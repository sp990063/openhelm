import { CustomActionDto } from './admin.models';
import { WorkPackageDto } from './shell.models';

export type WpDetailTab = 'overview' | 'activity' | 'relations' | 'watchers' | 'files' | 'approvals';

export const WP_DETAIL_TABS: readonly WpDetailTab[] = [
  'overview',
  'activity',
  'relations',
  'watchers',
  'files',
  'approvals',
] as const;

export type RelationType =
  | 'blocks'
  | 'precedes'
  | 'follows'
  | 'relates'
  | 'duplicates'
  | 'includes'
  | 'requires'
  | 'partof';

export const RELATION_TYPES: readonly RelationType[] = [
  'blocks',
  'precedes',
  'follows',
  'relates',
  'duplicates',
  'includes',
  'requires',
  'partof',
] as const;

export interface WorkPackageRelationDto {
  id: number;
  org_id: number;
  from_id: number;
  to_id: number;
  relation_type: RelationType;
  lag: number | null;
  description: string | null;
  created_at: string;
}

export interface CreateWorkPackageRelationRequest {
  to_id: number;
  relation_type: RelationType;
  lag?: number | null;
  description?: string | null;
}

export interface UpdateWorkPackageRelationRequest {
  lag?: number | null;
  description?: string | null;
}

export interface WorkPackageRelationMutationResponse extends WorkPackageRelationDto {
  cascaded_work_packages?: WorkPackageDto[];
}

export interface JournalChangeDto {
  id: number;
  field_name: string;
  old_value: unknown;
  new_value: unknown;
}

export interface JournalDto {
  id: number;
  org_id: number;
  journable_type: string;
  journable_id: number;
  user_id: number;
  user_login: string;
  user_name: string;
  version: number;
  notes: string | null;
  is_internal: boolean;
  cause: Record<string, unknown>;
  changes: JournalChangeDto[];
  created_at: string;
  updated_at: string;
}

export interface CreateJournalRequest {
  notes: string;
  is_internal?: boolean;
}

export interface AttachmentDto {
  id: number;
  org_id: number;
  container_type: string;
  container_id: number;
  filename: string;
  content_type: string;
  filesize: number;
  sha256: string;
  description: string | null;
  author_id: number;
  downloads: number;
  created_at: string;
}

export interface WatcherDto {
  id: number;
  user_id: number;
  login: string;
  firstname: string;
  lastname: string;
  mail: string;
  created_at: string;
}

export interface ApprovalDecisionDto {
  id: number;
  request_id: number;
  step_id: number;
  step_order: number;
  approver_type: string;
  step_name: string | null;
  role_id: number | null;
  expected_approver_id: number | null;
  expected_approver_login: string | null;
  actual_approver_id: number | null;
  actual_approver_login: string | null;
  delegation_id: number | null;
  delegation_note: string | null;
  decision: 'pending' | 'approved' | 'rejected' | 'skipped';
  reason: string | null;
  decided_at: string | null;
  created_at: string;
}

export interface ApprovalRequestDetailDto {
  id: number;
  org_id: number;
  work_package_id: number;
  gate_id: number;
  gate_name: string;
  require_comment_on_approve: boolean;
  from_status_id: number;
  target_status_id: number;
  reject_to_status_id: number;
  requested_by_id: number;
  current_step_order: number;
  total_steps: number;
  status: 'pending' | 'approved' | 'rejected' | 'cancelled';
  resolved_at: string | null;
  created_at: string;
  updated_at: string;
  decisions: ApprovalDecisionDto[];
}

export interface RequestApprovalPayload {
  target_status_id: number;
}

export interface ApprovePayload {
  reason?: string;
}

export interface RejectPayload {
  reason: string;
}

export interface ApprovalActionResponse {
  approval: ApprovalRequestDetailDto;
  new_wp_status_id: number;
  journal_id: number;
}

export interface WorkPackageMutationResponse extends WorkPackageDto {
  pending_approval: ApprovalRequestDetailDto | null;
  approval_locked_initiated: boolean;
  cascaded_work_packages?: WorkPackageDto[];
}

export interface WorkPackageDetailResponse extends WorkPackageDto {
  pending_approval: ApprovalRequestDetailDto | null;
  relations: WorkPackageRelationDto[];
  journals: JournalDto[];
  attachments: AttachmentDto[];
  watchers: WatcherDto[];
  available_custom_actions?: CustomActionDto[];
}

export type BulkWorkPackageAction = 'edit' | 'move' | 'delete';

export interface BulkWorkPackagesRequest {
  action: BulkWorkPackageAction;
  work_package_ids: number[];
  target_project_id?: number | null;
  updates?: UpdateWorkPackageRequest & { is_internal?: boolean };
}

export interface BulkWorkPackageItemResult {
  work_package_id: number;
  ok: boolean;
  error?: string | null;
  code?: string | null;
}

export interface BulkWorkPackagesResponse {
  action: BulkWorkPackageAction;
  updated_count: number;
  deleted_count: number;
  failed_count?: number;
  results?: BulkWorkPackageItemResult[];
  work_package_ids: number[];
  work_packages: WorkPackageDto[];
}

export interface CreateWorkPackageRequest {
  project_id?: number;
  type_id?: number | null;
  status_id?: number | null;
  priority_id?: number | null;
  category_id?: number | null;
  version_id?: number | null;
  assigned_to_id?: number | null;
  responsible_id?: number | null;
  parent_id?: number | null;
  subject: string;
  description?: string | null;
  start_date?: string | null;
  due_date?: string | null;
  duration?: number | null;
  done_ratio?: number | null;
  estimated_hours?: number | null;
  remaining_hours?: number | null;
  schedule_manually?: boolean;
  ignore_non_working_days?: boolean;
  story_points?: number | null;
  sprint_id?: number | null;
  backlog_bucket_id?: number | null;
  position?: number | null;
  custom_data?: Record<string, unknown>;
}

export interface UpdateWorkPackageRequest {
  lock_version?: number;
  project_id?: number;
  type_id?: number;
  status_id?: number;
  initiate_approval?: boolean;
  priority_id?: number | null;
  category_id?: number | null;
  version_id?: number | null;
  assigned_to_id?: number | null;
  responsible_id?: number | null;
  parent_id?: number | null;
  subject?: string;
  description?: string | null;
  start_date?: string | null;
  due_date?: string | null;
  duration?: number | null;
  done_ratio?: number;
  estimated_hours?: number | null;
  remaining_hours?: number | null;
  schedule_manually?: boolean;
  ignore_non_working_days?: boolean;
  story_points?: number | null;
  sprint_id?: number | null;
  backlog_bucket_id?: number | null;
  position?: number;
  custom_data?: Record<string, unknown>;
  comment?: string;
}

export interface WpFilterSpec {
  field: string;
  operator: string;
  values: (string | number | boolean)[];
}

export type WpSortTuple = [string, 'asc' | 'desc'];

export interface SavedQueryDto {
  id: number;
  org_id: number;
  project_id: number | null;
  user_id: number;
  name: string;
  is_public: boolean;
  starred: boolean;
  include_subprojects: boolean;
  show_hierarchies: boolean;
  display_sums: boolean;
  filters: WpFilterSpec[] | unknown;
  columns: string[] | unknown;
  sort_by: WpSortTuple[] | unknown;
  group_by: string | null;
  timeline_visible: boolean;
  timeline_zoom_level: string | null;
  timestamps: string[] | unknown;
  options: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface CreateSavedQueryRequest {
  project_id?: number | null;
  name: string;
  is_public?: boolean;
  starred?: boolean;
  include_subprojects?: boolean;
  show_hierarchies?: boolean;
  display_sums?: boolean;
  filters?: WpFilterSpec[];
  columns?: string[];
  sort_by?: WpSortTuple[];
  group_by?: string | null;
  timeline_visible?: boolean;
  timeline_zoom_level?: string | null;
  timestamps?: string[];
  options?: Record<string, unknown>;
}

export interface UpdateSavedQueryRequest {
  name?: string;
  is_public?: boolean;
  starred?: boolean;
  include_subprojects?: boolean;
  show_hierarchies?: boolean;
  display_sums?: boolean;
  filters?: WpFilterSpec[];
  columns?: string[];
  sort_by?: WpSortTuple[];
  group_by?: string | null;
  timeline_visible?: boolean;
  timeline_zoom_level?: string | null;
  timestamps?: string[];
  options?: Record<string, unknown>;
}
