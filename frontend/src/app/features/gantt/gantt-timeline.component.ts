import { CommonModule } from '@angular/common';
import {
  Component,
  computed,
  ElementRef,
  EventEmitter,
  inject,
  input,
  OnDestroy,
  Output,
  signal,
  ViewChild,
} from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';
import { WorkPackageDto } from '../../core/models/shell.models';
import { WorkingDaysService } from '../../core/services/working-days.service';
import {
  addCalendarDays,
  diffCalendarDays,
  shiftDateRangePreservingDuration,
  snapForwardWorkingDay,
  todayIsoDate,
} from '../../shared/scheduling/date-utils';
import { GanttRow } from './gantt-store';
import {
  buildOrthogonalArrowPath,
  buildTimelineHeaderTiers,
  computeBarGeometry,
  GANTT_ROW_HEIGHT,
  GanttZoomLevel,
  NormalizedDependencyEdge,
  TimelineBounds,
} from './gantt-utils';

export type BarDragMode = 'move' | 'resize-start' | 'resize-end';

export interface DragPreviewState {
  wpId: number;
  mode: BarDragMode;
  deltaDays: number;
  previewStart: string;
  previewDue: string;
}

@Component({
  selector: 'oh-gantt-timeline',
  standalone: true,
  imports: [CommonModule, TranslocoPipe],
  template: `
    <div
      #scrollHost
      class="relative flex-1 overflow-x-auto bg-white select-none"
    >
      <div class="relative" [style.width.px]="totalWidthPx()">
        <!-- 2-Tier Sticky Timeline Header (matches left header height 56px) -->
        <div class="sticky top-0 z-20 h-14 border-b border-slate-200 bg-slate-50">
          <div class="relative h-7 border-b border-slate-200">
            @for (cell of headerTiers().topTier; track cell.key) {
              <div
                class="absolute top-0 flex h-full items-center border-r border-slate-200 px-2 text-[11px] font-semibold text-slate-700"
                [style.left.px]="cell.leftPx"
                [style.width.px]="cell.widthPx"
              >
                <span class="truncate">{{ cell.label }}</span>
              </div>
            }
          </div>
          <div class="relative h-7">
            @for (cell of headerTiers().bottomTier; track cell.key) {
              <div
                class="absolute top-0 flex h-full items-center justify-center border-r border-slate-200 text-[10px] font-medium text-slate-500"
                [style.left.px]="cell.leftPx"
                [style.width.px]="cell.widthPx"
              >
                <span class="truncate">{{ cell.label }}</span>
              </div>
            }
          </div>
        </div>

        <!-- Timeline Body Canvas -->
        <div
          class="relative"
          [style.height.px]="Math.max(rows().length * rowHeight, 180)"
        >
          <!-- Non-Working Day Shading Underlay -->
          @for (band of nonWorkingBands(); track band.iso) {
            <div
              class="pointer-events-none absolute top-0 bottom-0 bg-slate-100/90"
              [style.left.px]="band.leftPx"
              [style.width.px]="band.widthPx"
              [title]="band.holidayName || ('SCHEDULING.NON_WORKING_DAY' | transloco)"
            ></div>
          }

          <!-- Holiday Marker Pins for zoomed-out modes -->
          @if (zoom() === 'month' || zoom() === 'quarter') {
            @for (hol of holidayMarkers(); track hol.iso) {
              <div
                class="pointer-events-none absolute top-0 bottom-0 w-px bg-amber-300"
                [style.left.px]="hol.leftPx"
                [title]="hol.name"
              ></div>
            }
          }

          <!-- Today Vertical Line -->
          @if (todayLeftPx() !== null) {
            <div
              class="pointer-events-none absolute top-0 bottom-0 z-10 border-l-2 border-red-500"
              [style.left.px]="todayLeftPx()"
            ></div>
          }

          <!-- Row Gridlines -->
          @for (row of rows(); track row.wp.id; let idx = $index) {
            <div
              class="absolute right-0 left-0 border-b border-slate-100"
              [style.top.px]="idx * rowHeight"
              [style.height.px]="rowHeight"
            ></div>
          }

          <!-- SVG Dependency Arrows -->
          <svg
            data-testid="gantt-svg-relations"
            class="pointer-events-none absolute top-0 left-0 z-10"
            [attr.width]="totalWidthPx()"
            [attr.height]="Math.max(rows().length * rowHeight, 180)"
          >
            <defs>
              <marker
                id="oh-gantt-arrow"
                viewBox="0 0 10 10"
                refX="8"
                refY="5"
                markerWidth="6"
                markerHeight="6"
                orient="auto-start-reverse"
              >
                <path d="M 0 1 L 10 5 L 0 9 z" fill="#1A67A3" />
              </marker>
              <marker
                id="oh-gantt-arrow-violated"
                viewBox="0 0 10 10"
                refX="8"
                refY="5"
                markerWidth="6"
                markerHeight="6"
                orient="auto-start-reverse"
              >
                <path d="M 0 1 L 10 5 L 0 9 z" fill="#DC2626" />
              </marker>
            </defs>
            @for (arrow of svgArrows(); track arrow.id) {
              <path
                [attr.d]="arrow.d"
                fill="none"
                [attr.stroke]="arrow.violated ? '#DC2626' : '#1A67A3'"
                stroke-width="1.5"
                [attr.marker-end]="arrow.violated ? 'url(#oh-gantt-arrow-violated)' : 'url(#oh-gantt-arrow)'"
              >
                <title>#{{ arrow.predId }} → #{{ arrow.succId }} ({{ arrow.lag }}d)</title>
              </path>
            }
          </svg>

          <!-- WP Bars, Milestones & Baseline Ghost Bars -->
          @for (row of rows(); track row.wp.id; let idx = $index) {
            @if (baselineEnabled() && row.baseline && row.baseline.existed) {
              @if (barGeometryFor(row.baseline.start_date, row.baseline.due_date); as bGeom) {
                <div
                  class="pointer-events-none absolute z-10 h-2.5 rounded-xs border border-slate-400/70 bg-slate-300/80"
                  [attr.data-testid]="'gantt-baseline-bar-' + row.wp.id"
                  [style.left.px]="bGeom.leftPx"
                  [style.width.px]="bGeom.widthPx"
                  [style.top.px]="idx * rowHeight + 28"
                  [title]="(row.baseline.start_date || '') + ' → ' + (row.baseline.due_date || '')"
                ></div>
              }
            }

            @if (effectiveGeom(row); as geom) {
              @if (row.isMilestone) {
                <!-- Milestone Diamond -->
                <div
                  class="absolute z-20 flex items-center"
                  [attr.data-testid]="'gantt-bar-' + row.wp.id"
                  [style.left.px]="geom.leftPx + pxPerDay() / 2 - 9"
                  [style.top.px]="idx * rowHeight + (baselineEnabled() ? 6 : 13)"
                  [class.cursor-grab]="canDragRow(row)"
                  [class.cursor-pointer]="!canDragRow(row)"
                  (pointerdown)="onBarPointerDown($event, row, 'move')"
                  (click)="onBarClick(row.wp)"
                >
                  <div
                    class="h-4 w-4 rotate-45 border border-white shadow-xs"
                    [style.background-color]="row.wp.type_color || '#8E44AD'"
                  ></div>
                  <span class="ml-2 whitespace-nowrap text-[11px] font-medium text-slate-700">
                    #{{ row.wp.id }} {{ row.wp.subject }}
                  </span>
                </div>
              } @else if (row.hasChildren && !row.wp.schedule_manually) {
                <!-- Auto Parent Summary Bracket Bar -->
                <div
                  class="absolute z-20 flex h-3.5 cursor-pointer items-center rounded-t-sm bg-slate-800 px-1.5 text-[10px] font-semibold text-white shadow-2xs"
                  [attr.data-testid]="'gantt-bar-' + row.wp.id"
                  [style.left.px]="geom.leftPx"
                  [style.width.px]="geom.widthPx"
                  [style.top.px]="idx * rowHeight + (baselineEnabled() ? 6 : 15)"
                  [title]="'GANTT.AUTO_PARENT_HINT' | transloco"
                  (click)="selectWp.emit(row.wp.id)"
                >
                  <span class="truncate">#{{ row.wp.id }} {{ row.wp.subject }}</span>
                </div>
              } @else {
                <!-- Standard Interactive Task Bar -->
                <div
                  class="group absolute z-20 flex items-center overflow-hidden rounded text-xs text-white shadow-xs transition-shadow hover:ring-2 hover:ring-slate-900/20"
                  [attr.data-testid]="'gantt-bar-' + row.wp.id"
                  [style.left.px]="geom.leftPx"
                  [style.width.px]="geom.widthPx"
                  [style.top.px]="idx * rowHeight + (baselineEnabled() ? 4 : 10)"
                  [style.height.px]="baselineEnabled() ? 20 : 24"
                  [style.background-color]="row.wp.type_color || '#1A67A3'"
                  [class.cursor-grab]="canDragRow(row)"
                  [class.cursor-pointer]="!canDragRow(row)"
                  (pointerdown)="onBarPointerDown($event, row, 'move')"
                  (click)="onBarClick(row.wp)"
                >
                  <!-- Progress fill -->
                  @if (row.wp.done_ratio > 0) {
                    <div
                      class="pointer-events-none absolute top-0 bottom-0 left-0 bg-black/20"
                      [style.width.%]="row.wp.done_ratio"
                    ></div>
                  }

                  @if (canDragRow(row)) {
                    <div
                      class="z-10 h-full w-1.5 shrink-0 cursor-ew-resize hover:bg-white/40"
                      (pointerdown)="onBarPointerDown($event, row, 'resize-start')"
                    ></div>
                  }

                  <span class="relative z-10 flex-1 truncate px-1.5 text-[11px] font-medium">
                    #{{ row.wp.id }} {{ row.wp.subject }}
                  </span>

                  @if (canDragRow(row)) {
                    <div
                      class="z-10 h-full w-1.5 shrink-0 cursor-ew-resize hover:bg-white/40"
                      (pointerdown)="onBarPointerDown($event, row, 'resize-end')"
                    ></div>
                  }
                </div>
              }
            }
          }

          <!-- Floating Drag Preview Tooltip -->
          @if (dragPreview(); as dp) {
            <div class="pointer-events-none fixed right-6 bottom-6 z-50 rounded bg-slate-900 px-3 py-1.5 text-xs font-medium text-white shadow-lg">
              #{{ dp.wpId }}: {{ dp.previewStart }} → {{ dp.previewDue }}
            </div>
          }
        </div>
      </div>
    </div>
  `,
})
export class GanttTimelineComponent implements OnDestroy {
  private readonly workingDays = inject(WorkingDaysService);

