import { CommonModule } from '@angular/common';
import { Component, computed, DestroyRef, inject, OnInit, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { AuthStore } from '../../core/auth/auth.store';
import { ProjectDto, WorkPackageDto } from '../../core/models/shell.models';
import { MetadataService } from '../../core/services/metadata.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { QuickCreateWpService } from '../../core/services/quick-create-wp.service';
import { ModuleDisabledStateComponent } from '../../shared/components/module-disabled-state.component';
import { WpDetailDrawerComponent } from '../../shared/components/wp-detail-drawer.component';
import { NotFoundComponent } from '../errors/not-found.component';
import { CalendarStore } from './calendar-store';

const WEEKDAY_HEADER_KEYS = [
  'ADMIN.WD_MON',
  'ADMIN.WD_TUE',
  'ADMIN.WD_WED',
  'ADMIN.WD_THU',
  'ADMIN.WD_FRI',
  'ADMIN.WD_SAT',
  'ADMIN.WD_SUN',
] as const;

@Component({
  selector: 'oh-calendar-page',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    InputTextModule,
    SelectModule,
    NotFoundComponent,
    ModuleDisabledStateComponent,
    WpDetailDrawerComponent,
  ],
  providers: [CalendarStore],
  template: `
    @if (notFound()) {
      <oh-not-found />
    } @else if (moduleDisabled()) {
      <oh-module-disabled-state [project]="project()" moduleKey="calendar" />
    } @else {
      <div class="flex h-full flex-col gap-3" data-testid="calendar-view">
        <!-- Toolbar -->
        <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-slate-200 bg-white px-4 py-3 shadow-xs">
          <div class="flex flex-wrap items-center gap-2">
            <h1 class="text-lg font-bold text-slate-900">
              @if (project(); as p) {
                {{ p.name }} — {{ 'CALENDAR.TITLE' | transloco }}
              } @else {
                {{ 'CALENDAR.TITLE' | transloco }}
              }
            </h1>

            <div class="ml-2 inline-flex rounded border border-slate-200 bg-slate-50 p-0.5">
              <button
                type="button"
                data-testid="calendar-mode-month"
                class="rounded px-2.5 py-1 text-xs font-medium cursor-pointer"
                [class.bg-[#1A67A3]]="store.viewMode() === 'month'"
                [class.text-white]="store.viewMode() === 'month'"
                [class.text-slate-700]="store.viewMode() !== 'month'"
                (click)="store.setMode('month')"
              >
                {{ 'SCHEDULING.MODE_MONTH' | transloco }}
              </button>
              <button
                type="button"
                data-testid="calendar-mode-week"
                class="rounded px-2.5 py-1 text-xs font-medium cursor-pointer"
                [class.bg-[#1A67A3]]="store.viewMode() === 'week'"
                [class.text-white]="store.viewMode() === 'week'"
                [class.text-slate-700]="store.viewMode() !== 'week'"
                (click)="store.setMode('week')"
              >
                {{ 'SCHEDULING.MODE_WEEK' | transloco }}
              </button>
            </div>

            <div class="inline-flex items-center gap-1">
              <p-button
                icon="pi pi-chevron-left"
                size="small"
                severity="secondary"
                [outlined]="true"
                data-testid="calendar-prev-btn"
                [ariaLabel]="'SCHEDULING.PREV' | transloco"
                (onClick)="store.navigatePrev()"
              />
              <p-button
                size="small"
                severity="secondary"
                [outlined]="true"
                data-testid="calendar-today-btn"
                [label]="'SCHEDULING.TODAY' | transloco"
                (onClick)="store.navigateToday()"
              />
              <p-button
                icon="pi pi-chevron-right"
                size="small"
                severity="secondary"
                [outlined]="true"
                data-testid="calendar-next-btn"
                [ariaLabel]="'SCHEDULING.NEXT' | transloco"
                (onClick)="store.navigateNext()"
              />
            </div>

            <span class="ml-1 text-sm font-semibold text-slate-700" data-testid="calendar-range-label">
              {{ store.rangeLabel() }}
            </span>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <input
              type="search"
              pInputText
              [ngModel]="store.quickSearch()"
              (ngModelChange)="store.quickSearch.set($event)"
              [placeholder]="'COMMON.SEARCH' | transloco"
              class="w-44 text-xs"
            />
            <p-select
              [options]="statusOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="store.statusFilter()"
              (ngModelChange)="onStatusFilterChange($event)"
              [showClear]="true"
              [placeholder]="'COMMON.STATUS' | transloco"
              styleClass="w-36 text-xs"
            />
            @if (store.canAddInCurrentContext()) {
              <p-button
                icon="pi pi-plus"
                size="small"
                [label]="'WP.NEW_WP' | transloco"
                (onClick)="openCreate(store.anchorDate())"
              />
            }
          </div>
        </div>

        @if (store.error()) {
          <div class="rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
            {{ store.error() }}
          </div>
        }

        <!-- 7-column Mon-Sun Grid -->
        <div class="flex-1 overflow-auto rounded-lg border border-slate-200 bg-white shadow-xs">
          <div class="grid min-w-[780px] grid-cols-7 border-b border-slate-200 bg-slate-50">
            @for (hk of weekdayKeys; track hk) {
              <div class="border-r border-slate-200 px-2.5 py-2 text-xs font-semibold text-slate-600 last:border-r-0">
                {{ hk | transloco }}
              </div>
            }
          </div>

          @for (week of store.gridRows(); track $index) {
            <div
              class="grid min-w-[780px] grid-cols-7 border-b border-slate-200 last:border-b-0"
              [class.min-h-[120px]]="store.viewMode() === 'month'"
              [class.min-h-[420px]]="store.viewMode() === 'week'"
            >
              @for (cell of week; track cell.iso) {
                <div
                  class="group relative flex flex-col gap-1 border-r border-slate-200 p-1.5 transition last:border-r-0"
                  [attr.data-testid]="'calendar-day-' + cell.iso"
                  [class.bg-slate-100]="!cell.isWorking"
                  [class.text-slate-400]="!cell.inCurrentMonth"
                  [class.ring-2]="dragOverIso() === cell.iso"
                  [class.ring-[#1A67A3]]="dragOverIso() === cell.iso"
                  (dragover)="onCellDragOver($event, cell.iso)"
                  (dragleave)="onCellDragLeave(cell.iso)"
                  (drop)="onCellDrop($event, cell.iso)"
                >
                  <div class="flex items-center justify-between gap-1">
                    <span
                      class="inline-flex h-6 min-w-[24px] items-center justify-center rounded-full px-1 text-xs font-semibold"
                      [class.bg-[#1A67A3]]="cell.isToday"
                      [class.text-white]="cell.isToday"
                      [class.text-slate-700]="!cell.isToday && cell.inCurrentMonth"
                    >
                      {{ cell.dayNumber }}
                    </span>

                    <div class="flex items-center gap-1">
                      @if (cell.holidayName) {
                        <span
                          class="max-w-[95px] truncate rounded border border-amber-200 bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-800"
                          [title]="cell.holidayName"
                        >
                          {{ cell.holidayName }}
                        </span>
                      }
                      @if (store.canAddInCurrentContext()) {
                        <button
                          type="button"
                          class="hidden h-5 w-5 items-center justify-center rounded text-slate-500 hover:bg-slate-200 hover:text-slate-800 group-hover:inline-flex cursor-pointer"
                          [title]="'CALENDAR.ADD_ON_DAY' | transloco"
                          (click)="openCreate(cell.iso)"
                        >
                          <i class="pi pi-plus text-[10px]" aria-hidden="true"></i>
                        </button>
                      }
                    </div>
                  </div>

                  <div class="flex flex-col gap-1">
                    @for (entry of entriesFor(cell.iso); track entry.wp.id) {
                      <div
                        class="flex items-center gap-1.5 rounded border border-slate-200 bg-white px-1.5 py-1 text-xs shadow-2xs transition hover:border-[#1A67A3]"
                        [attr.data-testid]="'calendar-event-' + entry.wp.id"
                        [style.border-left-width]="'3px'"
                        [style.border-left-color]="entry.wp.type_color || '#1A67A3'"
                        [attr.draggable]="store.canEditWp(entry.wp)"
                        [class.cursor-grab]="store.canEditWp(entry.wp)"
                        [class.cursor-pointer]="!store.canEditWp(entry.wp)"
                        (dragstart)="onEventDragStart($event, entry.wp)"
                        (dragend)="onDragEnd()"
                        (click)="selectedWpId.set(entry.wp.id)"
                      >
                        <span
                          class="h-2 w-2 shrink-0 rounded-full"
                          [style.background-color]="entry.wp.status_color || '#1A67A3'"
                        ></span>
                        @if (entry.continuesLeft) {
                          <span class="text-[10px] text-slate-400">←</span>
                        }
                        <span class="truncate font-medium text-slate-800">
                          #{{ entry.wp.id }} {{ entry.wp.subject }}
                        </span>
                        @if (entry.continuesRight) {
                          <span class="ml-auto text-[10px] text-slate-400">→</span>
                        }
                        @if (entry.wp.status_is_readonly) {
                          <i class="pi pi-lock ml-auto text-[10px] text-slate-400" aria-hidden="true"></i>
                        }
                      </div>
                    }
                  </div>
                </div>
              }
            </div>
          }
        </div>
      </div>

      <oh-wp-detail-drawer
        [wpId]="selectedWpId()"
        (closed)="selectedWpId.set(null)"
        (wpUpdated)="store.load()"
      />
    }
  `,
})
export class CalendarPageComponent implements OnInit {
  readonly store = inject(CalendarStore);
  private readonly route = inject(ActivatedRoute);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly metadata = inject(MetadataService);
  private readonly auth = inject(AuthStore);
  private readonly quickCreate = inject(QuickCreateWpService);
  private readonly destroyRef = inject(DestroyRef);

