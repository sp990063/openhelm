import { CdkDragDrop, moveItemInArray, transferArrayItem } from '@angular/cdk/drag-drop';
import { computed, inject, Injectable, signal } from '@angular/core';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import {
  BacklogBucketDto,
  CompleteSprintRequest,
  CreateSprintRequest,
  SprintBurndownDto,
  SprintDto,
  StartSprintRequest,
  UpdateSprintRequest,
} from '../../../core/models/backlog.models';
import { ProjectDto, WorkPackageDto } from '../../../core/models/shell.models';
import { ApiClientService } from '../../../core/services/api-client.service';
import { ProjectContextService } from '../../../core/services/project-context.service';
import { BacklogsApiService } from '../services/backlogs-api.service';

@Injectable()
export class BacklogsStore {
  private readonly backlogsApi = inject(BacklogsApiService);
  private readonly api = inject(ApiClientService);
  private readonly auth = inject(AuthStore);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly project = signal<ProjectDto | null>(null);
  readonly sprints = signal<SprintDto[]>([]);
  readonly buckets = signal<BacklogBucketDto[]>([]);
  readonly backlogItems = signal<WorkPackageDto[]>([]);
  readonly sprintItemsMap = signal<Record<number, WorkPackageDto[]>>({});
  readonly selectedBurndownSprintId = signal<number | null>(null);
  readonly burndownData = signal<SprintBurndownDto | null>(null);
  readonly burndownUnit = signal<'story_points' | 'estimated_hours' | 'work_package_count'>('story_points');
  readonly loading = signal(false);
  readonly burndownLoading = signal(false);
  readonly saving = signal(false);
  readonly errorBanner = signal<string | null>(null);

  readonly activeSprints = computed(() =>
    this.sprints().filter((s) => s.status === 'active'),
  );
  readonly plannedSprints = computed(() =>
    this.sprints().filter((s) => s.status === 'planned'),
  );
  readonly completedSprints = computed(() =>
    this.sprints().filter((s) => s.status === 'completed'),
  );

  readonly burndownCandidates = computed(() => [
    ...this.activeSprints(),
    ...this.completedSprints(),
    ...this.plannedSprints(),
  ]);

  readonly canManageSprints = computed(() => {
    const pid = this.project()?.id ?? null;
    if (this.auth.isAdmin()) {
      return true;
    }
    return pid !== null && this.projectCtx.hasPermissionForProject(pid, 'manage_sprints');
  });

  readonly canEditWps = computed(() => {
    const pid = this.project()?.id ?? null;
    if (this.auth.isAdmin()) {
      return true;
    }
    return pid !== null && this.projectCtx.hasPermissionForProject(pid, 'edit_work_packages');
  });

  readonly backlogTotalPoints = computed(() =>
    this.backlogItems().reduce((sum, wp) => sum + (wp.story_points ?? 0), 0),
  );

  sprintItems(sprintId: number): WorkPackageDto[] {
    return this.sprintItemsMap()[sprintId] ?? [];
  }

  sprintTotalPoints(sprintId: number): number {
    return this.sprintItems(sprintId).reduce((sum, wp) => sum + (wp.story_points ?? 0), 0);
  }

  clearError(): void {
    this.errorBanner.set(null);
  }

  async load(project: ProjectDto): Promise<void> {
    this.project.set(project);
    this.loading.set(true);
    this.errorBanner.set(null);
    try {
      const ov = await firstValueFrom(this.backlogsApi.getBacklogOverview(project.id));
      this.sprints.set(ov.sprints);
      this.buckets.set(ov.buckets);
      this.backlogItems.set(ov.backlog_items);
      const map: Record<number, WorkPackageDto[]> = {};
      for (const s of ov.sprints) {
        map[s.id] = ov.sprint_items[String(s.id)] ?? [];
      }
      this.sprintItemsMap.set(map);

      const currentBdId = this.selectedBurndownSprintId();
      const existsCurrent =
        currentBdId !== null && ov.sprints.some((s) => s.id === currentBdId);
      const defaultBdSprint = existsCurrent
        ? currentBdId
        : ov.sprints.find((s) => s.status === 'active')?.id ??
          ov.sprints.find((s) => s.status === 'completed')?.id ??
          ov.sprints[0]?.id ??
          null;
      if (defaultBdSprint !== null) {
        await this.selectBurndownSprint(defaultBdSprint);
      } else {
        this.selectedBurndownSprintId.set(null);
        this.burndownData.set(null);
      }
    } catch (err) {
      this.errorBanner.set(extractApiErrorMessage(err));
    } finally {
      this.loading.set(false);
    }
  }