  @ViewChild('scrollHost') scrollHost?: ElementRef<HTMLElement>;

  readonly rows = input.required<GanttRow[]>();
  readonly edges = input.required<NormalizedDependencyEdge[]>();
  readonly bounds = input.required<TimelineBounds>();
  readonly zoom = input.required<GanttZoomLevel>();
  readonly pxPerDay = input.required<number>();
  readonly baselineEnabled = input(false);
  readonly canEditFn = input<(wp: WorkPackageDto) => boolean>(() => false);

  @Output() barDatesChanged = new EventEmitter<{
    wpId: number;
    startDate: string | null;
    dueDate: string | null;
  }>();
  @Output() selectWp = new EventEmitter<number>();

  readonly Math = Math;
  readonly rowHeight = GANTT_ROW_HEIGHT;
  readonly dragPreview = signal<DragPreviewState | null>(null);

  private activeDrag: {
    wp: WorkPackageDto;
    mode: BarDragMode;
    startX: number;
    origStart: string;
    origDue: string;
    isMilestone: boolean;
    moved: boolean;
  } | null = null;
  private suppressClickOnce = false;

  private readonly onWindowPointerMove = (ev: PointerEvent) => {
    if (!this.activeDrag) {
      return;
    }
    const dx = ev.clientX - this.activeDrag.startX;
    if (Math.abs(dx) > 3) {
      this.activeDrag.moved = true;
    }
    const deltaDays = Math.round(dx / this.pxPerDay());
    const { origStart, origDue, mode, wp, isMilestone } = this.activeDrag;

    let previewStart = origStart;
    let previewDue = origDue;
    if (deltaDays !== 0) {
      if (mode === 'move' || isMilestone) {
        const targetStart = addCalendarDays(origStart, deltaDays);
        if (isMilestone) {
          const snapped = snapForwardWorkingDay(
            targetStart,
            this.workingDays.workingDaySet(),
            this.workingDays.holidayDateSet(),
            wp.ignore_non_working_days,
          );
          previewStart = snapped;
          previewDue = snapped;
        } else if (!wp.ignore_non_working_days) {
          const shifted = shiftDateRangePreservingDuration(
            origStart,
            origDue,
            targetStart,
            this.workingDays.workingDaySet(),
            this.workingDays.holidayDateSet(),
            false,
          );
          previewStart = shifted.start_date ?? targetStart;
          previewDue = shifted.due_date ?? targetStart;
        } else {
          previewStart = targetStart;
          previewDue = addCalendarDays(origDue, deltaDays);
        }
      } else if (mode === 'resize-start') {
        const candidate = addCalendarDays(origStart, deltaDays);
        previewStart = candidate <= origDue ? candidate : origDue;
      } else if (mode === 'resize-end') {
        const candidate = addCalendarDays(origDue, deltaDays);
        previewDue = candidate >= origStart ? candidate : origStart;
      }
    }

    this.dragPreview.set({
      wpId: wp.id,
      mode,
      deltaDays,
      previewStart,
      previewDue,
    });
  };

