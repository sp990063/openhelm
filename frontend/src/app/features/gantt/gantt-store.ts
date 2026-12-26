import { computed, inject, Injectable, signal } from '@angular/core';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import {
  ProjectDto,
  WorkPackageDto,
  WpBaselineSnapshotDto,
} from '../../core/models/shell.models';
import { WorkPackageRelationDto } from '../../core/models/work-package.models';
import { MetadataService } from '../../core/services/metadata.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { WorkingDaysService } from '../../core/services/working-days.service';
import {
  extractBlobErrorMessage,
  triggerBlobDownload,
} from '../../shared/utils/file-download.util';
import { WpApiService } from '../work-packages/services/wp-api.service';
import {
  BaselineDeltaInfo,
  computeBaselineDelta,
  computeTimelineBounds,
  GANTT_PX_PER_DAY,
  GanttZoomLevel,
  normalizeDependencyEdges,
  NormalizedDependencyEdge,
} from './gantt-utils';

export type BaselinePreset = 'oneDayAgo' | 'oneWeekAgo' | 'oneMonthAgo' | 'custom';

export interface GanttRow {
  wp: WorkPackageDto;
  depth: number;
  hasChildren: boolean;
  expanded: boolean;
  isMilestone: boolean;
  baseline: WpBaselineSnapshotDto | undefined;
  delta: BaselineDeltaInfo | null;
}

