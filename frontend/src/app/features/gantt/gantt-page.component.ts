import { CommonModule } from '@angular/common';
import { Component, DestroyRef, inject, OnInit, signal, ViewChild } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { AuthStore } from '../../core/auth/auth.store';
import { ProjectDto } from '../../core/models/shell.models';
import { MetadataService } from '../../core/services/metadata.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { QuickCreateWpService } from '../../core/services/quick-create-wp.service';
import { ModuleDisabledStateComponent } from '../../shared/components/module-disabled-state.component';
import { WpDetailDrawerComponent } from '../../shared/components/wp-detail-drawer.component';
import { NotFoundComponent } from '../errors/not-found.component';
import { BaselinePreset, GanttStore } from './gantt-store';
import { GanttTimelineComponent } from './gantt-timeline.component';
import { GANTT_ROW_HEIGHT, GanttZoomLevel } from './gantt-utils';

@Component({
  selector: 'oh-gantt-page',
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
    GanttTimelineComponent,
  ],
  providers: [GanttStore],
  template: `
    @if (notFound()) {
      <oh-not-found />
    } @else if (moduleDisabled()) {
      <oh-module-disabled-state [project]="project()" moduleKey="gantt" />
    } @else {
      <div class="flex h-full flex-col gap-3" data-testid="gantt-chart">
        <!-- Toolbar -->
        <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-slate-200 bg-white px-4 py-3 shadow-xs">
          <div class="flex flex-wrap items-center gap-2">
            <h1 class="text-lg font-bold text-slate-900">
              @if (project(); as p) {
                {{ p.name }} — {{ 'GANTT.TITLE' | transloco }}
              } @else {
                {{ 'GANTT.TITLE' | transloco }}
              }
            </h1>

            <!-- Zoom Controls -->
            <div class="ml-2 inline-flex rounded border border-slate-200 bg-slate-50 p-0.5">
              @for (z of zoomLevels; track z.value) {
                <button
                  type="button"
                  [attr.data-testid]="'gantt-zoom-' + z.value"
                  class="rounded px-2.5 py-1 text-xs font-medium cursor-pointer"
                  [class.bg-[#1A67A3]]="store.zoom() === z.value"
                  [class.text-white]="store.zoom() === z.value"
                  [class.text-slate-700]="store.zoom() !== z.value"
                  (click)="store.zoom.set(z.value)"
                >
                  {{ z.labelKey | transloco }}
                </button>
              }
            </div>

            <p-button
              size="small"
              severity="secondary"
              [outlined]="true"
              data-testid="gantt-today-btn"
              [label]="'SCHEDULING.TODAY' | transloco"
              (onClick)="timeline?.scrollToToday()"
            />
            <p-button
              size="small"
              severity="secondary"
              [outlined]="true"
              data-testid="gantt-fit-btn"
              [label]="'SCHEDULING.FIT' | transloco"
              (onClick)="fitTimeline()"
            />
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <input
              type="search"
              pInputText
              [ngModel]="store.quickSearch()"
              (ngModelChange)="store.quickSearch.set($event)"
              [placeholder]="'COMMON.SEARCH' | transloco"
              class="w-40 text-xs"
            />

            <!-- Free Baseline Toggle & Controls -->
            <button
              type="button"
              data-testid="gantt-baseline-toggle"
              class="inline-flex items-center gap-1.5 rounded border px-2.5 py-1.5 text-xs font-medium transition cursor-pointer"
              [class.border-[#1A67A3]]="store.baselineEnabled()"
              [class.bg-blue-50]="store.baselineEnabled()"
              [class.text-[#1A67A3]]="store.baselineEnabled()"
              [class.border-slate-300]="!store.baselineEnabled()"
              [class.bg-white]="!store.baselineEnabled()"
              [class.text-slate-700]="!store.baselineEnabled()"
              (click)="store.toggleBaseline()"
            >
              <i class="pi pi-history text-xs" aria-hidden="true"></i>
              <span>{{ 'GANTT.BASELINE_TOGGLE' | transloco }}</span>
            </button>

            @if (store.baselineEnabled()) {
              <select
                data-testid="gantt-baseline-preset"
                [ngModel]="store.baselinePreset()"
                (ngModelChange)="onPresetChange($event)"
                class="rounded border border-slate-300 bg-white px-2 py-1.5 text-xs text-slate-700"
              >
                <option value="oneDayAgo">{{ 'GANTT.BASELINE_YESTERDAY' | transloco }}</option>
                <option value="oneWeekAgo">{{ 'SCHEDULING.ONE_WEEK_AGO' | transloco }}</option>
                <option value="oneMonthAgo">{{ 'SCHEDULING.ONE_MONTH_AGO' | transloco }}</option>
                <option value="custom">{{ 'GANTT.BASELINE_CUSTOM' | transloco }}</option>
              </select>

              @if (store.baselinePreset() === 'custom') {
                <input
                  type="datetime-local"
                  data-testid="gantt-baseline-datetime"
                  [ngModel]="store.baselineCustomLocal()"
                  (ngModelChange)="store.applyCustomBaseline($event)"
                  class="rounded border border-slate-300 bg-white px-2 py-1 text-xs text-slate-700"
                />
              }
            }

            <p-button
              icon="pi pi-file-pdf"
              size="small"
              severity="secondary"
              [outlined]="true"
              data-testid="gantt-export-pdf-btn"
              [label]="'COMMON.EXPORT_PDF' | transloco"
              [loading]="store.exportingPdf()"
              [disabled]="store.exportingPdf()"
              (onClick)="store.exportPdf()"
            />

            @if (store.canAddInCurrentContext()) {
              <p-button
                icon="pi pi-plus"
                size="small"
                [label]="'WP.NEW_WP' | transloco"
                (onClick)="openCreate()"
              />
            }
          </div>
        </div>

        @if (store.error()) {
          <div class="rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
            {{ store.error() }}
          </div>
        }

        <!-- Split Gantt Container: Single vertical scroll container -->
        <div class="flex-1 overflow-y-auto overflow-x-hidden rounded-lg border border-slate-200 bg-white shadow-xs">
          @if (store.rows().length === 0 && !store.loading()) {
            <div class="py-12 text-center text-sm text-slate-500">
              {{ 'GANTT.EMPTY' | transloco }}
            </div>
          } @else {
            <div class="flex min-h-full items-stretch">
              <!-- Sticky Left Hierarchy Table Pane -->
              <div class="sticky left-0 z-30 w-[440px] shrink-0 border-r border-slate-200 bg-white lg:w-[490px]">
                <!-- Left Header (56px height matching right 2-tier header) -->
                <div class="sticky top-0 z-30 flex h-14 items-center border-b border-slate-200 bg-slate-50 px-2 text-[11px] font-semibold text-slate-600">
                  <div class="w-14 shrink-0 px-1">ID</div>
                  <div class="min-w-0 flex-1 px-1">{{ 'WP.SUBJECT' | transloco }}</div>
                  <div class="w-20 shrink-0 px-1 text-center">{{ 'WP.START_DATE' | transloco }}</div>
                  <div class="w-20 shrink-0 px-1 text-center">{{ 'WP.DUE_DATE' | transloco }}</div>
                  <div class="w-12 shrink-0 px-1 text-center">{{ 'SCHEDULING.DURATION_SHORT' | transloco }}</div>
                  <div class="w-16 shrink-0 px-1 text-center">{{ 'SCHEDULING.AUTO' | transloco }}</div>
                  @if (store.baselineEnabled()) {
                    <div class="w-16 shrink-0 px-1 text-center">{{ 'GANTT.BASELINE_DELTA' | transloco }}</div>
                  }
                </div>

                <!-- Left Rows (exact 44px height) -->
                @for (row of store.rows(); track row.wp.id) {
                  <div
                    class="flex items-center border-b border-slate-100 px-2 text-xs hover:bg-slate-50"
                    [style.height.px]="rowHeight"
                  >
                    <div class="w-14 shrink-0 px-1 font-mono text-[11px] text-slate-500">
                      #{{ row.wp.id }}
                    </div>

                    <div
                      class="flex min-w-0 flex-1 items-center gap-1 px-1"
                      [style.padding-left.px]="row.depth * 14"
                    >
                      @if (row.hasChildren) {
                        <button
                          type="button"
                          [attr.data-testid]="'gantt-collapse-toggle-' + row.wp.id"
                          class="flex h-4 w-4 shrink-0 items-center justify-center rounded text-slate-500 hover:bg-slate-200 cursor-pointer"
                          (click)="store.toggleCollapse(row.wp.id)"
                        >
                          <i
                            class="pi text-[10px]"
                            [class.pi-chevron-down]="row.expanded"
                            [class.pi-chevron-right]="!row.expanded"
                            aria-hidden="true"
                          ></i>
                        </button>
                      } @else {
                        <span class="w-4 shrink-0"></span>
                      }
                      <span
                        class="h-2 w-2 shrink-0 rounded-full"
                        [style.background-color]="row.wp.type_color || '#1A67A3'"
                      ></span>
                      <button
                        type="button"
                        class="truncate text-left font-medium text-slate-800 hover:text-[#1A67A3] cursor-pointer"
                        (click)="selectedWpId.set(row.wp.id)"
                      >
                        {{ row.wp.subject }}
                      </button>
                    </div>

                    <div class="w-20 shrink-0 px-1 text-center font-mono text-[11px] text-slate-600">
                      {{ row.wp.start_date || '—' }}
                    </div>
                    <div class="w-20 shrink-0 px-1 text-center font-mono text-[11px] text-slate-600">
                      {{ row.wp.due_date || '—' }}
                    </div>
                    <div class="w-12 shrink-0 px-1 text-center font-mono text-[11px] text-slate-600">
                      {{ row.wp.duration ?? '—' }}
                    </div>

                    <div class="w-16 shrink-0 px-1 text-center">
                      <button
                        type="button"
                        [attr.data-testid]="'gantt-auto-toggle-' + row.wp.id"
                        [disabled]="!store.canEditWp(row.wp)"
                        class="rounded border px-1.5 py-0.5 text-[10px] font-semibold cursor-pointer disabled:opacity-50"
                        [class.border-[#1A67A3]]="!row.wp.schedule_manually"
                        [class.bg-blue-50]="!row.wp.schedule_manually"
                        [class.text-[#1A67A3]]="!row.wp.schedule_manually"
                        [class.border-slate-300]="row.wp.schedule_manually"
                        [class.bg-slate-50]="row.wp.schedule_manually"
                        [class.text-slate-600]="row.wp.schedule_manually"
                        (click)="store.toggleScheduleManually(row.wp)"
                      >
                        {{ (row.wp.schedule_manually ? 'SCHEDULING.MANUAL' : 'SCHEDULING.AUTO') | transloco }}
                      </button>
                    </div>

                    @if (store.baselineEnabled()) {
                      <div class="w-16 shrink-0 px-1 text-center">
                        @if (row.delta; as d) {
                          <span
                            class="inline-block rounded px-1.5 py-0.5 text-[10px] font-semibold"
                            [class.bg-red-100]="d.severity === 'danger'"
                            [class.text-red-700]="d.severity === 'danger'"
                            [class.bg-emerald-100]="d.severity === 'success'"
                            [class.text-emerald-700]="d.severity === 'success'"
                            [class.bg-blue-100]="d.severity === 'info'"
                            [class.text-blue-700]="d.severity === 'info'"
                            [class.bg-slate-100]="d.severity === 'secondary'"
                            [class.text-slate-600]="d.severity === 'secondary'"
                          >
                            @if (d.isNew) {
                              {{ 'GANTT.BASELINE_NEW' | transloco }}
                            } @else {
                              {{ d.label }}
                            }
                          </span>
                        }
                      </div>
                    }
                  </div>
                }
              </div>

              <!-- Right Interactive Timeline Pane -->
              <oh-gantt-timeline
                #timeline
                [rows]="store.rows()"
                [edges]="store.dependencyEdges()"
                [bounds]="store.bounds()"
                [zoom]="store.zoom()"
                [pxPerDay]="store.pxPerDay()"
                [baselineEnabled]="store.baselineEnabled()"
                [canEditFn]="canEditBound"
                (barDatesChanged)="store.updateBarDates($event.wpId, $event.startDate, $event.dueDate)"
                (selectWp)="selectedWpId.set($event)"
              />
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
export class GanttPageComponent implements OnInit {
  readonly store = inject(GanttStore);
  private readonly route = inject(ActivatedRoute);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly metadata = inject(MetadataService);
  private readonly auth = inject(AuthStore);
  private readonly quickCreate = inject(QuickCreateWpService);
  private readonly destroyRef = inject(DestroyRef);

  @ViewChild('timeline') timeline?: GanttTimelineComponent;

  readonly rowHeight = GANTT_ROW_HEIGHT;
  readonly project = signal<ProjectDto | null>(null);
  readonly notFound = signal(false);
  readonly moduleDisabled = signal(false);
  readonly selectedWpId = signal<number | null>(null);

  readonly zoomLevels: ReadonlyArray<{ value: GanttZoomLevel; labelKey: string }> = [
    { value: 'day', labelKey: 'SCHEDULING.MODE_DAY' },
    { value: 'week', labelKey: 'SCHEDULING.MODE_WEEK' },
    { value: 'month', labelKey: 'SCHEDULING.MODE_MONTH' },
    { value: 'quarter', labelKey: 'SCHEDULING.MODE_QUARTER' },
  ];

  readonly canEditBound = (wp: Parameters<GanttStore['canEditWp']>[0]) => this.store.canEditWp(wp);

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
      if (!proj.enabled_modules.includes('gantt')) {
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

  fitTimeline(): void {
    const days = this.store.bounds().totalDays;
    if (days > 180) {
      this.store.zoom.set('quarter');
    } else if (days > 75) {
      this.store.zoom.set('month');
    } else if (days > 35) {
      this.store.zoom.set('week');
    } else {
      this.store.zoom.set('day');
    }
  }

  onPresetChange(preset: BaselinePreset): void {
    this.store.setBaselinePreset(preset);
  }

  openCreate(): void {
    this.quickCreate.open({
      projectId: this.project()?.id ?? null,
      skipNavigate: true,
    });
  }
}