  private readonly onWindowPointerUp = () => {
    window.removeEventListener('pointermove', this.onWindowPointerMove);
    window.removeEventListener('pointerup', this.onWindowPointerUp);
    const drag = this.activeDrag;
    const preview = this.dragPreview();
    this.activeDrag = null;
    this.dragPreview.set(null);

    if (!drag || !preview) {
      return;
    }
    if (drag.moved) {
      this.suppressClickOnce = true;
      setTimeout(() => {
        this.suppressClickOnce = false;
      }, 0);
    }
    if (preview.previewStart !== drag.origStart || preview.previewDue !== drag.origDue) {
      this.barDatesChanged.emit({
        wpId: drag.wp.id,
        startDate: preview.previewStart,
        dueDate: preview.previewDue,
      });
    }
  };

  ngOnDestroy(): void {
    window.removeEventListener('pointermove', this.onWindowPointerMove);
    window.removeEventListener('pointerup', this.onWindowPointerUp);
  }

  totalWidthPx(): number {
    return Math.max(600, this.bounds().totalDays * this.pxPerDay());
  }

  headerTiers() {
    const b = this.bounds();
    return buildTimelineHeaderTiers(b.startIso, b.totalDays, this.zoom(), this.pxPerDay());
  }

  nonWorkingBands(): Array<{ iso: string; leftPx: number; widthPx: number; holidayName: string | null }> {
    const zoom = this.zoom();
    if (zoom === 'month' || zoom === 'quarter') {
      return [];
    }
    const b = this.bounds();
    const pxPerDay = this.pxPerDay();
    const out: Array<{ iso: string; leftPx: number; widthPx: number; holidayName: string | null }> = [];
    for (let i = 0; i < b.totalDays; i++) {
      const iso = addCalendarDays(b.startIso, i);
      if (!this.workingDays.isWorkingDate(iso)) {
        out.push({
          iso,
          leftPx: i * pxPerDay,
          widthPx: pxPerDay,
          holidayName: this.workingDays.holidayName(iso),
        });
      }
    }
    return out;
  }

