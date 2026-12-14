import { CommonModule } from '@angular/common';
import { Component, computed, Input, signal } from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';
import { BurndownPointDto, SprintBurndownDto } from '../../../core/models/backlog.models';

interface ChartCoords {
  x: number;
  y: number;
  at: string;
  value: number;
}

@Component({
  selector: 'oh-sprint-burndown-chart',
  standalone: true,
  imports: [CommonModule, TranslocoPipe],
  template: `
    <div class="rounded-lg border border-slate-200 bg-white p-4" data-testid="sprint-burndown-chart">
      @if (!data) {
        <div class="py-10 text-center text-sm text-slate-500">
          {{ 'BURNDOWN.NO_DATA' | transloco }}
        </div>
      } @else {
        <div class="mb-3 flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-4 text-xs">
            <div class="rounded bg-slate-50 px-2.5 py-1">
              <span class="text-slate-500">{{ 'BURNDOWN.INITIAL_SCOPE' | transloco }}: </span>
              <span class="font-semibold text-slate-900">{{ data.initial_value }}</span>
            </div>
            <div class="rounded bg-emerald-50 px-2.5 py-1">
              <span class="text-emerald-700">{{ 'BURNDOWN.COMPLETED_SCOPE' | transloco }}: </span>
              <span class="font-semibold text-emerald-900">{{ data.completed_value }}</span>
            </div>
            <div class="rounded bg-blue-50 px-2.5 py-1">
              <span class="text-[#1A67A3]">{{ 'BURNDOWN.REMAINING_SCOPE' | transloco }}: </span>
              <span class="font-semibold text-[#1A67A3]">{{ data.remaining_value }}</span>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-4 text-xs text-slate-600">
            <span class="inline-flex items-center gap-1.5">
              <span class="inline-block h-0.5 w-4 bg-[#1A67A3]"></span>
              {{ 'BURNDOWN.REMAINING' | transloco }}
            </span>
            <span class="inline-flex items-center gap-1.5">
              <span class="inline-block h-0.5 w-4 border-t-2 border-dashed border-slate-400"></span>
              {{ 'BURNDOWN.GUIDELINE' | transloco }}
            </span>
            @if (data.projection.length > 0) {
              <span class="inline-flex items-center gap-1.5">
                <span class="inline-block h-0.5 w-4 border-t-2 border-dashed border-amber-500"></span>
                {{ 'BURNDOWN.PROJECTION' | transloco }}
              </span>
            }
          </div>
        </div>

        <div class="relative w-full overflow-x-auto">
          <svg
            viewBox="0 0 760 260"
            class="h-64 w-full min-w-[520px] select-none"
            role="img"
            [attr.aria-label]="data.sprint_name"
          >
            <!-- Non-working day shading -->
            @for (band of nonWorkingBands(); track $index) {
              <rect
                [attr.x]="band.x"
                y="20"
                [attr.width]="band.w"
                height="195"
                fill="#f1f5f9"
              />
            }

            <!-- Horizontal gridlines & Y labels -->
            @for (tick of yTicks(); track $index) {
              <line
                x1="48"
                [attr.y1]="tick.y"
                x2="736"
                [attr.y2]="tick.y"
                stroke="#e2e8f0"
                stroke-width="1"
              />
              <text
                x="42"
                [attr.y]="tick.y + 4"
                text-anchor="end"
                font-size="10"
                fill="#64748b"
              >
                {{ tick.label }}
              </text>
            }

            <!-- Axes -->
            <line x1="48" y1="20" x2="48" y2="215" stroke="#94a3b8" stroke-width="1" />
            <line x1="48" y1="215" x2="736" y2="215" stroke="#94a3b8" stroke-width="1" />

            <!-- Guideline (ideal) -->
            @if (guidelinePointsStr()) {
              <polyline
                data-testid="burndown-series-guideline"
                fill="none"
                stroke="#94a3b8"
                stroke-width="2"
                stroke-dasharray="6 4"
                [attr.points]="guidelinePointsStr()"
              />
            }

            <!-- Projection -->
            @if (projectionPointsStr()) {
              <polyline
                data-testid="burndown-series-projection"
                fill="none"
                stroke="#d97706"
                stroke-width="2"
                stroke-dasharray="4 4"
                [attr.points]="projectionPointsStr()"
              />
            }

            <!-- Remaining (actual) -->
            @if (remainingPointsStr()) {
              <polyline
                data-testid="burndown-series-remaining"
                fill="none"
                stroke="#1A67A3"
                stroke-width="2.5"
                [attr.points]="remainingPointsStr()"
              />
            }

            <!-- Interactive markers (sampled cleanly) -->
            @for (pt of remainingMarkers(); track pt.at) {
              <circle
                [attr.cx]="pt.x"
                [attr.cy]="pt.y"
                r="4"
                fill="#1A67A3"
                stroke="#ffffff"
                stroke-width="1.5"
                class="cursor-pointer"
                (mouseenter)="hoveredPoint.set(pt)"
                (mouseleave)="hoveredPoint.set(null)"
              />
            }

            <!-- X axis date labels -->
            @for (xl of xLabels(); track $index) {
              <text
                [attr.x]="xl.x"
                y="234"
                text-anchor="middle"
                font-size="10"
                fill="#64748b"
              >
                {{ xl.label }}
              </text>
            }
          </svg>

          @if (hoveredPoint(); as hp) {
            <div class="mt-1 flex items-center justify-end gap-2 text-xs text-slate-600">
              <span>{{ formatShortDate(hp.at) }}</span>
              <span class="font-semibold text-[#1A67A3]">{{ hp.value }}</span>
            </div>
          }
        </div>
      }
    </div>
  `,
})
export class SprintBurndownChartComponent {
  private readonly _data = signal<SprintBurndownDto | null>(null);

