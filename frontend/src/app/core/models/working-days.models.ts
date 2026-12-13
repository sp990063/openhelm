export interface WeekDayDto {
  day: number; // 1 = Monday .. 7 = Sunday
  name: string;
  working: boolean;
}

export interface WorkingDaysConfigDto {
  working_days: number[];
  days: WeekDayDto[];
}

export interface UpdateWorkingDaysResponse extends WorkingDaysConfigDto {
  rescheduled_work_package_ids: number[];
}

export interface NonWorkingDayDto {
  id: number;
  org_id: number;
  date: string; // YYYY-MM-DD
  name: string;
  created_at: string;
  updated_at?: string;
}

export interface WorkingCalendarConfigDto {
  working_days: number[];
  days: WeekDayDto[];
  non_working_days: NonWorkingDayDto[];
}

export interface CreateNonWorkingDayRequest {
  date: string; // YYYY-MM-DD
  name: string;
  reschedule_affected?: boolean;
}

export interface NonWorkingDayMutationResponse extends NonWorkingDayDto {
  rescheduled_work_package_ids: number[];
}

export interface AssignableUserDto {
  id: number;
  login: string;
  firstname: string;
  lastname: string;
  name: string;
}
