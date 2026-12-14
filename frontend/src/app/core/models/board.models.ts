import { WorkPackageDto } from './shell.models';

export type BoardMode =
  | 'free'
  | 'status'
  | 'assignee'
  | 'version'
  | 'subproject'
  | 'parent_child'
  | 'custom_field';

export const ALL_BOARD_MODES: readonly BoardMode[] = [
  'free',
  'status',
  'assignee',
  'version',
  'subproject',
  'parent_child',
  'custom_field',
] as const;

export interface BoardSummaryDto {
  id: number;
  org_id: number;
  project_id: number;
  project_identifier: string;
  project_name: string;
  sprint_id: number | null;
  name: string;
  board_mode: BoardMode;
  custom_field_id: number | null;
  custom_field_name: string | null;
  custom_field_key: string | null;
  filters: unknown[];
  options: Record<string, unknown>;
  position: number;
  column_count: number;
  card_count: number;
  created_at: string;
  updated_at: string;
}

export interface BoardCardDto {
  work_package_id: number;
  column_id: number;
  position: number;
  has_pending_approval: boolean;
  work_package: WorkPackageDto;
}

export interface BoardColumnDto {
  id: number;
  org_id: number;
  board_id: number;
  name: string;
  match_value: unknown;
  color: string | null;
  position: number;
  wip_limit: number | null;
  cards: BoardCardDto[];
  created_at: string;
  updated_at: string;
}

export interface BoardDetailDto extends BoardSummaryDto {
  columns: BoardColumnDto[];
}

export interface BoardCardPlacementDto {
  id: number;
  org_id: number;
  board_id: number;
  column_id: number | null;
  work_package_id: number;
  position: number;
}

export interface CreateBoardColumnRequest {
  name: string;
  match_value?: unknown;
  color?: string | null;
  position?: number;
  wip_limit?: number | null;
}

export interface CreateBoardRequest {
  name: string;
  board_mode: BoardMode;
  custom_field_id?: number | null;
  sprint_id?: number | null;
  filters?: unknown[];
  options?: Record<string, unknown>;
  columns?: CreateBoardColumnRequest[];
}

export interface UpdateBoardRequest {
  name?: string;
  sprint_id?: number | null;
  filters?: unknown[];
  options?: Record<string, unknown>;
  position?: number;
}

export interface UpdateBoardColumnRequest {
  name?: string;
  color?: string | null;
  wip_limit?: number | null;
  position?: number;
}

export interface ReorderBoardColumnsRequest {
  column_ids: number[];
}

export interface AddBoardCardRequest {
  column_id: number;
  work_package_id: number;
  position?: number;
}

export interface MoveBoardCardRequest {
  work_package_id: number;
  target_column_id: number;
  target_position?: number;
  lock_version?: number;
  initiate_approval?: boolean;
}

export interface MoveBoardCardResponse {
  board_id: number;
  column_id: number;
  position: number;
  work_package: WorkPackageDto;
  approval_locked_initiated: boolean;
}