  readonly weekdayKeys = WEEKDAY_HEADER_KEYS;
  readonly project = signal<ProjectDto | null>(null);
  readonly notFound = signal(false);
  readonly moduleDisabled = signal(false);
  readonly selectedWpId = signal<number | null>(null);
  readonly dragOverIso = signal<string | null>(null);
  private draggingWpId: number | null = null;

  readonly statusOptions = computed(() =>
    this.metadata.statuses().map((s) => ({ label: s.name, value: s.id })),
  );

  ngOnInit(): void {
    this.route.paramMap
      .pipe(takeUntilDestroyed(this.destroyRef))
      .subscribe((params) => {
        const ident = params.get('identifier');
        void this.initForRoute(ident);
      });

    this.quickCreate.created$
      .pipe(takeUntilDestroyed(this.destroyRef))
      .subscribe(() => {
        void this.store.load();
      });
  }

  private async initForRoute(identifier: string | null): Promise<void> {
    this.notFound.set(false);
    this.moduleDisabled.set(false);
    await this.metadata.ensureLoaded();

    if (identifier) {
      const proj = await this.projectCtx.loadProject(identifier);
      if (!proj) {
        this.notFound.set(true);
        return;
      }
      this.project.set(proj);
      this.store.project.set(proj);
      if (!proj.enabled_modules.includes('calendar')) {
        this.moduleDisabled.set(true);
        return;
      }
    } else {
      this.project.set(null);
      this.store.project.set(null);
      if (this.projectCtx.projects().length === 0) {
        await this.projectCtx.loadProjects();
      }
      if (!this.auth.isAdmin()) {
        await this.projectCtx.ensurePermissionsLoaded(
          this.projectCtx.activeProjects().map((p) => p.id),
        );
      }
    }

    await this.store.load();
  }

