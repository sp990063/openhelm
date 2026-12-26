import { CdkDragDrop, DragDropModule } from '@angular/cdk/drag-drop';
import { CommonModule } from '@angular/common';
import {
  Component,
  computed,
  ContentChild,
  inject,
  input,
  output,
  signal,
  TemplateRef,
} from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { DashboardWidgetDto } from '../../../core/models/shell.models';
import { DashboardWidgetDefinition } from './dashboard-grid.models';
import {
  addWidgetToGrid,
  normalizeGridWidgets,
  removeWidget,
  reorderWidgets,
  resizeWidget,
} from './dashboard-grid.util';

export interface DashboardGridSaveEvent {
  widgets: DashboardWidgetDto[];
  row_count: number;
  column_count: number;
}

@Component({
  selector: 'oh-dashboard-grid',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    DragDropModule,
    TranslocoPipe,
    ButtonModule,
    DialogModule,
    SelectModule,
    InputTextModule,
    TextareaModule,
  ],
  template: `
    <div class="space-y-4">
      @if (canEdit()) {
        <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-4 py-2.5">
          <div class="flex items-center gap-2">
            <button
              type="button"
              pButton
              size="small"
              [severity]="editMode() ? 'success' : 'secondary'"
              data-testid="dashboard-customize-btn"
              (click)="editMode.set(!editMode())"
            >
              <i [class]="(editMode() ? 'pi pi-check' : 'pi pi-sliders-h') + ' mr-1 text-xs'" aria-hidden="true"></i>
              <span>{{ (editMode() ? 'DASHBOARD.DONE_CUSTOMIZING' : 'DASHBOARD.CUSTOMIZE') | transloco }}</span>
            </button>
            @if (editMode()) {
              <p-select
                [options]="catalogOptions()"
                optionLabel="label"
                optionValue="value"
                [ngModel]="selectedNewWidget()"
                (ngModelChange)="selectedNewWidget.set($event)"
                [placeholder]="'DASHBOARD.ADD_WIDGET' | transloco"
                styleClass="w-56"
              />
              <p-button
                size="small"
                icon="pi pi-plus"
                [label]="'DASHBOARD.ADD_WIDGET' | transloco"
                [disabled]="!selectedNewWidget()"
                data-testid="dashboard-add-widget-btn"
                (onClick)="onAddWidget()"
              />
            }
          </div>
          @if (editMode()) {
            <p-button
              size="small"
              severity="secondary"
              [text]="true"
              [label]="'DASHBOARD.RESET_DEFAULT' | transloco"
              data-testid="dashboard-reset-btn"
              (onClick)="resetRequested.emit()"
            />
          }
        </div>
      }

      <div
        cdkDropList
        [cdkDropListDisabled]="!editMode()"
        (cdkDropListDropped)="onDrop($event)"
        class="grid grid-cols-1 gap-5 md:grid"
        [style.gridTemplateColumns]="'repeat(' + columnCount() + ', minmax(0, 1fr))'"
        data-testid="dashboard-grid"
      >
        @for (w of normalizedWidgets(); track w.id; let idx = $index) {
          <section
            cdkDrag
            [cdkDragDisabled]="!editMode()"
            [attr.data-widget-identifier]="w.identifier"
            [attr.data-widget-id]="w.id"
            [style.gridColumn]="(w.start_column ?? 1) + ' / ' + (w.end_column ?? 3)"
            [style.gridRow]="(w.start_row ?? 1) + ' / ' + (w.end_row ?? 3)"
            class="flex flex-col rounded-lg border border-slate-200 bg-white p-5 shadow-xs"
            [class.border-dashed]="editMode()"
            [class.border-sky-400]="editMode()"
          >
            @if (editMode()) {
              <div class="mb-3 flex flex-wrap items-center justify-between gap-1 border-b border-slate-100 pb-2 text-[11px] text-slate-600">
                <span cdkDragHandle class="inline-flex cursor-move items-center gap-1 font-semibold text-slate-700">
                  <i class="pi pi-bars text-xs" aria-hidden="true"></i>
                  <span>{{ w.title || w.identifier }}</span>
                </span>
                <div class="flex flex-wrap items-center gap-1">
                  <button type="button" class="rounded border border-slate-200 px-1.5 py-0.5 hover:bg-slate-100" [disabled]="idx === 0" (click)="moveWidget(idx, idx - 1)">↑</button>
                  <button type="button" class="rounded border border-slate-200 px-1.5 py-0.5 hover:bg-slate-100" [disabled]="idx === normalizedWidgets().length - 1" (click)="moveWidget(idx, idx + 1)">↓</button>
                  <button type="button" class="rounded border border-slate-200 px-1.5 py-0.5 hover:bg-slate-100" [title]="'DASHBOARD.RESIZE_NARROWER' | transloco" (click)="onResize(w.id, -1, 0)">W-</button>
                  <button type="button" class="rounded border border-slate-200 px-1.5 py-0.5 hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-40" [title]="'DASHBOARD.RESIZE_WIDER' | transloco" [disabled]="((w.end_column ?? 3) - (w.start_column ?? 1)) >= columnCount()" data-testid="widget-widen-btn" (click)="onResize(w.id, 1, 0)">W+</button>
                  <button type="button" class="rounded border border-slate-200 px-1.5 py-0.5 hover:bg-slate-100" [title]="'DASHBOARD.RESIZE_SHORTER' | transloco" (click)="onResize(w.id, 0, -1)">H-</button>
                  <button type="button" class="rounded border border-slate-200 px-1.5 py-0.5 hover:bg-slate-100" [title]="'DASHBOARD.RESIZE_TALLER' | transloco" (click)="onResize(w.id, 0, 1)">H+</button>
                  @if (isConfigurable(w.identifier)) {
                    <button type="button" class="rounded border border-sky-200 px-1.5 py-0.5 text-[#1A67A3] hover:bg-sky-50" (click)="openConfig(w)">
                      <i class="pi pi-cog text-[10px]" aria-hidden="true"></i>
                    </button>
                  }
                  <button type="button" class="rounded border border-red-200 px-1.5 py-0.5 text-red-600 hover:bg-red-50" data-testid="widget-remove-btn" (click)="onRemove(w.id)">✕</button>
                </div>
              </div>
            }

            @if (widgetBodyTpl) {
              <ng-container *ngTemplateOutlet="widgetBodyTpl; context: { $implicit: w }" />
            }
          </section>
        }
      </div>

      <!-- Widget Options Dialog -->
      <p-dialog
        [visible]="configDialogOpen()"
        (visibleChange)="configDialogOpen.set($event)"
        [modal]="true"
        [header]="'COMMON.SETTINGS' | transloco"
        styleClass="w-full max-w-md"
      >
        @if (configuringWidget(); as cw) {
          <div class="space-y-4">
            @if (cw.identifier === 'wiki_page') {
              <div>
                <label class="mb-1 block text-xs font-semibold text-slate-700">
                  {{ 'DASHBOARD.SELECT_WIKI_SLUG' | transloco }}
                </label>
                <input
                  type="text"
                  pInputText
                  [ngModel]="configValue()"
                  (ngModelChange)="configValue.set($event)"
                  class="w-full font-mono text-sm"
                />
              </div>
            } @else if (cw.identifier === 'custom_text') {
              <div>
                <label class="mb-1 block text-xs font-semibold text-slate-700">
                  {{ 'WIKI.CONTENT_MARKDOWN' | transloco }}
                </label>
                <textarea
                  pTextarea
                  rows="6"
                  [ngModel]="configValue()"
                  (ngModelChange)="configValue.set($event)"
                  class="w-full font-mono text-sm"
                ></textarea>
              </div>
            }
            <div class="flex justify-end gap-2">
              <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" (onClick)="configDialogOpen.set(false)" />
              <p-button [label]="'COMMON.SAVE' | transloco" (onClick)="saveConfig()" />
            </div>
          </div>
        }
      </p-dialog>
    </div>
  `,
})
export class DashboardGridComponent {
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly widgets = input.required<DashboardWidgetDto[]>();
  readonly catalog = input.required<readonly DashboardWidgetDefinition[]>();
  readonly columnCount = input<number>(4);
  readonly canEdit = input<boolean>(false);

