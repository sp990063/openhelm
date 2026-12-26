import { computed, inject, Injectable, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { catchError, firstValueFrom, of } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import { ProjectDto, WorkPackageDto } from '../../core/models/shell.models';
import { AssignableUserDto } from '../../core/models/working-days.models';
import { WpFilterSpec } from '../../core/models/work-package.models';
import { ProjectContextService } from '../../core/services/project-context.service';
import { WorkingDaysService } from '../../core/services/working-days.service';
import {
  addCalendarDays,
  buildMonthGrid,
  buildWeekRange,
  diffCalendarDays,
  parseIsoDate,
  shiftDateRangePreservingDuration,
  shiftMonthAnchor,
  todayIsoDate,
} from '../../shared/scheduling/date-utils';
import { ProjectApiService } from '../projects/services/project-api.service';
import { WpApiService } from '../work-packages/services/wp-api.service';

export type TeamPlannerMode = 'week' | 'month';

export interface PlannerDayCol {
  iso: string;
  dayNumber: number;
  isToday: boolean;
  isWorking: boolean;
  holidayName: string | null;
}

export interface PlannerLaneItem {
  wp: WorkPackageDto;
  startCol: number;
  spanCols: number;
  trackIndex: number;
}

export interface PlannerLane {
  id: number | null;
  label: string;
  isUnassigned: boolean;
  items: PlannerLaneItem[];
  trackCount: number;
}

@Injectable()
export class TeamPlannerStore {
  private readonly wpApi = inject(WpApiService);
  private readonly projectApi = inject(ProjectApiService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly workingDays = inject(WorkingDaysService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly project = signal<ProjectDto | null>(null);
  readonly viewMode = signal<TeamPlannerMode>('week');
  readonly anchorDate = signal<string>(todayIsoDate());
  readonly quickSearch = signal('');
  readonly assignableUsers = signal<AssignableUserDto[]>([]);
  readonly hiddenAssigneeIds = signal<Set<number>>(new Set());
  readonly showUnassigned = signal(true);
  readonly workPackages = signal<WorkPackageDto[]>([]);
  readonly loading = signal(false);
  readonly error = signal<string | null>(null);

  private readonly patchQueues = new Map<number, Promise<void>>();
  private readonly latestLocks = new Map<number, number>();

  readonly dayColumns = computed<PlannerDayCol[]>(() => {
    const mode = this.viewMode();
    const anchor = this.anchorDate();
    const today = todayIsoDate();

    let dates: string[];
    if (mode === 'week') {
      dates = buildWeekRange(anchor);
    } else {
      const p = parseIsoDate(anchor);
      if (p) {
        const lastDay = new Date(Date.UTC(p.y, p.m, 0)).getUTCDate();
        const prefix = `${p.y}-${String(p.m).padStart(2, '0')}`;
        dates = Array.from({ length: lastDay }, (_, i) => `${prefix}-${String(i + 1).padStart(2, '0')}`);
      } else {
        dates = buildMonthGrid(2026, 12).flat();
      }
    }

    return dates.map((iso) => {
      const p = parseIsoDate(iso);
      return {
        iso,
        dayNumber: p?.d ?? 1,
        isToday: iso === today,
        isWorking: this.workingDays.isWorkingDate(iso),
        holidayName: this.workingDays.holidayName(iso),
      };
    });
  });

  readonly visibleRange = computed<{ start: string; end: string }>(() => {
    const cols = this.dayColumns();
    if (cols.length === 0) {
      const t = todayIsoDate();
      return { start: t, end: t };
    }
    return { start: cols[0].iso, end: cols[cols.length - 1].iso };
  });

  readonly rangeLabel = computed(() => {
    const { start, end } = this.visibleRange();
    if (this.viewMode() === 'month') {
      const p = parseIsoDate(this.anchorDate());
      if (p) {
        return `${p.y}-${String(p.m).padStart(2, '0')}`;
      }
    }
    return `${start} – ${end}`;
  });

  readonly lanes = computed<PlannerLane[]>(() => {
    this.activeTranslations();
    const cols = this.dayColumns();
    if (cols.length === 0) {
      return [];
    }
    const visStart = cols[0].iso;
    const visEnd = cols[cols.length - 1].iso;
    const totalCols = cols.length;
    const q = this.quickSearch().trim().toLowerCase();

    const byAssignee = new Map<number | null, WorkPackageDto[]>();
    for (const wp of this.workPackages()) {
      if (
        q &&
        !wp.subject.toLowerCase().includes(q) &&
        !String(wp.id).includes(q)
      ) {
        continue;
      }
      const effStart = wp.start_date ?? wp.due_date;
      const effDue = wp.due_date ?? wp.start_date;
      if (!effStart || !effDue || effDue < visStart || effStart > visEnd) {
        continue;
      }
      const key = wp.assigned_to_id ?? null;
      const bucket = byAssignee.get(key) ?? [];
      bucket.push(wp);
      byAssignee.set(key, bucket);
    }

    const packLaneItems = (wps: WorkPackageDto[]): { items: PlannerLaneItem[]; trackCount: number } => {
      const sorted = [...wps].sort((a, b) => {
        const sa = a.start_date ?? a.due_date ?? '';
        const sb = b.start_date ?? b.due_date ?? '';
        return sa.localeCompare(sb) || a.id - b.id;
      });
      const trackEnds: number[] = [];
      const items: PlannerLaneItem[] = [];
      for (const wp of sorted) {
        const effStart = wp.start_date ?? wp.due_date ?? visStart;
        const effDue = wp.due_date ?? wp.start_date ?? effStart;
        const startCol = Math.max(0, diffCalendarDays(visStart, effStart));
        const endCol = Math.min(totalCols - 1, diffCalendarDays(visStart, effDue));
        const spanCols = Math.max(1, endCol - startCol + 1);

        let trackIndex = trackEnds.findIndex((lastEnd) => lastEnd < startCol);
        if (trackIndex === -1) {
          trackIndex = trackEnds.length;
          trackEnds.push(endCol);
        } else {
          trackEnds[trackIndex] = endCol;
        }
        items.push({ wp, startCol, spanCols, trackIndex });
      }
      return { items, trackCount: Math.max(1, trackEnds.length) };
    };

    const result: PlannerLane[] = [];
    if (this.showUnassigned()) {
      const packed = packLaneItems(byAssignee.get(null) ?? []);
      result.push({
        id: null,
        label: this.transloco.translate('TEAM_PLANNER.UNASSIGNED'),
        isUnassigned: true,
        items: packed.items,
        trackCount: packed.trackCount,
      });
    }

    const hidden = this.hiddenAssigneeIds();
    const userMap = new Map<number, AssignableUserDto>();
    for (const u of this.assignableUsers()) {
      userMap.set(u.id, u);
    }
    // Include any assignee that appears in WPs even if outside membership list
    for (const wp of this.workPackages()) {
      if (wp.assigned_to_id && !userMap.has(wp.assigned_to_id)) {
        userMap.set(wp.assigned_to_id, {
          id: wp.assigned_to_id,
          login: wp.assigned_to_login ?? String(wp.assigned_to_id),
          firstname: wp.assigned_to_name ?? wp.assigned_to_login ?? '',
          lastname: '',
          name: wp.assigned_to_name || wp.assigned_to_login || `#${wp.assigned_to_id}`,
        });
      }
    }

    const sortedUsers = Array.from(userMap.values()).sort((a, b) =>
      a.name.localeCompare(b.name),
    );
    for (const u of sortedUsers) {
      if (hidden.has(u.id)) {
        continue;
      }
      const packed = packLaneItems(byAssignee.get(u.id) ?? []);
      result.push({
        id: u.id,
        label: u.name || u.login,
        isUnassigned: false,
        items: packed.items,
        trackCount: packed.trackCount,
      });
    }

    return result;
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

  canAssignWp(wp: WorkPackageDto): boolean {
    if (this.auth.isAdmin()) {
      return true;
    }
    return this.projectCtx.hasPermissionForProject(wp.project_id, 'assign_work_packages');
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

  async load(): Promise<void> {
    this.loading.set(true);
    this.error.set(null);
    try {
      await this.workingDays.ensureLoaded();
      const proj = this.project();
      const { start, end } = this.visibleRange();
      const filters: WpFilterSpec[] = [
        { field: 'dates_interval', operator: '<>d', values: [start, end] },
      ];

      const [res, users] = await Promise.all([
        firstValueFrom(
          this.wpApi.list({
            project_id: proj?.id,
            include_subprojects: true,
            module: 'team_planner',
            filters: JSON.stringify(filters),
            sort_by: 'start_date:asc,id:asc',
            limit: 400,
          }),
        ),
        firstValueFrom(
          (proj
            ? this.projectApi.listAssignableUsers(proj.id)
            : this.projectApi.listGlobalAssignableUsers()
          ).pipe(catchError(() => of<AssignableUserDto[]>([]))),
        ),
      ]);

      this.workPackages.set(res.items);
      this.assignableUsers.set(users);
      for (const wp of res.items) {
        this.latestLocks.set(wp.id, wp.lock_version);
      }

      if (!this.auth.isAdmin()) {
        const pids = Array.from(new Set(res.items.map((w) => w.project_id)));
        if (proj && !pids.includes(proj.id)) {
          pids.push(proj.id);
        }
        await this.projectCtx.ensurePermissionsLoaded(pids);
      }
    } catch (err) {
      this.error.set(extractApiErrorMessage(err));
    } finally {
      this.loading.set(false);
    }
  }

  setMode(mode: TeamPlannerMode): void {
    if (this.viewMode() === mode) {
      return;
    }
    this.viewMode.set(mode);
    void this.load();
  }

  navigatePrev(): void {
    if (this.viewMode() === 'month') {
      this.anchorDate.set(shiftMonthAnchor(this.anchorDate(), -1));
    } else {
      this.anchorDate.set(addCalendarDays(this.anchorDate(), -7));
    }
    void this.load();
  }

  navigateNext(): void {
    if (this.viewMode() === 'month') {
      this.anchorDate.set(shiftMonthAnchor(this.anchorDate(), 1));
    } else {
      this.anchorDate.set(addCalendarDays(this.anchorDate(), 7));
    }
    void this.load();
  }

  navigateToday(): void {
    this.anchorDate.set(todayIsoDate());
    void this.load();
  }

  toggleAssigneeVisibility(userId: number): void {
    const next = new Set(this.hiddenAssigneeIds());
    if (next.has(userId)) {
      next.delete(userId);
    } else {
      next.add(userId);
    }
    this.hiddenAssigneeIds.set(next);
  }

  async moveTask(wpId: number, targetAssigneeId: number | null, targetDateIso: string): Promise<void> {
    const wp = this.workPackages().find((w) => w.id === wpId);
    if (!wp || !this.canEditWp(wp)) {
      return;
    }

    const assigneeChanged = (wp.assigned_to_id ?? null) !== targetAssigneeId;
    if (assigneeChanged && !this.canAssignWp(wp)) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('COMMON.ERROR'),
        detail: this.transloco.translate('TEAM_PLANNER.REASSIGN_FORBIDDEN'),
      });
      return;
    }

    const shifted = shiftDateRangePreservingDuration(
      wp.start_date,
      wp.due_date,
      targetDateIso,
      this.workingDays.workingDaySet(),
      this.workingDays.holidayDateSet(),
      wp.ignore_non_working_days,
    );
    const datesChanged =
      shifted.start_date !== wp.start_date || shifted.due_date !== wp.due_date;

    if (!assigneeChanged && !datesChanged) {
      return;
    }

    const prevSnapshot = wp;
    const targetUser = this.assignableUsers().find((u) => u.id === targetAssigneeId);
    this.workPackages.update((list) =>
      list.map((item) =>
        item.id === wpId
          ? {
              ...item,
              start_date: shifted.start_date,
              due_date: shifted.due_date,
              assigned_to_id: targetAssigneeId,
              assigned_to_name: targetUser?.name ?? null,
              assigned_to_login: targetUser?.login ?? null,
            }
          : item,
      ),
    );

    const prevQueue = this.patchQueues.get(wpId) ?? Promise.resolve();
    const task = prevQueue.then(async () => {
      try {
        const lock = this.latestLocks.get(wpId) ?? wp.lock_version;
        const payload: Record<string, unknown> = { lock_version: lock };
        if (datesChanged) {
          payload['start_date'] = shifted.start_date;
          payload['due_date'] = shifted.due_date;
        }
        if (assigneeChanged) {
          payload['assigned_to_id'] = targetAssigneeId;
        }
        const res = await firstValueFrom(this.wpApi.update(wpId, payload));
        this.applyMutationUpdates(res, res.cascaded_work_packages ?? []);
      } catch (err) {
        this.workPackages.update((list) =>
          list.map((item) => (item.id === wpId ? prevSnapshot : item)),
        );
        this.messageService.add({
          severity: 'error',
          summary: this.transloco.translate('COMMON.ERROR'),
          detail: extractApiErrorMessage(err),
        });
        const status = (err as { status?: number })?.status;
        if (status === 409) {
          await this.load();
        }
      }
    });
    this.patchQueues.set(wpId, task);
    await task;
  }

  private applyMutationUpdates(primary: WorkPackageDto, cascaded: WorkPackageDto[]): void {
    const byId = new Map<number, WorkPackageDto>();
    byId.set(primary.id, primary);
    for (const c of cascaded) {
      byId.set(c.id, c);
    }
    for (const [id, updated] of byId) {
      this.latestLocks.set(id, updated.lock_version);
    }
    this.workPackages.update((list) => list.map((item) => byId.get(item.id) ?? item));
  }
}