  holidayMarkers(): Array<{ iso: string; leftPx: number; name: string }> {
    const b = this.bounds();
    const pxPerDay = this.pxPerDay();
    const out: Array<{ iso: string; leftPx: number; name: string }> = [];
    for (const hol of this.workingDays.nonWorkingDays()) {
      const offset = diffCalendarDays(b.startIso, hol.date);
      if (offset >= 0 && offset < b.totalDays) {
        out.push({
          iso: hol.date,
          leftPx: offset * pxPerDay,
          name: hol.name,
        });
      }
    }
    return out;
  }

  todayLeftPx(): number | null {
    const b = this.bounds();
    const offset = diffCalendarDays(b.startIso, todayIsoDate());
    if (offset < 0 || offset > b.totalDays) {
      return null;
    }
    return offset * this.pxPerDay();
  }

  barGeometryFor(startIso: string | null, dueIso: string | null) {
    return computeBarGeometry(startIso, dueIso, this.bounds().startIso, this.pxPerDay());
  }

  effectiveGeom(row: GanttRow) {
    const b = this.bounds();
    const pxPerDay = this.pxPerDay();
    const dp = this.dragPreview();
    if (dp && dp.wpId === row.wp.id) {
      return computeBarGeometry(dp.previewStart, dp.previewDue, b.startIso, pxPerDay);
    }
    return computeBarGeometry(row.wp.start_date, row.wp.due_date, b.startIso, pxPerDay);
  }

