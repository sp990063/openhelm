import { CommonModule } from '@angular/common';
import { Component, DestroyRef, inject, OnInit, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { AuthStore } from '../../core/auth/auth.store';
import { ProjectDto, WorkPackageDto } from '../../core/models/shell.models';
import { MetadataService } from '../../core/services/metadata.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { QuickCreateWpService } from '../../core/services/quick-create-wp.service';
import { ModuleDisabledStateComponent } from '../../shared/components/module-disabled-state.component';
import { WpDetailDrawerComponent } from '../../shared/components/wp-detail-drawer.component';
import { NotFoundComponent } from '../errors/not-found.component';
import { TeamPlannerStore } from './team-planner-store';

@Component({
  selector: 'oh-team-planner-page',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    InputTextModule,
    NotFoundComponent,
    ModuleDisabledStateComponent,
    WpDetailDrawerComponent,
  ],
  providers: [TeamPlannerStore],
  template: `
    @if (notFound()) {
      <oh-not-found />
    } @else if (moduleDisabled()) {
      <oh-module-disabled-state [project]="project()" moduleKey="team_planner" />
    } @else {
      <div class="flex h-full flex-col gap-3" data-testid="team-planner-view">
        <!-- Toolbar -->
        <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-slate-200 bg-white px-4 py-3 shadow-xs">
          <div class="flex flex-wrap items-center gap-2">
            <h1 class="text-lg font-bold text-slate-900">
              @if (project(); as p) {
                {{ p.name }} — {{ 'TEAM_PLANNER.TITLE' | transloco }}
              } @else {
                {{ 'TEAM_PLANNER.TITLE' | transloco }}
              }
            </h1>

            <div class="ml-2 inline-flex rounded border border-slate-200 bg-slate-50 p-0.5">
              <button
                type="button"
                data-testid="team-planner-mode-week"
                class="rounded px-2.5 py-1 text-xs font-medium cursor-pointer"
                [class.bg-[#1A67A3]]="store.viewMode() === 'week'"
                [class.text-white]="store.viewMode() === 'week'"
                [class.text-slate-700]="store.viewMode() !== 'week'"
                (click)="store.setMode('week')"
              >
                {{ 'SCHEDULING.MODE_WEEK' | transloco }}
              </button>
              <button
                type="button"
                data-testid="team-planner-mode-month"
                class="rounded px-2.5 py-1 text-xs font-medium cursor-pointer"
                [class.bg-[#1A67A3]]="store.viewMode() === 'month'"
                [class.text-white]="store.viewMode() === 'month'"
                [class.text-slate-700]="store.viewMode() !== 'month'"
                (click)="store.setMode('month')"
              >
                {{ 'SCHEDULING.MODE_MONTH' | transloco }}
              </button>
            </div>

            <div class="inline-flex items-center gap-1">
              <p-button
                icon="pi pi-chevron-left"
                size="small"
                severity="secondary"
                [outlined]="true"
                data-testid="team-planner-prev-btn"
                [ariaLabel]="'SCHEDULING.PREV' | transloco"
                (onClick)="store.navigatePrev()"
              />
              <p-button
                size="small"
                severity="secondary"
                [outlined]="true"
                data-testid="team-planner-today-btn"
                [label]="'SCHEDULING.TODAY' | transloco"
                (onClick)="store.navigateToday()"
              />
              <p-button
                icon="pi pi-chevron-right"
                size="small"
                severity="secondary"
                [outlined]="true"
                data-testid="team-planner-next-btn"
                [ariaLabel]="'SCHEDULING.NEXT' | transloco"
                (onClick)="store.navigateNext()"
              />
            </div>

            <span class="ml-1 text-sm font-semibold text-slate-700">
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
            @if (store.assignableUsers().length > 0) {
              <div class="relative">
                <p-button
                  icon="pi pi-users"
                  size="small"
                  severity="secondary"
                  [outlined]="true"
                  [label]="'TEAM_PLANNER.FILTER_ASSIGNEES' | transloco"
                  (onClick)="assigneeMenuOpen.set(!assigneeMenuOpen())"
                />
                @if (assigneeMenuOpen()) {
                  <div class="absolute right-0 z-30 mt-1 w-56 rounded-md border border-slate-200 bg-white p-2 shadow-lg">
                    <label class="flex cursor-pointer items-center gap-2 rounded px-2 py-1 text-xs hover:bg-slate-50">
                      <input
                        type="checkbox"
                        [checked]="store.showUnassigned()"
                        (change)="store.showUnassigned.set(!store.showUnassigned())"
                      />
                      <span>{{ 'TEAM_PLANNER.UNASSIGNED' | transloco }}</span>
                    </label>
                    @for (u of store.assignableUsers(); track u.id) {
                      <label class="flex cursor-pointer items-center gap-2 rounded px-2 py-1 text-xs hover:bg-slate-50">
                        <input
                          type="checkbox"
                          [checked]="!store.hiddenAssigneeIds().has(u.id)"
                          (change)="store.toggleAssigneeVisibility(u.id)"
                        />
                        <span class="truncate">{{ u.name || u.login }}</span>
                      </label>
                    }
                  </div>
                }
              </div>
            }
          </div>
        </div>

        @if (store.error()) {
          <div class="rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
            {{ store.error() }}
          </div>
        }

        <!-- Planner Grid -->
        <div class="flex-1 overflow-auto rounded-lg border border-slate-200 bg-white shadow-xs">
          <div class="min-w-max">
            <!-- Header Row -->
            <div class="sticky top-0 z-20 flex border-b border-slate-200 bg-slate-50">
              <div class="sticky left-0 z-30 w-52 shrink-0 border-r border-slate-200 bg-slate-50 px-3 py-2 text-xs font-semibold text-slate-700">
                {{ 'TEAM_PLANNER.ASSIGNEE_LANE' | transloco }}
              </div>
              <div class="flex flex-1">
                @for (col of store.dayColumns(); track col.iso) {
                  <div
                    class="shrink-0 border-r border-slate-200 px-1.5 py-2 text-center text-[11px] font-semibold last:border-r-0"
                    [style.width.px]="colWidthPx()"
                    [class.bg-slate-100]="!col.isWorking"
                    [class.text-[#1A67A3]]="col.isToday"
                    [class.text-slate-600]="!col.isToday"
                    [title]="col.holidayName || col.iso"
                  >
                    <div>{{ col.iso.slice(5) }}</div>
                    @if (col.holidayName) {
                      <div class="truncate text-[9px] font-normal text-amber-700">
                        {{ col.holidayName }}
                      </div>
                    }
                  </div>
                }
              </div>
            </div>

            <!-- Assignee Lanes -->
            @for (lane of store.lanes(); track lane.id ?? 'unassigned') {
              <div
                class="flex border-b border-slate-200 last:border-b-0"
                [attr.data-testid]="'team-planner-row-' + (lane.id ?? 'unassigned')"
              >
                <!-- Sticky Left Assignee Label -->
                <div class="sticky left-0 z-10 flex w-52 shrink-0 items-start gap-2 border-r border-slate-200 bg-white px-3 py-2.5">
                  <div
                    class="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold"
                    [class.bg-slate-200]="lane.isUnassigned"
                    [class.text-slate-600]="lane.isUnassigned"
                    [class.bg-[#1A67A3]]="!lane.isUnassigned"
                    [class.text-white]="!lane.isUnassigned"
                  >
                    {{ lane.isUnassigned ? '?' : lane.label.slice(0, 1).toUpperCase() }}
                  </div>
                  <div class="min-w-0 flex-1">
                    <div class="truncate text-xs font-semibold text-slate-800">{{ lane.label }}</div>
                    <div class="text-[10px] text-slate-400">
                      {{ lane.items.length }} {{ 'NAV.WORK_PACKAGES' | transloco }}
                    </div>
                  </div>
                </div>

                <!-- Timeline Track Container -->
                <div
                  class="relative flex"
                  [style.min-height.px]="Math.max(58, lane.trackCount * 34 + 14)"
                >
                  <!-- Drop Cells Background -->
                  @for (col of store.dayColumns(); track col.iso) {
                    <div
                      class="group relative shrink-0 border-r border-slate-100 last:border-r-0"
                      [style.width.px]="colWidthPx()"
                      [attr.data-testid]="'team-planner-cell-' + (lane.id ?? 'unassigned') + '-' + col.iso"
                      [class.bg-slate-100]="!col.isWorking"
                      [class.ring-2]="isDropTarget(lane.id, col.iso)"
                      [class.ring-inset]="isDropTarget(lane.id, col.iso)"
                      [class.ring-[#1A67A3]]="isDropTarget(lane.id, col.iso)"
                      (dragover)="onCellDragOver($event, lane.id, col.iso)"
                      (dragleave)="onCellDragLeave(lane.id, col.iso)"
                      (drop)="onCellDrop($event, lane.id, col.iso)"
                    >
                      @if (store.canAddInCurrentContext()) {
                        <button
                          type="button"
                          class="absolute right-1 bottom-1 hidden h-4 w-4 items-center justify-center rounded bg-white/90 text-slate-500 shadow-2xs hover:text-[#1A67A3] group-hover:inline-flex cursor-pointer"
                          [title]="'CALENDAR.ADD_ON_DAY' | transloco"
                          (click)="openCreate(lane.id, col.iso)"
                        >
                          <i class="pi pi-plus text-[9px]" aria-hidden="true"></i>
                        </button>
                      }
                    </div>
                  }

                  <!-- Positioned WP Cards -->
                  @for (item of lane.items; track item.wp.id) {
                    <div
                      class="absolute z-10 flex h-7 items-center gap-1.5 rounded border border-slate-200 bg-white px-2 text-xs shadow-xs transition hover:border-[#1A67A3]"
                      [attr.data-testid]="'team-planner-card-' + item.wp.id"
                      [style.left.px]="item.startCol * colWidthPx() + 3"
                      [style.width.px]="item.spanCols * colWidthPx() - 6"
                      [style.top.px]="item.trackIndex * 34 + 6"
                      [style.border-left-width]="'3px'"
                      [style.border-left-color]="item.wp.type_color || '#1A67A3'"
                      [attr.draggable]="store.canEditWp(item.wp)"
                      [class.pointer-events-none]="draggingWpId() !== null"
                      [class.cursor-grab]="store.canEditWp(item.wp)"
                      [class.cursor-pointer]="!store.canEditWp(item.wp)"
                      (dragstart)="onCardDragStart($event, item.wp)"
                      (dragend)="onDragEnd()"
                      (click)="selectedWpId.set(item.wp.id)"
                    >
                      <span
                        class="h-2 w-2 shrink-0 rounded-full"
                        [style.background-color]="item.wp.status_color || '#1A67A3'"
                      ></span>
                      <span class="truncate font-medium text-slate-800">
                        #{{ item.wp.id }} {{ item.wp.subject }}
                      </span>
                      @if (item.wp.status_is_readonly) {
                        <i class="pi pi-lock ml-auto text-[10px] text-slate-400" aria-hidden="true"></i>
                      }
                    </div>
                  }
                </div>
              </div>
            }
          </div>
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
export class TeamPlannerPageComponent implements OnInit {
  readonly store = inject(TeamPlannerStore);
  private readonly route = inject(ActivatedRoute);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly metadata = inject(MetadataService);
  private readonly auth = inject(AuthStore);
  private readonly quickCreate = inject(QuickCreateWpService);
  private readonly destroyRef = inject(DestroyRef);

  readonly Math = Math;
  readonly project = signal<ProjectDto | null>(null);
  readonly notFound = signal(false);
  readonly moduleDisabled = signal(false);
  readonly selectedWpId = signal<number | null>(null);
  readonly assigneeMenuOpen = signal(false);
  readonly dropTarget = signal<{ laneId: number | null; iso: string } | null>(null);
  readonly draggingWpId = signal<number | null>(null);

  private readonly windowDragEndHandler = () => {
    this.onDragEnd();
  };

  colWidthPx(): number {
    return this.store.viewMode() === 'week' ? 130 : 48;
  }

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

    window.addEventListener('dragend', this.windowDragEndHandler);
    this.destroyRef.onDestroy(() => {
      window.removeEventListener('dragend', this.windowDragEndHandler);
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
      if (!proj.enabled_modules.includes('team_planner')) {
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

  openCreate(assignedToId: number | null, isoDate: string): void {
    this.quickCreate.open({
      projectId: this.project()?.id ?? null,
      startDate: isoDate,
      dueDate: isoDate,
      assignedToId,
      skipNavigate: true,
    });
  }

  isDropTarget(laneId: number | null, iso: string): boolean {
    const dt = this.dropTarget();
    return dt !== null && dt.laneId === laneId && dt.iso === iso;
  }

  onCardDragStart(event: DragEvent, wp: WorkPackageDto): void {
    if (!this.store.canEditWp(wp)) {
      event.preventDefault();
      return;
    }
    this.draggingWpId.set(wp.id);
    event.dataTransfer?.setData('text/plain', String(wp.id));
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
    }
  }

  onCellDragOver(event: DragEvent, laneId: number | null, iso: string): void {
    if (this.draggingWpId() === null && !event.dataTransfer?.types?.includes('text/plain')) {
      return;
    }
    event.preventDefault();
    this.dropTarget.set({ laneId, iso });
  }

  onCellDragLeave(laneId: number | null, iso: string): void {
    if (this.isDropTarget(laneId, iso)) {
      this.dropTarget.set(null);
    }
  }

  onCellDrop(event: DragEvent, laneId: number | null, iso: string): void {
    event.preventDefault();
    this.dropTarget.set(null);
    const rawId = this.draggingWpId() ?? Number(event.dataTransfer?.getData('text/plain'));
    this.draggingWpId.set(null);
    if (!rawId || Number.isNaN(rawId)) {
      return;
    }
    void this.store.moveTask(rawId, laneId, iso);
  }

  onDragEnd(): void {
    this.draggingWpId.set(null);
    this.dropTarget.set(null);
  }
}