@Injectable()
export class GanttStore {
  private readonly wpApi = inject(WpApiService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly metadata = inject(MetadataService);
  private readonly auth = inject(AuthStore);
  readonly workingDays = inject(WorkingDaysService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly project = signal<ProjectDto | null>(null);
  readonly zoom = signal<GanttZoomLevel>('day');
  readonly quickSearch = signal('');
  readonly workPackages = signal<WorkPackageDto[]>([]);
  readonly relations = signal<WorkPackageRelationDto[]>([]);
  readonly collapsedParentIds = signal<Set<number>>(new Set());

  readonly baselineEnabled = signal(false);
  readonly baselinePreset = signal<BaselinePreset>('oneDayAgo');
  readonly baselineCustomLocal = signal<string>('');
  readonly baselinesByWp = signal<Record<string, WpBaselineSnapshotDto[]>>({});

  readonly loading = signal(false);
  readonly savingWpId = signal<number | null>(null);
  readonly exportingPdf = signal(false);
  readonly error = signal<string | null>(null);

  private readonly latestLocks = new Map<number, number>();

  readonly pxPerDay = computed(() => GANTT_PX_PER_DAY[this.zoom()]);

  readonly milestoneTypeIds = computed(() => {
    const set = new Set<number>();
    for (const t of this.metadata.types()) {
      if (t.is_milestone) {
        set.add(t.id);
      }
    }
    return set;
  });

  readonly rows = computed<GanttRow[]>(() => {
    const items = this.workPackages();
    const q = this.quickSearch().trim().toLowerCase();
    const collapsed = this.collapsedParentIds();
    const baselines = this.baselinesByWp();
    const blEnabled = this.baselineEnabled();
    const milestoneTypes = this.milestoneTypeIds();

    const idSet = new Set(items.map((w) => w.id));
    const hasChildrenSet = new Set<number>();
    for (const w of items) {
      if (w.parent_id !== null && idSet.has(w.parent_id)) {
        hasChildrenSet.add(w.parent_id);
      }
    }

    // Order in hierarchy order: children immediately after parents
    const childrenByParent = new Map<number | null, WorkPackageDto[]>();
    for (const w of items) {
      const parentKey = w.parent_id !== null && idSet.has(w.parent_id) ? w.parent_id : null;
      const list = childrenByParent.get(parentKey) ?? [];
      list.push(w);
      childrenByParent.set(parentKey, list);
    }

    const ordered: Array<{ wp: WorkPackageDto; depth: number }> = [];
    const visited = new Set<number>();
    const walk = (parentId: number | null, depth: number, hidden: boolean) => {
      const children = childrenByParent.get(parentId) ?? [];
      for (const child of children) {
        if (visited.has(child.id)) {
          continue;
        }
        visited.add(child.id);
        if (!hidden) {
          ordered.push({ wp: child, depth });
        }
        const childHidden = hidden || collapsed.has(child.id);
        walk(child.id, depth + 1, childHidden);
      }
    };
    walk(null, 0, false);

    // Fallback for any disconnected cycles/orphans
    for (const w of items) {
      if (!visited.has(w.id)) {
        ordered.push({ wp: w, depth: w.depth ?? 0 });
      }
    }

    const out: GanttRow[] = [];
    for (const entry of ordered) {
      const w = entry.wp;
      if (q && !w.subject.toLowerCase().includes(q) && !String(w.id).includes(q)) {
        continue;
      }
      const snap = blEnabled ? baselines[String(w.id)]?.[0] : undefined;
      const delta = blEnabled ? computeBaselineDelta(w, snap) : null;
      const isMilestone = milestoneTypes.has(w.type_id);
      out.push({
        wp: w,
        depth: entry.depth,
        hasChildren: hasChildrenSet.has(w.id),
        expanded: !collapsed.has(w.id),
        isMilestone,
        baseline: snap,
        delta,
      });
    }
    return out;
  });

  readonly bounds = computed(() =>
    computeTimelineBounds(this.workPackages(), this.baselineEnabled() ? this.baselinesByWp() : {}),
  );

  readonly dependencyEdges = computed<NormalizedDependencyEdge[]>(() => {
    const visibleRows = this.rows();
    const rowIdxById = new Map<number, number>();
    const wpById = new Map<number, WorkPackageDto>();
    visibleRows.forEach((r, idx) => {
      rowIdxById.set(r.wp.id, idx);
      wpById.set(r.wp.id, r.wp);
    });
    return normalizeDependencyEdges(this.relations(), rowIdxById, wpById);
  });

  canEditWp(wp: WorkPackageDto): boolean {
    if (this.auth.isAdmin()) {
      return true;
    }
    if (wp.status_is_readonly) {
      return false;
    }
    return this.projectCtx.hasPermissionForProject(wp.project_id, 'edit_work_packages');
  }

  canAddInCurrentContext(): boolean {
    if (this.auth.isAdmin()) {
      return true;
    }
    const proj = this.project();
    if (proj) {
      return this.projectCtx.hasPermissionForProject(proj.id, 'add_work_packages');
    }
    return this.projectCtx
      .activeProjects()
      .some((p) => this.projectCtx.hasPermissionForProject(p.id, 'add_work_packages'));
  }

  resolveBaselineTimestampParam(): string | undefined {
    if (!this.baselineEnabled()) {
      return undefined;
    }
    const preset = this.baselinePreset();
    if (preset === 'custom') {
      const local = this.baselineCustomLocal().trim();
      if (!local) {
        return undefined;
      }
      const parsed = new Date(local);
      if (Number.isNaN(parsed.getTime())) {
        return undefined;
      }
      return JSON.stringify([parsed.toISOString()]);
    }
    return JSON.stringify([`${preset}@00:00+00:00`]);
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.error.set(null);
    try {
      await Promise.all([this.workingDays.ensureLoaded(), this.metadata.ensureLoaded()]);
      const timestamps = this.resolveBaselineTimestampParam();
      const allWps: WorkPackageDto[] = [];
      const allRelations: WorkPackageRelationDto[] = [];
      const seenRelIds = new Set<number>();
      const mergedBaselines: Record<number, WpBaselineSnapshotDto[]> = {};
      let cursor: string | undefined;

      while (true) {
        const res = await firstValueFrom(
          this.wpApi.list({
            project_id: this.project()?.id,
            include_subprojects: true,
            module: 'gantt',
            include_relations: true,
            show_hierarchies: true,
            timestamps,
            cursor,
            limit: 500,
          }),
        );
        allWps.push(...res.items);
        for (const rel of res.relations ?? []) {
          if (!seenRelIds.has(rel.id)) {
            seenRelIds.add(rel.id);
            allRelations.push(rel);
          }
        }
        Object.assign(mergedBaselines, res.baselines_by_wp ?? {});
        if (!res.has_more || !res.next_cursor || allWps.length >= 5000) {
          break;
        }
        cursor = res.next_cursor;
      }

      this.workPackages.set(allWps);
      this.relations.set(allRelations);
      this.baselinesByWp.set(mergedBaselines);
      for (const wp of allWps) {
        this.latestLocks.set(wp.id, wp.lock_version);
      }

      if (!this.auth.isAdmin()) {
        const pids = Array.from(new Set(allWps.map((w) => w.project_id)));
        await this.projectCtx.ensurePermissionsLoaded(pids);
      }
    } catch (err) {
      this.error.set(extractApiErrorMessage(err));
    } finally {
      this.loading.set(false);
    }
  }

  toggleCollapse(wpId: number): void {
    const next = new Set(this.collapsedParentIds());
    if (next.has(wpId)) {
      next.delete(wpId);
    } else {
      next.add(wpId);
    }
    this.collapsedParentIds.set(next);
  }

  toggleBaseline(): void {
    this.baselineEnabled.update((v) => !v);
    void this.load();
  }

  setBaselinePreset(preset: BaselinePreset): void {
    this.baselinePreset.set(preset);
    if (this.baselineEnabled() && preset !== 'custom') {
      void this.load();
    }
  }

  applyCustomBaseline(localDatetime: string): void {
    this.baselineCustomLocal.set(localDatetime);
    this.baselinePreset.set('custom');
    if (this.baselineEnabled() && localDatetime.trim()) {
      void this.load();
    }
  }

  async updateBarDates(wpId: number, startDate: string | null, dueDate: string | null): Promise<void> {
    const wp = this.workPackages().find((w) => w.id === wpId);
    if (!wp || !this.canEditWp(wp)) {
      return;
    }
    if (startDate === wp.start_date && dueDate === wp.due_date) {
      return;
    }

    this.savingWpId.set(wpId);
    try {
      const lock = this.latestLocks.get(wpId) ?? wp.lock_version;
      await firstValueFrom(
        this.wpApi.update(wpId, {
          start_date: startDate,
          due_date: dueDate,
          lock_version: lock,
        }),
      );
      await this.load();
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('COMMON.ERROR'),
        detail: extractApiErrorMessage(err),
      });
      await this.load();
    } finally {
      if (this.savingWpId() === wpId) {
        this.savingWpId.set(null);
      }
    }
  }

