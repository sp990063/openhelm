import { computed, inject, Injectable, signal } from '@angular/core';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import { ProjectDto, WorkPackageDto } from '../../core/models/shell.models';
import { WpFilterSpec } from '../../core/models/work-package.models';
import { ProjectContextService } from '../../core/services/project-context.service';
import { WorkingDaysService } from '../../core/services/working-days.service';
import {
  addCalendarDays,
  buildMonthGrid,
  buildWeekRange,
  parseIsoDate,
  shiftDateRangePreservingDuration,
  shiftMonthAnchor,
  todayIsoDate,
} from '../../shared/scheduling/date-utils';
import { WpApiService } from '../work-packages/services/wp-api.service';

export type CalendarViewMode = 'month' | 'week';

export interface CalendarDayCell {
  iso: string;
  dayNumber: number;
  inCurrentMonth: boolean;
  isToday: boolean;
  isWorking: boolean;
  holidayName: string | null;
}

export interface CalendarWpEntry {
  wp: WorkPackageDto;
  continuesLeft: boolean;
  continuesRight: boolean;
}

@Injectable()
export class CalendarStore {
  private readonly wpApi = inject(WpApiService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly workingDays = inject(WorkingDaysService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly project = signal<ProjectDto | null>(null);
  readonly viewMode = signal<CalendarViewMode>('month');
  readonly anchorDate = signal<string>(todayIsoDate());
  readonly quickSearch = signal('');
  readonly statusFilter = signal<number | null>(null);
  readonly workPackages = signal<WorkPackageDto[]>([]);
  readonly loading = signal(false);
  readonly savingWpId = signal<number | null>(null);
  readonly error = signal<string | null>(null);

  private readonly patchQueues = new Map<number, Promise<void>>();
  private readonly latestLocks = new Map<number, number>();

  readonly gridRows = computed<CalendarDayCell[][]>(() => {
    const mode = this.viewMode();
    const anchor = this.anchorDate();
    const today = todayIsoDate();
    const parsedAnchor = parseIsoDate(anchor);
    const activeMonth = parsedAnchor?.m ?? 1;

    const rawMatrix: string[][] =
      mode === 'month' && parsedAnchor
        ? buildMonthGrid(parsedAnchor.y, parsedAnchor.m)
        : [buildWeekRange(anchor)];

    return rawMatrix.map((week) =>
      week.map((iso) => {
        const p = parseIsoDate(iso);
        return {
          iso,
          dayNumber: p?.d ?? 1,
          inCurrentMonth: mode === 'week' || p?.m === activeMonth,
          isToday: iso === today,
          isWorking: this.workingDays.isWorkingDate(iso),
          holidayName: this.workingDays.holidayName(iso),
        };
      }),
    );
  });

  readonly visibleRange = computed<{ start: string; end: string }>(() => {
    const rows = this.gridRows();
    if (rows.length === 0 || rows[0].length === 0) {
      const t = todayIsoDate();
      return { start: t, end: t };
    }
    return {
      start: rows[0][0].iso,
      end: rows[rows.length - 1][rows[rows.length - 1].length - 1].iso,
    };
  });

  readonly rangeLabel = computed(() => {
    const mode = this.viewMode();
    const anchor = this.anchorDate();
    if (mode === 'month') {
      const p = parseIsoDate(anchor);
      if (p) {
        return `${p.y}-${String(p.m).padStart(2, '0')}`;
      }
      return anchor;
    }
    const { start, end } = this.visibleRange();
    return `${start} – ${end}`;
  });

  readonly entriesByDate = computed<Map<string, CalendarWpEntry[]>>(() => {
    const map = new Map<string, CalendarWpEntry[]>();
    const rows = this.gridRows();
    for (const week of rows) {
      for (const cell of week) {
        map.set(cell.iso, []);
      }
    }
    const { start: visStart, end: visEnd } = this.visibleRange();
    const q = this.quickSearch().trim().toLowerCase();
    const stFilter = this.statusFilter();

    for (const wp of this.workPackages()) {
      if (stFilter !== null && wp.status_id !== stFilter) {
        continue;
      }
      if (
        q &&
        !wp.subject.toLowerCase().includes(q) &&
        !String(wp.id).includes(q)
      ) {
        continue;
      }
      const effStart = wp.start_date ?? wp.due_date;
      const effDue = wp.due_date ?? wp.start_date;
      if (!effStart || !effDue) {
        continue;
      }
      if (effDue < visStart || effStart > visEnd) {
        continue;
      }
      const clampedStart = effStart < visStart ? visStart : effStart;
      const clampedDue = effDue > visEnd ? visEnd : effDue;
      let cur = clampedStart;
      let guard = 0;
      while (cur <= clampedDue && guard < 60) {
        guard++;
        const bucket = map.get(cur);
        if (bucket) {
          bucket.push({
            wp,
            continuesLeft: cur === clampedStart && effStart < cur ? true : cur > effStart,
            continuesRight: cur === clampedDue && effDue > cur ? true : cur < effDue,
          });
        }
        cur = addCalendarDays(cur, 1);
      }
    }
    return map;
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

  async load(): Promise<void> {
    this.loading.set(true);
    this.error.set(null);
    try {
      await this.workingDays.ensureLoaded();
      const { start, end } = this.visibleRange();
      const filters: WpFilterSpec[] = [
        { field: 'dates_interval', operator: '<>d', values: [start, end] },
      ];
      const stFilter = this.statusFilter();
      if (stFilter !== null) {
        filters.push({ field: 'status_id', operator: '=', values: [stFilter] });
      }
      const res = await firstValueFrom(
        this.wpApi.list({
          project_id: this.project()?.id,
          include_subprojects: true,
          module: 'calendar',
          filters: JSON.stringify(filters),
          sort_by: 'start_date:asc,id:asc',
          limit: 400,
        }),
      );
      this.workPackages.set(res.items);
      for (const wp of res.items) {
        this.latestLocks.set(wp.id, wp.lock_version);
      }
      if (!this.auth.isAdmin()) {
        const pids = Array.from(new Set(res.items.map((w) => w.project_id)));
        await this.projectCtx.ensurePermissionsLoaded(pids);
      }
    } catch (err) {
      this.error.set(extractApiErrorMessage(err));
    } finally {
      this.loading.set(false);
    }
  }

  setMode(mode: CalendarViewMode): void {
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

  async rescheduleToDate(wpId: number, targetDateIso: string): Promise<void> {
    const wp = this.workPackages().find((w) => w.id === wpId);
    if (!wp || !this.canEditWp(wp)) {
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

    if (shifted.start_date === wp.start_date && shifted.due_date === wp.due_date) {
      return;
    }

    const prevSnapshot = wp;
    this.workPackages.update((list) =>
      list.map((item) =>
        item.id === wpId
          ? { ...item, start_date: shifted.start_date, due_date: shifted.due_date }
          : item,
      ),
    );

    const prevQueue = this.patchQueues.get(wpId) ?? Promise.resolve();
    const task = prevQueue.then(async () => {
      this.savingWpId.set(wpId);
      try {
        const lock = this.latestLocks.get(wpId) ?? wp.lock_version;
        const res = await firstValueFrom(
          this.wpApi.update(wpId, {
            start_date: shifted.start_date,
            due_date: shifted.due_date,
            lock_version: lock,
          }),
        );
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
      } finally {
        if (this.savingWpId() === wpId) {
          this.savingWpId.set(null);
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