  readonly gridChange = output<DashboardGridSaveEvent>();
  readonly resetRequested = output<void>();

  @ContentChild('widgetBody', { static: false }) widgetBodyTpl?: TemplateRef<{ $implicit: DashboardWidgetDto }>;

  readonly editMode = signal(false);
  readonly selectedNewWidget = signal<string | null>(null);
  readonly configDialogOpen = signal(false);
  readonly configuringWidget = signal<DashboardWidgetDto | null>(null);
  readonly configValue = signal('');

  readonly normalizedWidgets = computed(
    () => normalizeGridWidgets(this.widgets(), this.columnCount()).widgets,
  );

  readonly catalogOptions = computed(() => {
    this.activeTranslations();
    return this.catalog().map((c) => ({
      label: this.transloco.translate(c.labelKey),
      value: c.identifier,
    }));
  });

  isConfigurable(identifier: string): boolean {
    return identifier === 'wiki_page' || identifier === 'custom_text';
  }

  onAddWidget(): void {
    const ident = this.selectedNewWidget();
    const def = this.catalog().find((c) => c.identifier === ident);
    if (!def) {
      return;
    }
    const res = addWidgetToGrid(this.normalizedWidgets(), def, this.columnCount());
    this.selectedNewWidget.set(null);
    this.emitSave(res.widgets, res.rowCount);
  }