  async selectBurndownSprint(sprintId: number): Promise<void> {
    this.selectedBurndownSprintId.set(sprintId);
    this.burndownLoading.set(true);
    try {
      const data = await firstValueFrom(
        this.backlogsApi.getBurndown(sprintId, this.burndownUnit()),
      );
      this.burndownData.set(data);
    } catch (err) {
      this.errorBanner.set(extractApiErrorMessage(err));
    } finally {
      this.burndownLoading.set(false);
    }
  }

  async setBurndownUnit(
    unit: 'story_points' | 'estimated_hours' | 'work_package_count',
  ): Promise<void> {
    this.burndownUnit.set(unit);
    const sid = this.selectedBurndownSprintId();
    if (sid !== null) {
      await this.selectBurndownSprint(sid);
    }
  }

  async createSprint(payload: CreateSprintRequest): Promise<boolean> {
    const proj = this.project();
    if (!proj) {
      return false;
    }
    this.saving.set(true);
    this.errorBanner.set(null);
    try {
      const created = await firstValueFrom(this.backlogsApi.createSprint(proj.id, payload));
      this.sprints.update((list) => [...list, created]);
      this.sprintItemsMap.update((m) => ({ ...m, [created.id]: [] }));
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.CREATED_SUCCESS'),
        detail: created.name,
      });
      return true;
    } catch (err) {
      const msg = extractApiErrorMessage(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: 'error', summary: msg });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async updateSprint(sprintId: number, payload: UpdateSprintRequest): Promise<boolean> {
    this.saving.set(true);
    this.errorBanner.set(null);
    try {
      const updated = await firstValueFrom(this.backlogsApi.updateSprint(sprintId, payload));
      this.sprints.update((list) => list.map((s) => (s.id === sprintId ? updated : s)));
      if (this.selectedBurndownSprintId() === sprintId) {
        await this.selectBurndownSprint(sprintId);
      }
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
      });
      return true;
    } catch (err) {
      const msg = extractApiErrorMessage(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: 'error', summary: msg });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async deleteSprint(sprintId: number): Promise<boolean> {
    const proj = this.project();
    if (!proj) {
      return false;
    }
    this.saving.set(true);
    try {
      await firstValueFrom(this.backlogsApi.deleteSprint(sprintId));
      await this.load(proj);
      return true;
    } catch (err) {
      const msg = extractApiErrorMessage(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: 'error', summary: msg });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async startSprint(sprintId: number, payload?: StartSprintRequest): Promise<boolean> {
    this.saving.set(true);
    this.errorBanner.set(null);
    try {
      const started = await firstValueFrom(this.backlogsApi.startSprint(sprintId, payload));
      this.sprints.update((list) => list.map((s) => (s.id === sprintId ? started : s)));
      await this.selectBurndownSprint(sprintId);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('SPRINTS.STARTED_SUCCESS'),
        detail: started.name,
      });
      return true;
    } catch (err) {
      const msg = extractApiErrorMessage(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: 'error', summary: msg });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async completeSprint(sprintId: number, payload?: CompleteSprintRequest): Promise<boolean> {
    const proj = this.project();
    if (!proj) {
      return false;
    }
    this.saving.set(true);
    this.errorBanner.set(null);
    try {
      const completed = await firstValueFrom(this.backlogsApi.completeSprint(sprintId, payload));
      await this.load(proj);
      await this.selectBurndownSprint(completed.id);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('SPRINTS.COMPLETED_SUCCESS'),
        detail: completed.name,
      });
      return true;
    } catch (err) {
      const msg = extractApiErrorMessage(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: 'error', summary: msg });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async moveItem(
    event: CdkDragDrop<WorkPackageDto[]>,
    targetSprintId: number | null,
  ): Promise<void> {
    const proj = this.project();
    if (!proj) {
      return;
    }
    const wp: WorkPackageDto | undefined =
      event.item?.data ?? event.previousContainer.data[event.previousIndex];
    if (!wp) {
      return;
    }

    const prevBacklog = [...this.backlogItems()];
    const prevSprintMap: Record<number, WorkPackageDto[]> = {};
    for (const [k, v] of Object.entries(this.sprintItemsMap())) {
      prevSprintMap[Number(k)] = [...v];
    }

    const srcSprintId = this.parseContainerSprintId(event.previousContainer.id);
    const nextBacklog = [...prevBacklog];
    const nextSprintMap: Record<number, WorkPackageDto[]> = {};
    for (const [k, v] of Object.entries(prevSprintMap)) {
      nextSprintMap[Number(k)] = [...v];
    }

    const srcList = srcSprintId === null ? nextBacklog : (nextSprintMap[srcSprintId] ??= []);
    const dstList = targetSprintId === null ? nextBacklog : (nextSprintMap[targetSprintId] ??= []);

    const srcIdx = srcList.findIndex((item) => item.id === wp.id);
    if (srcIdx < 0) {
      return;
    }

    if (srcSprintId === targetSprintId) {
      moveItemInArray(dstList, srcIdx, event.currentIndex);
    } else {
      transferArrayItem(srcList, dstList, srcIdx, event.currentIndex);
      dstList[event.currentIndex] = {
        ...dstList[event.currentIndex],
        sprint_id: targetSprintId,
        backlog_bucket_id: null,
      };
    }

    const reindexedDst = dstList.map((item, idx) => ({ ...item, position: idx }));
    if (targetSprintId === null) {
      this.backlogItems.set(reindexedDst);
    } else {
      nextSprintMap[targetSprintId] = reindexedDst;
      this.backlogItems.set(nextBacklog);
    }
    this.sprintItemsMap.set(nextSprintMap);
    this.errorBanner.set(null);

    try {
      const updatedWp = await firstValueFrom(
        this.backlogsApi.moveBacklogItem(proj.id, {
          work_package_id: wp.id,
          sprint_id: targetSprintId,
          backlog_bucket_id: null,
          position: event.currentIndex,
          lock_version: wp.lock_version,
          ordered_ids: reindexedDst.map((item) => item.id),
        }),
      );

      this.replaceWpInLists(updatedWp);
      const bdId = this.selectedBurndownSprintId();
      if (bdId !== null && (bdId === srcSprintId || bdId === targetSprintId)) {
        await this.selectBurndownSprint(bdId);
      }
    } catch (err) {
      this.backlogItems.set(prevBacklog);
      this.sprintItemsMap.set(prevSprintMap);
      const msg = extractApiErrorMessage(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: 'error', summary: msg });
    }
  }

  async updateStoryPoints(
    wp: WorkPackageDto,
    rawValue: string | number | null,
  ): Promise<boolean> {
    const rawStr = rawValue === null || rawValue === undefined ? '' : String(rawValue).trim();
    const parsed = rawStr === '' ? null : Math.max(0, Math.floor(Number(rawStr)));
    if (parsed !== null && !Number.isFinite(parsed)) {
      return false;
    }
    if (parsed === wp.story_points) {
      const canonicalStr = wp.story_points === null ? '' : String(wp.story_points);
      return rawStr === canonicalStr;
    }
    this.errorBanner.set(null);
    try {
      const updated = await firstValueFrom(
        this.api.patch<WorkPackageDto>(`/work-packages/${wp.id}`, {
          story_points: parsed,
          lock_version: wp.lock_version,
        }),
      );
      this.replaceWpInLists(updated);
      const bdId = this.selectedBurndownSprintId();
      if (bdId !== null && updated.sprint_id === bdId) {
        await this.selectBurndownSprint(bdId);
      }
      return true;
    } catch (err) {
      const msg = extractApiErrorMessage(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: 'error', summary: msg });
      return false;
    }
  }

  async reload(): Promise<void> {
    const proj = this.project();
    if (proj) {
      await this.load(proj);
    }
  }

  private parseContainerSprintId(id: string): number | null {
    if (id === 'backlog') {
      return null;
    }
    const stripped = id.startsWith('sprint-') ? id.slice('sprint-'.length) : id;
    const n = Number(stripped);
    return Number.isFinite(n) ? n : null;
  }

  private replaceWpInLists(updated: WorkPackageDto): void {
    this.backlogItems.update((list) =>
      list.map((item) => (item.id === updated.id ? updated : item)),
    );
    this.sprintItemsMap.update((map) => {
      const next: Record<number, WorkPackageDto[]> = {};
      for (const [k, v] of Object.entries(map)) {
        next[Number(k)] = v.map((item) => (item.id === updated.id ? updated : item));
      }
      return next;
    });
  }
}
