import { inject, Injectable } from '@angular/core';
import { Observable } from 'rxjs';
import { CustomActionDto } from '../../../core/models/admin.models';
import { WorkPackageDto, WorkPackageListResponse } from '../../../core/models/shell.models';
import {
  ApprovalActionResponse,
  ApprovalRequestDetailDto,
  AttachmentDto,
  BulkWorkPackagesRequest,
  BulkWorkPackagesResponse,
  CreateJournalRequest,
  CreateSavedQueryRequest,
  CreateWorkPackageRelationRequest,
  CreateWorkPackageRequest,
  JournalDto,
  SavedQueryDto,
  UpdateSavedQueryRequest,
  UpdateWorkPackageRelationRequest,
  UpdateWorkPackageRequest,
  WatcherDto,
  WorkPackageDetailResponse,
  WorkPackageMutationResponse,
  WorkPackageRelationDto,
  WorkPackageRelationMutationResponse,
} from '../../../core/models/work-package.models';
import { ApiClientService, QueryParamValue } from '../../../core/services/api-client.service';

export interface ListWorkPackagesParams {
  project_id?: number;
  include_subprojects?: boolean;
  module?: string;
  include_relations?: boolean;
  filters?: string;
  sort_by?: string;
  group_by?: string;
  show_hierarchies?: boolean;
  show_sums?: boolean;
  timestamps?: string;
  cursor?: string;
  offset?: number;
  limit?: number;
}

@Injectable({ providedIn: 'root' })
export class WpApiService {
  private readonly api = inject(ApiClientService);

  list(params: ListWorkPackagesParams): Observable<WorkPackageListResponse> {
    const query: Record<string, QueryParamValue> = {
      project_id: params.project_id,
      include_subprojects: params.include_subprojects,
      module: params.module,
      include_relations: params.include_relations,
      filters: params.filters,
      sort_by: params.sort_by,
      group_by: params.group_by,
      show_hierarchies: params.show_hierarchies,
      show_sums: params.show_sums,
      timestamps: params.timestamps,
      cursor: params.cursor,
      offset: params.offset,
      limit: params.limit,
    };
    return this.api.get<WorkPackageListResponse>('/work-packages', query);
  }

  getDetail(wpId: number): Observable<WorkPackageDetailResponse> {
    return this.api.get<WorkPackageDetailResponse>(`/work-packages/${wpId}`);
  }

  create(payload: CreateWorkPackageRequest): Observable<WorkPackageDto> {
    return this.api.post<WorkPackageDto>('/work-packages', payload);
  }

  update(wpId: number, payload: UpdateWorkPackageRequest): Observable<WorkPackageMutationResponse> {
    return this.api.patch<WorkPackageMutationResponse>(`/work-packages/${wpId}`, payload);
  }

  delete(wpId: number): Observable<void> {
    return this.api.delete<void>(`/work-packages/${wpId}`);
  }

  // Custom Actions & Bulk Operations
  listCustomActionsForWp(wpId: number): Observable<CustomActionDto[]> {
    return this.api.get<CustomActionDto[]>(`/work-packages/${wpId}/custom-actions`);
  }

  executeCustomAction(
    wpId: number,
    actionId: number,
    payload?: { lock_version?: number; initiate_approval?: boolean },
  ): Observable<WorkPackageMutationResponse> {
    return this.api.post<WorkPackageMutationResponse>(
      `/work-packages/${wpId}/custom-actions/${actionId}/execute`,
      payload ?? {},
    );
  }

  bulkWorkPackages(payload: BulkWorkPackagesRequest): Observable<BulkWorkPackagesResponse> {
    return this.api.post<BulkWorkPackagesResponse>('/work-packages/bulk', payload);
  }

  // Saved Queries
  listQueries(projectId?: number | null): Observable<SavedQueryDto[]> {
    return this.api.get<SavedQueryDto[]>('/queries', projectId ? { project_id: projectId } : undefined);
  }

  getQuery(queryId: number): Observable<SavedQueryDto> {
    return this.api.get<SavedQueryDto>(`/queries/${queryId}`);
  }

  createQuery(payload: CreateSavedQueryRequest): Observable<SavedQueryDto> {
    return this.api.post<SavedQueryDto>('/queries', payload);
  }

  updateQuery(queryId: number, payload: UpdateSavedQueryRequest): Observable<SavedQueryDto> {
    return this.api.patch<SavedQueryDto>(`/queries/${queryId}`, payload);
  }

  deleteQuery(queryId: number): Observable<void> {
    return this.api.delete<void>(`/queries/${queryId}`);
  }

  // Relations
  listRelations(wpId: number): Observable<WorkPackageRelationDto[]> {
    return this.api.get<WorkPackageRelationDto[]>(`/work-packages/${wpId}/relations`);
  }

