import { inject, Injectable } from '@angular/core';
import { Observable } from 'rxjs';
import {
  BacklogBucketDto,
  BacklogOverviewResponse,
  CompleteSprintRequest,
  CreateBacklogBucketRequest,
  CreateSprintRequest,
  SprintBurndownDto,
  SprintDto,
  StartSprintRequest,
  UpdateBacklogItemRequest,
  UpdateSprintRequest,
} from '../../../core/models/backlog.models';
import { WorkPackageDto } from '../../../core/models/shell.models';
import { ApiClientService } from '../../../core/services/api-client.service';

@Injectable({ providedIn: 'root' })
export class BacklogsApiService {
  private readonly api = inject(ApiClientService);

  getBacklogOverview(projectId: number): Observable<BacklogOverviewResponse> {
    return this.api.get<BacklogOverviewResponse>(`/projects/${projectId}/backlog`);
  }

  listSprints(projectId: number): Observable<SprintDto[]> {
    return this.api.get<SprintDto[]>(`/projects/${projectId}/sprints`);
  }

  createSprint(projectId: number, payload: CreateSprintRequest): Observable<SprintDto> {
    return this.api.post<SprintDto>(`/projects/${projectId}/sprints`, payload);
  }

  updateSprint(sprintId: number, payload: UpdateSprintRequest): Observable<SprintDto> {
    return this.api.patch<SprintDto>(`/sprints/${sprintId}`, payload);
  }

  deleteSprint(sprintId: number): Observable<void> {
    return this.api.delete<void>(`/sprints/${sprintId}`);
  }

  startSprint(sprintId: number, payload?: StartSprintRequest): Observable<SprintDto> {
    return this.api.post<SprintDto>(`/sprints/${sprintId}/start`, payload ?? {});
  }

  completeSprint(sprintId: number, payload?: CompleteSprintRequest): Observable<SprintDto> {
    return this.api.post<SprintDto>(`/sprints/${sprintId}/complete`, payload ?? {});
  }

  getBurndown(
    sprintId: number,
    unit?: 'story_points' | 'estimated_hours' | 'work_package_count',
  ): Observable<SprintBurndownDto> {
    return this.api.get<SprintBurndownDto>(`/sprints/${sprintId}/burndown`, unit ? { unit } : undefined);
  }

  moveBacklogItem(
    projectId: number,
    payload: UpdateBacklogItemRequest,
  ): Observable<WorkPackageDto> {
    return this.api.put<WorkPackageDto>(`/projects/${projectId}/backlog`, payload);
  }

  createBucket(
    projectId: number,
    payload: CreateBacklogBucketRequest,
  ): Observable<BacklogBucketDto> {
    return this.api.post<BacklogBucketDto>(`/projects/${projectId}/backlog/buckets`, payload);
  }

  deleteBucket(projectId: number, bucketId: number): Observable<void> {
    return this.api.delete<void>(`/projects/${projectId}/backlog/buckets/${bucketId}`);
  }
}
