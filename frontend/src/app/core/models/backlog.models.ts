import { WorkPackageDto } from './shell.models';

export type SprintStatus = 'planned' | 'active' | 'completed';

export interface SprintDto {
  id: number;
  org_id: number;
  project_id: number;
  name: string;
  goal: string | null;
  status: SprintStatus;
  start_date: string | null;
  finish_date: string | null;
  sharing: string;
  started_at: string | null;
  completed_at: string | null;
  total_points: number;
  completed_points: number;
  work_package_count: number;
  created_at: string;
  updated_at: string;
}

export interface BacklogBucketDto {
  id: number;
  org_id: number;
  project_id: number;
  name: string;
  position: number;
  created_at: string;
  updated_at: string;
}

export interface BacklogOverviewResponse {
  sprints: SprintDto[];
  buckets: BacklogBucketDto[];
  backlog_items: WorkPackageDto[];
  sprint_items: Record<string, WorkPackageDto[]>;
}

export interface CreateSprintRequest {
  name: string;
  goal?: string | null;
  start_date?: string | null;
  finish_date?: string | null;
  sharing?: string;
}

export interface UpdateSprintRequest {
  name?: string;
  goal?: string | null;
  start_date?: string | null;
  finish_date?: string | null;
  sharing?: string;
}

export interface StartSprintRequest {
  start_date?: string | null;
  finish_date?: string | null;
}

export interface CompleteSprintRequest {
  unfinished_action?: 'move_to_top_of_backlog' | 'move_to_bottom_of_backlog' | 'leave';
  move_incomplete_to_sprint_id?: number | null;
}

export interface BurndownPointDto {
  at: string;
  value: number;
}

export interface NonWorkingIntervalDto {
  start: string;
  end: string;
}

export interface SprintBurndownDto {
  sprint_id: number;
  sprint_name: string;
  status: SprintStatus;
  start_date: string | null;
  finish_date: string | null;
  unit: 'story_points' | 'estimated_hours' | 'work_package_count';
  step: 'hour' | 'day';
  charted_from: string;
  charted_until: string;
  measured_until: string;
  planned_finish: string;
  initial_value: number;
  remaining_value: number;
  completed_value: number;
  remaining: BurndownPointDto[];
  guideline: BurndownPointDto[];
  projection: BurndownPointDto[];
  non_working_intervals: NonWorkingIntervalDto[];
}

export interface UpdateBacklogItemRequest {
  work_package_id: number;
  sprint_id: number | null;
  backlog_bucket_id?: number | null;
  position?: number;
  story_points?: number | null;
  lock_version?: number;
  ordered_ids?: number[];
}

export interface CreateBacklogBucketRequest {
  name: string;
  position?: number;
}