  createRelation(
    wpId: number,
    payload: CreateWorkPackageRelationRequest,
  ): Observable<WorkPackageRelationMutationResponse> {
    return this.api.post<WorkPackageRelationMutationResponse>(
      `/work-packages/${wpId}/relations`,
      payload,
    );
  }

  updateRelation(
    wpId: number,
    relationId: number,
    payload: UpdateWorkPackageRelationRequest,
  ): Observable<WorkPackageRelationMutationResponse> {
    return this.api.patch<WorkPackageRelationMutationResponse>(
      `/work-packages/${wpId}/relations/${relationId}`,
      payload,
    );
  }

  deleteRelation(wpId: number, relationId: number): Observable<void> {
    return this.api.delete<void>(`/work-packages/${wpId}/relations/${relationId}`);
  }

  // Journals
  listJournals(wpId: number): Observable<JournalDto[]> {
    return this.api.get<JournalDto[]>(`/work-packages/${wpId}/journals`);
  }

  createJournal(wpId: number, payload: CreateJournalRequest): Observable<JournalDto> {
    return this.api.post<JournalDto>(`/work-packages/${wpId}/journals`, payload);
  }

  // Watchers
  listWatchers(wpId: number): Observable<WatcherDto[]> {
    return this.api.get<WatcherDto[]>(`/work-packages/${wpId}/watchers`);
  }

  addWatcher(wpId: number, userId?: number | null): Observable<WatcherDto> {
    return this.api.post<WatcherDto>(`/work-packages/${wpId}/watchers`, userId ? { user_id: userId } : {});
  }

  removeWatcher(wpId: number, userId: number): Observable<void> {
    return this.api.delete<void>(`/work-packages/${wpId}/watchers/${userId}`);
  }

  // Attachments
  listAttachments(wpId: number): Observable<AttachmentDto[]> {
    return this.api.get<AttachmentDto[]>(`/work-packages/${wpId}/attachments`);
  }

  uploadAttachment(wpId: number, file: File, description?: string): Observable<AttachmentDto> {
    const fd = new FormData();
    fd.append('file', file);
    if (description && description.trim()) {
      fd.append('description', description.trim());
    }
    return this.api.postFormData<AttachmentDto>(`/work-packages/${wpId}/attachments`, fd);
  }

  downloadAttachment(attachmentId: number): Observable<Blob> {
    return this.api.getBlob(`/attachments/${attachmentId}/download`);
  }

  deleteAttachment(wpId: number, attachmentId: number): Observable<void> {
    return this.api.delete<void>(`/work-packages/${wpId}/attachments/${attachmentId}`);
  }

  // Approvals
  listApprovals(wpId: number): Observable<ApprovalRequestDetailDto[]> {
    return this.api.get<ApprovalRequestDetailDto[]>(`/work-packages/${wpId}/approvals`);
  }

  requestApproval(wpId: number, targetStatusId: number): Observable<ApprovalActionResponse> {
    return this.api.post<ApprovalActionResponse>(`/work-packages/${wpId}/approvals/request`, {
      target_status_id: targetStatusId,
    });
  }

  approve(wpId: number, reason?: string): Observable<ApprovalActionResponse> {
    return this.api.post<ApprovalActionResponse>(
      `/work-packages/${wpId}/approvals/approve`,
      reason && reason.trim() ? { reason: reason.trim() } : {},
    );
  }

  reject(wpId: number, reason: string): Observable<ApprovalActionResponse> {
    return this.api.post<ApprovalActionResponse>(`/work-packages/${wpId}/approvals/reject`, {
      reason: reason.trim(),
    });
  }

  // Exports
  exportWorkPackages(
    format: 'csv' | 'xlsx',
    params: ListWorkPackagesParams & { columns?: string },
  ): Observable<Blob> {
    const query: Record<string, QueryParamValue> = {
      format,
      project_id: params.project_id,
      include_subprojects: params.include_subprojects,
      filters: params.filters,
      sort_by: params.sort_by,
      group_by: params.group_by,
      show_hierarchies: params.show_hierarchies,
      show_sums: params.show_sums,
      columns: params.columns,
    };
    return this.api.getBlob('/exports/work-packages', query);
  }

  exportGanttPdf(params: {
    project_id?: number;
    mode: 'day' | 'week' | 'month' | 'quarter';
    show_baselines?: boolean;
    timestamps?: string;
    filters?: string;
  }): Observable<Blob> {
    const query: Record<string, QueryParamValue> = {
      format: 'pdf',
      project_id: params.project_id,
      mode: params.mode,
      show_baselines: params.show_baselines,
      timestamps: params.timestamps,
      filters: params.filters,
    };
    return this.api.getBlob('/exports/gantt', query);
  }
}