  onResize(widgetId: string, dCols: number, dRows: number): void {
    const res = resizeWidget(this.normalizedWidgets(), widgetId, dCols, dRows, this.columnCount());
    this.emitSave(res.widgets, res.rowCount);
  }

  onRemove(widgetId: string): void {
    const res = removeWidget(this.normalizedWidgets(), widgetId);
    this.emitSave(res.widgets, res.rowCount);
  }

  moveWidget(fromIndex: number, toIndex: number): void {
    const res = reorderWidgets(this.normalizedWidgets(), fromIndex, toIndex, this.columnCount());
    this.emitSave(res.widgets, res.rowCount);
  }

  onDrop(event: CdkDragDrop<DashboardWidgetDto[]>): void {
    if (event.previousIndex !== event.currentIndex) {
      this.moveWidget(event.previousIndex, event.currentIndex);
    }
  }

  openConfig(w: DashboardWidgetDto): void {
    this.configuringWidget.set(w);
    const opts = (w.options ?? {}) as Record<string, unknown>;
    if (w.identifier === 'wiki_page') {
      this.configValue.set(String(opts['slug'] ?? ''));
    } else {
      this.configValue.set(String(opts['markdown'] ?? ''));
    }
    this.configDialogOpen.set(true);
  }

  saveConfig(): void {
    const cw = this.configuringWidget();
    if (!cw) {
      return;
    }
    const updated = this.normalizedWidgets().map((w) => {
      if (w.id !== cw.id) {
        return w;
      }
      const nextOpts =
        cw.identifier === 'wiki_page'
          ? { ...(w.options ?? {}), slug: this.configValue().trim() }
          : { ...(w.options ?? {}), markdown: this.configValue() };
      return { ...w, options: nextOpts };
    });
    const layout = normalizeGridWidgets(updated, this.columnCount());
    this.configDialogOpen.set(false);
    this.emitSave(layout.widgets, layout.rowCount);
  }

  private emitSave(widgets: DashboardWidgetDto[], rowCount: number): void {
    this.gridChange.emit({
      widgets,
      row_count: rowCount,
      column_count: this.columnCount(),
    });
  }
}
