import { inject, Injectable } from '@angular/core';
import { Observable } from 'rxjs';
import {
  CostEntryDto,
  CostRateDto,
  CostTypeDto,
  CreateCostEntryRequest,
  CreateCostTypeRequest,
  CreateHourlyRateRequest,
  CreateTimeEntryRequest,
  HourlyRateDto,
  PagedCostEntriesDto,
  PagedTimeEntriesDto,
  TimeCostReportQuery,
  TimeCostReportResponseDto,
  TimeEntryActivityDto,
  TimeEntryDto,
  UpdateCostEntryRequest,
  UpdateTimeEntryRequest,
} from '../../../core/models/time-costs.models';
import { ApiClientService } from '../../../core/services/api-client.service';

@Injectable({ providedIn: 'root' })
export class TimeCostsApiService {
  private readonly api = inject(ApiClientService);

  listOrgActivities(): Observable<TimeEntryActivityDto[]> {
    return this.api.get<TimeEntryActivityDto[]>('/activities');
  }

  listProjectActivities(projectIdOrIdent: string | number): Observable<TimeEntryActivityDto[]> {
    return this.api.get<TimeEntryActivityDto[]>(
      `/projects/${encodeURIComponent(String(projectIdOrIdent))}/activities`,
    );
  }

  updateProjectActivities(
    projectIdOrIdent: string | number,
    activities: { activity_id: number; active: boolean; is_default?: boolean }[],
  ): Observable<TimeEntryActivityDto[]> {
    return this.api.put<TimeEntryActivityDto[]>(
      `/projects/${encodeURIComponent(String(projectIdOrIdent))}/activities`,
      { activities },
    );
  }

  createProjectActivity(
    projectIdOrIdent: string | number,
    payload: { name: string; position?: number; is_default?: boolean; active?: boolean },
  ): Observable<TimeEntryActivityDto> {
    return this.api.post<TimeEntryActivityDto>(
      `/projects/${encodeURIComponent(String(projectIdOrIdent))}/activities`,
      payload,
    );
  }

  listTimeEntries(params?: {
    project_id?: number;
    work_package_id?: number;
    user_id?: number;
    activity_id?: number;
    from?: string;
    to?: string;
    ongoing?: boolean;
    page?: number;
    page_size?: number;
  }): Observable<PagedTimeEntriesDto> {
    return this.api.get<PagedTimeEntriesDto>('/time-entries', params);
  }

  createTimeEntry(payload: CreateTimeEntryRequest): Observable<TimeEntryDto> {
    return this.api.post<TimeEntryDto>('/time-entries', payload);
  }

  updateTimeEntry(id: number, payload: UpdateTimeEntryRequest): Observable<TimeEntryDto> {
    return this.api.patch<TimeEntryDto>(`/time-entries/${id}`, payload);
  }

  stopTimeEntryTimer(
    id: number,
    payload?: { hours?: number; comments?: string },
  ): Observable<TimeEntryDto> {
    return this.api.post<TimeEntryDto>(`/time-entries/${id}/stop`, payload ?? {});
  }

  deleteTimeEntry(id: number): Observable<void> {
    return this.api.delete<void>(`/time-entries/${id}`);
  }

  listCostTypes(): Observable<CostTypeDto[]> {
    return this.api.get<CostTypeDto[]>('/cost-types');
  }

  createCostType(payload: CreateCostTypeRequest): Observable<CostTypeDto> {
    return this.api.post<CostTypeDto>('/cost-types', payload);
  }

  deleteCostType(id: number): Observable<void> {
    return this.api.delete<void>(`/cost-types/${id}`);
  }

  listCostRates(costTypeId: number): Observable<CostRateDto[]> {
    return this.api.get<CostRateDto[]>(`/cost-types/${costTypeId}/rates`);
  }

  upsertCostRate(
    costTypeId: number,
    payload: { valid_from: string; rate: number; currency?: string },
  ): Observable<CostRateDto> {
    return this.api.post<CostRateDto>(`/cost-types/${costTypeId}/rates`, payload);
  }

  deleteCostRate(costTypeId: number, rateId: number): Observable<void> {
    return this.api.delete<void>(`/cost-types/${costTypeId}/rates/${rateId}`);
  }

  listCostEntries(params?: {
    project_id?: number;
    work_package_id?: number;
    user_id?: number;
    cost_type_id?: number;
    from?: string;
    to?: string;
    page?: number;
    page_size?: number;
  }): Observable<PagedCostEntriesDto> {
    return this.api.get<PagedCostEntriesDto>('/cost-entries', params);
  }

  createCostEntry(payload: CreateCostEntryRequest): Observable<CostEntryDto> {
    return this.api.post<CostEntryDto>('/cost-entries', payload);
  }

  updateCostEntry(id: number, payload: UpdateCostEntryRequest): Observable<CostEntryDto> {
    return this.api.patch<CostEntryDto>(`/cost-entries/${id}`, payload);
  }

  deleteCostEntry(id: number): Observable<void> {
    return this.api.delete<void>(`/cost-entries/${id}`);
  }

  listHourlyRates(params?: {
    user_id?: number;
    project_id?: number;
    global_only?: boolean;
  }): Observable<HourlyRateDto[]> {
    return this.api.get<HourlyRateDto[]>('/hourly-rates', params);
  }

  createHourlyRate(payload: CreateHourlyRateRequest): Observable<HourlyRateDto> {
    return this.api.post<HourlyRateDto>('/hourly-rates', payload);
  }

  deleteHourlyRate(id: number): Observable<void> {
    return this.api.delete<void>(`/hourly-rates/${id}`);
  }

  getReport(query: TimeCostReportQuery): Observable<TimeCostReportResponseDto> {
    return this.api.get<TimeCostReportResponseDto>('/reports/time-costs', query as Record<string, string | number | boolean | undefined>);
  }

  exportTimeCosts(format: 'csv' | 'xlsx', query: TimeCostReportQuery): Observable<Blob> {
    return this.api.getBlob('/exports/time-costs', {
      format,
      ...(query as Record<string, string | number | boolean | undefined>),
    });
  }
}