  @Input() set data(val: SprintBurndownDto | null) {
    this._data.set(val);
    this.hoveredPoint.set(null);
  }
  get data(): SprintBurndownDto | null {
    return this._data();
  }

  readonly hoveredPoint = signal<ChartCoords | null>(null);

  private readonly padLeft = 48;
  private readonly padRight = 736;
  private readonly padTop = 20;
  private readonly padBottom = 215;

  private readonly bounds = computed(() => {
    const d = this._data();
    if (!d) {
      return { minT: 0, maxT: 1, maxV: 10 };
    }
    const minT = new Date(d.charted_from).getTime();
    const rawMaxT = new Date(d.charted_until).getTime();
    const maxT = rawMaxT > minT ? rawMaxT : minT + 86_400_000;
    const allVals = [
      d.initial_value,
      ...d.remaining.map((p) => p.value),
      ...d.guideline.map((p) => p.value),
      ...d.projection.map((p) => p.value),
    ];
    const maxV = Math.max(1, ...allVals);
    return { minT, maxT, maxV };
  });

  readonly yTicks = computed(() => {
    const { maxV } = this.bounds();
    const steps = 4;
    const out: { y: number; label: string }[] = [];
    for (let i = 0; i <= steps; i++) {
      const frac = i / steps;
      const val = Math.round(maxV * (1 - frac) * 10) / 10;
      const y = this.padTop + (this.padBottom - this.padTop) * frac;
      out.push({ y, label: String(val) });
    }
    return out;
  });

  readonly xLabels = computed(() => {
    const d = this._data();
    if (!d) {
      return [];
    }
    const { minT, maxT } = this.bounds();
    const count = 4;
    const out: { x: number; label: string }[] = [];
    for (let i = 0; i <= count; i++) {
      const frac = i / count;
      const t = minT + (maxT - minT) * frac;
      const x = this.padLeft + (this.padRight - this.padLeft) * frac;
      out.push({ x, label: new Date(t).toISOString().slice(0, 10) });
    }
    return out;
  });

  readonly nonWorkingBands = computed(() => {
    const d = this._data();
    if (!d || !d.non_working_intervals.length) {
      return [];
    }
    const { minT, maxT } = this.bounds();
    const span = maxT - minT;
    const width = this.padRight - this.padLeft;
    return d.non_working_intervals
      .map((iv) => {
        const s = Math.max(minT, new Date(iv.start + 'T00:00:00Z').getTime());
        const e = Math.min(maxT, new Date(iv.end + 'T23:59:59Z').getTime());
        if (e <= s) {
          return null;
        }
        const x = this.padLeft + ((s - minT) / span) * width;
        const w = Math.max(2, ((e - s) / span) * width);
        return { x, w };
      })
      .filter((x): x is { x: number; w: number } => x !== null);
  });

  readonly remainingCoords = computed(() => this.mapSeries(this._data()?.remaining ?? []));
  readonly guidelineCoords = computed(() => this.mapSeries(this._data()?.guideline ?? []));
  readonly projectionCoords = computed(() => this.mapSeries(this._data()?.projection ?? []));

  readonly remainingMarkers = computed(() => {
    const coords = this.remainingCoords();
    if (coords.length <= 24) {
      return coords;
    }
    const step = Math.ceil(coords.length / 24);
    return coords.filter((_, idx) => idx % step === 0 || idx === coords.length - 1);
  });

  readonly remainingPointsStr = computed(() => this.toPointsStr(this.remainingCoords()));
  readonly guidelinePointsStr = computed(() => this.toPointsStr(this.guidelineCoords()));
  readonly projectionPointsStr = computed(() => this.toPointsStr(this.projectionCoords()));

  formatShortDate(iso: string): string {
    return iso.replace('T', ' ').slice(0, 16);
  }

  private mapSeries(points: BurndownPointDto[]): ChartCoords[] {
    if (!points.length) {
      return [];
    }
    const { minT, maxT, maxV } = this.bounds();
    const spanT = maxT - minT;
    const w = this.padRight - this.padLeft;
    const h = this.padBottom - this.padTop;

    return points.map((p) => {
      const t = new Date(p.at).getTime();
      const x = this.padLeft + (Math.max(0, Math.min(1, (t - minT) / spanT)) * w);
      const y = this.padBottom - (Math.max(0, Math.min(1, p.value / maxV)) * h);
      return { x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10, at: p.at, value: p.value };
    });
  }

  private toPointsStr(coords: ChartCoords[]): string {
    return coords.map((c) => `${c.x},${c.y}`).join(' ');
  }
}
