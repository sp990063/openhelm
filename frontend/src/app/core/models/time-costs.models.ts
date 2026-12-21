export interface TimeEntryActivityDto {
  id: number;
  org_id: number;
  project_id: number | null;
  name: string;
  position: number;
  is_default: boolean;
  active: boolean;
  is_project_override: boolean;
}

export interface TimeEntryDto {
  id: number;
  org_id: number;
  project_id: number;
  project_identifier: string;
  project_name: string;
  work_package_id: number | null;
  work_package_subject: string | null;
  user_id: number;
  user_login: string;
  user_name: string;
  logged_by_id: number;
  activity_id: number;
  activity_name: string;
  hours: number;
  comments: string | null;
  spent_on: string;
  start_time: string | null;
  end_time: string | null;
  ongoing: boolean;
  overridden_costs: number | null;
  effective_hourly_rate: number | null;
  computed_cost: number | null;
  currency: string | null;
  custom_data: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface PagedTimeEntriesDto {
  items: TimeEntryDto[];
  total: number;
  page: number;
  page_size: number;
}

export interface CreateTimeEntryRequest {
  project_id?: number;
  work_package_id?: number | null;
  user_id?: number;
  activity_id: number;
  hours?: number;
  comments?: string | null;
  spent_on?: string;
  ongoing?: boolean;
  overridden_costs?: number | null;
}

export interface UpdateTimeEntryRequest {
  project_id?: number;
  work_package_id?: number | null;
  activity_id?: number;
  hours?: number;
  comments?: string | null;
  spent_on?: string;
  overridden_costs?: number | null;
}

export interface CostRateDto {
  id: number;
  cost_type_id: number;
  valid_from: string;
  rate: number;
  currency: string;
  created_at: string;
  updated_at: string;
}

export interface CostTypeDto {
  id: number;
  org_id: number;
  name: string;
  unit: string;
  unit_plural: string;
  is_default: boolean;
  deleted_at: string | null;
  current_rate: number | null;
  currency: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateCostTypeRequest {
  name: string;
  unit: string;
  unit_plural: string;
  is_default?: boolean;
  rate?: number;
  valid_from?: string;
  currency?: string;
}

export interface CostEntryDto {
  id: number;
  org_id: number;
  project_id: number;
  project_identifier: string;
  project_name: string;
  work_package_id: number | null;
  work_package_subject: string | null;
  user_id: number;
  user_login: string;
  user_name: string;
  logged_by_id: number;
  cost_type_id: number;
  cost_type_name: string;
  cost_unit: string;
  cost_unit_plural: string;
  units: number;
  spent_on: string;
  comments: string | null;
  overridden_costs: number | null;
  effective_unit_rate: number | null;
  computed_cost: number | null;
  currency: string | null;
  created_at: string;
  updated_at: string;
}

export interface PagedCostEntriesDto {
  items: CostEntryDto[];
  total: number;
  page: number;
  page_size: number;
}

export interface CreateCostEntryRequest {
  project_id?: number;
  work_package_id?: number | null;
  user_id?: number;
  cost_type_id: number;
  units: number;
  spent_on?: string;
  comments?: string | null;
  overridden_costs?: number | null;
}

export interface UpdateCostEntryRequest {
  project_id?: number;
  work_package_id?: number | null;
  cost_type_id?: number;
  units?: number;
  spent_on?: string;
  comments?: string | null;
  overridden_costs?: number | null;
}

export type HourlyRateScope = 'user_project' | 'user_default' | 'project_default' | 'global';

export interface HourlyRateDto {
  id: number;
  org_id: number;
  user_id: number | null;
  user_login: string | null;
  user_name: string | null;
  project_id: number | null;
  project_identifier: string | null;
  project_name: string | null;
  valid_from: string;
  rate: number;
  currency: string;
  rate_scope: HourlyRateScope;
  created_at: string;
  updated_at: string;
}

export interface CreateHourlyRateRequest {
  user_id?: number | null;
  project_id?: number | null;
  valid_from: string;
  rate: number;
  currency?: string;
}

export type TimeCostsGroupBy =
  | 'none'
  | 'project'
  | 'work_package'
  | 'user'
  | 'activity'
  | 'cost_type'
  | 'month'
  | 'week'
  | 'day';

export interface TimeCostReportQuery {
  project_id?: number;
  include_subprojects?: boolean;
  user_id?: number;
  work_package_id?: number;
  activity_id?: number;
  cost_type_id?: number;
  from?: string;
  to?: string;
  group_by?: string;
  entry_type?: 'all' | 'time' | 'cost';
}

export interface TimeCostReportItemDto {
  entry_kind: 'time' | 'cost';
  id: number;
  project_id: number;
  project_identifier: string;
  project_name: string;
  work_package_id: number | null;
  work_package_subject: string | null;
  user_id: number;
  user_login: string;
  user_name: string;
  activity_id: number | null;
  activity_name: string | null;
  cost_type_id: number | null;
  cost_type_name: string | null;
  cost_unit: string | null;
  hours: number;
  units: number;
  effective_rate: number | null;
  labor_cost: number | null;
  material_cost: number | null;
  total_cost: number | null;
  currency: string | null;
  spent_on: string;
  comments: string | null;
}

export interface TimeCostReportGroupDto {
  group_key: string;
  group_label: string;
  total_hours: number;
  total_units: number;
  total_labor_cost: number | null;
  total_material_cost: number | null;
  total_cost: number | null;
  items: TimeCostReportItemDto[];
}

export interface TimeCostReportTotalsDto {
  total_hours: number;
  total_units: number;
  total_labor_cost: number | null;
  total_material_cost: number | null;
  total_cost: number | null;
}

export interface TimeCostReportResponseDto {
  groups: TimeCostReportGroupDto[];
  entries: TimeCostReportItemDto[];
  totals: TimeCostReportTotalsDto;
}