  readonly svgArrows = computed(() => {
    const edges = this.edges();
    const rows = this.rows();
    const bl = this.baselineEnabled();
    const arrows: Array<{ id: number; predId: number; succId: number; lag: number; d: string; violated: boolean }> = [];
    for (const e of edges) {
      const predRow = rows[e.predIdx];
      const succRow = rows[e.succIdx];
      if (!predRow || !succRow) {
        continue;
      }
      const pGeom = this.effectiveGeom(predRow);
      const sGeom = this.effectiveGeom(succRow);
      if (!pGeom || !sGeom) {
        continue;
      }
      const x1 = pGeom.leftPx + pGeom.widthPx;
      const y1 = e.predIdx * this.rowHeight + (bl ? 14 : 22);
      const x2 = sGeom.leftPx;
      const y2 = e.succIdx * this.rowHeight + (bl ? 14 : 22);
      arrows.push({
        id: e.id,
        predId: e.predId,
        succId: e.succId,
        lag: e.lag,
        d: buildOrthogonalArrowPath(x1, y1, x2, y2),
        violated: e.violated,
      });
    }
    return arrows;
  });

  canDragRow(row: GanttRow): boolean {
    if (row.hasChildren && !row.wp.schedule_manually) {
      return false;
    }
    return this.canEditFn()(row.wp);
  }

  onBarPointerDown(event: PointerEvent, row: GanttRow, mode: BarDragMode): void {
    event.stopPropagation();
    if (!this.canDragRow(row)) {
      return;
    }
    const origStart = row.wp.start_date ?? row.wp.due_date;
    const origDue = row.wp.due_date ?? row.wp.start_date;
    if (!origStart || !origDue) {
      return;
    }
    this.activeDrag = {
      wp: row.wp,
      mode,
      startX: event.clientX,
      origStart,
      origDue,
      isMilestone: row.isMilestone,
      moved: false,
    };
    window.addEventListener('pointermove', this.onWindowPointerMove);
    window.addEventListener('pointerup', this.onWindowPointerUp);
  }

  onBarClick(wp: WorkPackageDto): void {
    if (this.suppressClickOnce) {
      return;
    }
    this.selectWp.emit(wp.id);
  }

  scrollToToday(): void {
    const host = this.scrollHost?.nativeElement;
    const todayPx = this.todayLeftPx();
    if (host && todayPx !== null) {
      host.scrollLeft = Math.max(0, todayPx - host.clientWidth / 3);
    }
  }
}