  async toggleScheduleManually(wp: WorkPackageDto): Promise<void> {
    if (!this.canEditWp(wp)) {
      return;
    }
    this.savingWpId.set(wp.id);
    try {
      const lock = this.latestLocks.get(wp.id) ?? wp.lock_version;
      await firstValueFrom(
        this.wpApi.update(wp.id, {
          schedule_manually: !wp.schedule_manually,
          lock_version: lock,
        }),
      );
      await this.load();
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('COMMON.ERROR'),
        detail: extractApiErrorMessage(err),
      });
      await this.load();
    } finally {
      if (this.savingWpId() === wp.id) {
        this.savingWpId.set(null);
      }
    }
  }

  async exportPdf(): Promise<void> {
    if (this.exportingPdf()) {
      return;
    }
    this.exportingPdf.set(true);
    try {
      const q = this.quickSearch().trim();
      const filters = q
        ? JSON.stringify([{ field: 'search', operator: '~', values: [q] }])
        : undefined;
      const timestamps = this.resolveBaselineTimestampParam();
      const blob = await firstValueFrom(
        this.wpApi.exportGanttPdf({
          project_id: this.project()?.id,
          mode: this.zoom(),
          show_baselines: this.baselineEnabled() ? true : undefined,
          timestamps,
          filters,
        }),
      );
      triggerBlobDownload(blob, 'gantt-chart.pdf');
    } catch (err) {
      const detail = await extractBlobErrorMessage(
        err,
        this.transloco.translate('ERRORS.UNEXPECTED'),
      );
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('COMMON.EXPORT_FAILED'),
        detail,
      });
    } finally {
      this.exportingPdf.set(false);
    }
  }
}