  entriesFor(iso: string) {
    return this.store.entriesByDate().get(iso) ?? [];
  }

  onStatusFilterChange(statusId: number | null): void {
    this.store.statusFilter.set(statusId);
    void this.store.load();
  }

  openCreate(isoDate: string): void {
    this.quickCreate.open({
      projectId: this.project()?.id ?? null,
      startDate: isoDate,
      dueDate: isoDate,
      skipNavigate: true,
    });
  }

  onEventDragStart(event: DragEvent, wp: WorkPackageDto): void {
    if (!this.store.canEditWp(wp)) {
      event.preventDefault();
      return;
    }
    this.draggingWpId = wp.id;
    event.dataTransfer?.setData('text/plain', String(wp.id));
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
    }
  }

  onCellDragOver(event: DragEvent, iso: string): void {
    if (this.draggingWpId === null) {
      return;
    }
    event.preventDefault();
    this.dragOverIso.set(iso);
  }

  onCellDragLeave(iso: string): void {
    if (this.dragOverIso() === iso) {
      this.dragOverIso.set(null);
    }
  }

  onCellDrop(event: DragEvent, iso: string): void {
    event.preventDefault();
    this.dragOverIso.set(null);
    const rawId = this.draggingWpId ?? Number(event.dataTransfer?.getData('text/plain'));
    this.draggingWpId = null;
    if (!rawId || Number.isNaN(rawId)) {
      return;
    }
    void this.store.rescheduleToDate(rawId, iso);
  }

  onDragEnd(): void {
    this.draggingWpId = null;
    this.dragOverIso.set(null);
  }
}
