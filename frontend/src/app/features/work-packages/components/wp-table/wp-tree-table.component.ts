import { ScrollingModule } from '@angular/cdk/scrolling';
import { CommonModule } from '@angular/common';
import { Component, computed, EventEmitter, inject, Output, signal } from '@angular/core';
import { FormsModule, NgModel } from '@angular/forms';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { TagModule } from '@openng/optimus-ui/tag';
import { AuthStore } from '../../../../core/auth/auth.store';
import { WorkPackageDto } from '../../../../core/models/shell.models';
import { MetadataService } from '../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../core/services/project-context.service';
import { WpVirtualRow, WpWorkspaceStore } from '../../state/wp-workspace.store';

@Component({
  selector: 'oh-wp-tree-table',
  standalone: true,
  imports: [CommonModule, FormsModule, ScrollingModule, TranslocoPipe, TagModule, ButtonModule],
  template: `
    <div
      data-testid="wp-tree-table"
      class="flex flex-col rounded-lg border border-slate-200 bg-white overflow-hidden"
    >
      <!-- Table Header -->
      <div
        class="grid grid-cols-[36px_72px_minmax(220px,1fr)_100px_130px_110px_130px_76px] items-center gap-2 border-b border-slate-200 bg-slate-50 px-3 py-2 text-xs font-semibold uppercase tracking-wide text-slate-600"
      >
        <div class="flex items-center justify-center">
          <input
            type="checkbox"
            data-testid="wp-select-all"
            [checked]="allVisibleSelected()"
            (change)="onToggleAll($event)"
            [attr.aria-label]="'WP.BULK_SELECT_ALL' | transloco"
            class="h-4 w-4 rounded border-slate-300 text-[#1A67A3] cursor-pointer"
          />
        </div>
        <div>#ID</div>
        <div>{{ 'WP.SUBJECT' | transloco }}</div>
        <div class="hidden sm:block">{{ 'WP.TYPE' | transloco }}</div>
        <div>{{ 'COMMON.STATUS' | transloco }}</div>
        <div class="hidden md:block">{{ 'WP.PRIORITY' | transloco }}</div>
        <div class="hidden lg:block">{{ 'WP.ASSIGNEE' | transloco }}</div>
        <div class="hidden lg:block text-right">{{ 'WP.EST_HOURS_SHORT' | transloco }}</div>
      </div>

      @if (store.loadingList() && rows().length === 0) {
        <div class="p-8 text-center text-sm text-slate-500">
          {{ 'COMMON.LOADING' | transloco }}
        </div>
      } @else if (rows().length === 0) {
        <div class="p-8 text-center text-sm text-slate-500" data-testid="wp-empty-state">
          {{ 'WP.EMPTY_RESULTS' | transloco }}
        </div>
      } @else {
        <cdk-virtual-scroll-viewport
          itemSize="44"
          class="w-full"
          [style.height.px]="viewportHeight()"
        >
          <div
            *cdkVirtualFor="let row of rows(); trackBy: trackRow"
            class="h-[44px] border-b border-slate-100"
          >
            @if (row.kind === 'group') {
              <div class="flex h-full items-center justify-between bg-slate-100/80 px-3 text-xs font-semibold text-slate-800">
                <span>{{ row.label }}</span>
                @if (row.sum) {
                  <span class="font-normal text-slate-600">
                    {{ row.sum.count }} · {{ row.sum.estimated_hours }}h · {{ row.sum.story_points }}pt
                  </span>
                }
              </div>
            } @else {
              <div
                role="row"
                (click)="onRowClick(row.wp)"
                [class.bg-sky-50]="store.selectedWpId() === row.wp.id"
                class="grid h-full grid-cols-[36px_72px_minmax(220px,1fr)_100px_130px_110px_130px_76px] items-center gap-2 px-3 text-sm hover:bg-slate-50 cursor-pointer"
              >
                <div class="flex items-center justify-center" (click)="$event.stopPropagation()">
                  <input
                    type="checkbox"
                    [attr.data-testid]="'wp-row-checkbox-' + row.wp.id"
                    [checked]="store.selectedWpIds().has(row.wp.id)"
                    (click)="$event.stopPropagation()"
                    (change)="store.toggleRowSelection(row.wp.id)"
                    [attr.aria-label]="'#' + row.wp.id"
                    class="h-4 w-4 rounded border-slate-300 text-[#1A67A3] cursor-pointer"
                  />
                </div>
                <div class="font-mono text-xs font-semibold text-[#1A67A3]">#{{ row.wp.id }}</div>

                <!-- Subject + Hierarchy Indent -->
                <div
                  class="flex min-w-0 items-center gap-1"
                  [style.padding-left.px]="row.indentLevel * 18"
                >
                  @if (row.hasChildren) {
                    <button
                      type="button"
                      (click)="$event.stopPropagation(); store.toggleCollapse(row.wp.id)"
                      [attr.aria-label]="row.isCollapsed ? 'Expand' : 'Collapse'"
                      class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-slate-500 hover:bg-slate-200 cursor-pointer"
                    >
                      <i
                        [class]="row.isCollapsed ? 'pi pi-chevron-right text-[10px]' : 'pi pi-chevron-down text-[10px]'"
                        aria-hidden="true"
                      ></i>
                    </button>
                  } @else if (row.indentLevel > 0) {
                    <span class="inline-block w-5 shrink-0 text-center text-xs text-slate-300">└</span>
                  }

                  @if (editingSubjectId() === row.wp.id) {
                    <input
                      type="text"
                      [ngModel]="editingSubjectVal()"
                      (ngModelChange)="editingSubjectVal.set($event)"
                      (click)="$event.stopPropagation()"
                      (keydown.enter)="$event.stopPropagation(); commitInlineSubject(row.wp)"
                      (keydown.escape)="$event.stopPropagation(); editingSubjectId.set(null)"
                      (blur)="commitInlineSubject(row.wp)"
                      class="w-full rounded border border-[#1A67A3] bg-white px-1.5 py-0.5 text-sm text-slate-900 focus:outline-none"
                      autofocus
                    />
                  } @else {
                    <span class="truncate font-medium text-slate-900">{{ row.wp.subject }}</span>
                    @if (canEditWp(row.wp)) {
                      <button
                        type="button"
                        (click)="$event.stopPropagation(); startInlineSubject(row.wp)"
                        [attr.aria-label]="'COMMON.EDIT' | transloco"
                        class="ml-1 shrink-0 rounded p-1 text-slate-400 opacity-60 hover:bg-slate-200 hover:text-slate-700 hover:opacity-100 cursor-pointer"
                      >
                        <i class="pi pi-pencil text-[10px]" aria-hidden="true"></i>
                      </button>
                    }
                  }
                </div>

                <!-- Type -->
                <div class="hidden sm:flex items-center gap-1.5 min-w-0">
                  <span
                    class="inline-block h-2.5 w-2.5 shrink-0 rounded-full"
                    [style.background-color]="row.wp.type_color"
                  ></span>
                  <span class="truncate text-xs text-slate-700">{{ row.wp.type_name }}</span>
                </div>

                <!-- Status Inline Select -->
                <div (click)="$event.stopPropagation()">
                  @if (canEditWp(row.wp) && metadata.statuses().length > 0) {
                    <select
                      #inlineStatusModel="ngModel"
                      [ngModel]="row.wp.status_id"
                      (ngModelChange)="onInlineStatusChange(row.wp, +$event, inlineStatusModel)"
                      class="w-full rounded border border-slate-200 bg-white px-1.5 py-0.5 text-xs text-slate-800"
                    >
                      @for (s of metadata.statuses(); track s.id) {
                        <option [ngValue]="s.id">{{ s.name }}</option>
                      }
                    </select>
                  } @else {
                    <span
                      class="inline-flex items-center rounded px-1.5 py-0.5 text-xs font-medium text-white"
                      [style.background-color]="row.wp.status_color"
                    >
                      {{ row.wp.status_name }}
                    </span>
                  }
                </div>

                <!-- Priority Inline Select -->
                <div class="hidden md:block" (click)="$event.stopPropagation()">
                  @if (canEditWp(row.wp) && metadata.priorities().length > 0) {
                    <select
                      #inlinePriorityModel="ngModel"
                      [ngModel]="row.wp.priority_id"
                      (ngModelChange)="onInlinePriorityChange(row.wp, $event ? +$event : null, inlinePriorityModel)"
                      class="w-full rounded border border-slate-200 bg-white px-1.5 py-0.5 text-xs text-slate-700"
                    >
                      <option [ngValue]="null">—</option>
                      @for (p of metadata.priorities(); track p.id) {
                        <option [ngValue]="p.id">{{ p.name }}</option>
                      }
                    </select>
                  } @else {
                    <span class="truncate text-xs text-slate-700">{{ row.wp.priority_name || '—' }}</span>
                  }
                </div>

                <!-- Assignee Inline Select -->
                <div class="hidden lg:block" (click)="$event.stopPropagation()">
                  @if (canEditWp(row.wp) && canAssignWp(row.wp) && metadata.activeUsers().length > 0) {
                    <select
                      #inlineAssigneeModel="ngModel"
                      [ngModel]="row.wp.assigned_to_id"
                      (ngModelChange)="onInlineAssigneeChange(row.wp, $event ? +$event : null, inlineAssigneeModel)"
                      class="w-full rounded border border-slate-200 bg-white px-1.5 py-0.5 text-xs text-slate-700"
                    >
                      <option [ngValue]="null">—</option>
                      @for (u of metadata.activeUsers(); track u.id) {
                        <option [ngValue]="u.id">{{ u.login }}</option>
                      }
                    </select>
                  } @else {
                    <span class="truncate text-xs text-slate-700">
                      {{ row.wp.assigned_to_name || row.wp.assigned_to_login || '—' }}
                    </span>
                  }
                </div>

                <!-- Est. Hours -->
                <div class="hidden lg:block text-right font-mono text-xs text-slate-600">
                  {{ row.wp.estimated_hours ?? '—' }}
                </div>
              </div>
            }
          </div>
        </cdk-virtual-scroll-viewport>
      }

      <!-- Sums Footer & Load More -->
      @if (store.showSums() && store.sums()) {
        <div
          data-testid="wp-sums-row"
          class="flex flex-wrap items-center justify-between gap-3 border-t border-slate-200 bg-amber-50/70 px-3 py-2 text-xs font-semibold text-slate-800"
        >
          <span>{{ 'WP.TOTALS' | transloco }} ({{ store.sums()!.count }})</span>
          <div class="flex flex-wrap gap-4 font-mono">
            <span>{{ 'WP.ESTIMATED_HOURS' | transloco }}: {{ store.sums()!.estimated_hours }}</span>
            <span>{{ 'WP.REMAINING_HOURS' | transloco }}: {{ store.sums()!.remaining_hours }}</span>
            <span>{{ 'WP.STORY_POINTS' | transloco }}: {{ store.sums()!.story_points }}</span>
          </div>
        </div>
      }

      @if (store.hasMore() && store.nextCursor()) {
        <div class="border-t border-slate-200 bg-slate-50 px-3 py-2 text-center">
          <p-button
            [label]="'WP.LOAD_MORE' | transloco"
            [text]="true"
            size="small"
            [loading]="store.loadingList()"
            (onClick)="store.loadWorkPackages(store.nextCursor()!)"
          />
        </div>
      }
    </div>
  `,
})
export class WpTreeTableComponent {
  readonly store = inject(WpWorkspaceStore);
  readonly metadata = inject(MetadataService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);

  @Output() selectWp = new EventEmitter<WorkPackageDto>();

  readonly rows = this.store.flattenedRows;
  readonly editingSubjectId = signal<number | null>(null);
  readonly editingSubjectVal = signal<string>('');

  readonly viewportHeight = computed(() => {
    const count = this.rows().length;
    return Math.min(560, Math.max(220, count * 44));
  });

  readonly allVisibleSelected = computed(() => {
    const items = this.store.items();
    const sel = this.store.selectedWpIds();
    return items.length > 0 && items.every((wp) => sel.has(wp.id));
  });

  onToggleAll(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.store.toggleSelectAllVisible(checked);
  }

  trackRow(_idx: number, row: WpVirtualRow): string {
    return row.trackKey;
  }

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

  onRowClick(wp: WorkPackageDto): void {
    this.selectWp.emit(wp);
  }

  startInlineSubject(wp: WorkPackageDto): void {
    this.editingSubjectId.set(wp.id);
    this.editingSubjectVal.set(wp.subject);
  }

  async commitInlineSubject(wp: WorkPackageDto): Promise<void> {
    if (this.editingSubjectId() !== wp.id) {
      return;
    }
    const next = this.editingSubjectVal().trim();
    this.editingSubjectId.set(null);
    if (!next || next === wp.subject) {
      return;
    }
    await this.store.patchWorkPackage(wp.id, { subject: next, lock_version: wp.lock_version });
  }

  async onInlineStatusChange(wp: WorkPackageDto, statusId: number, model?: NgModel): Promise<void> {
    const prev = wp.status_id;
    if (statusId === prev) {
      return;
    }
    const res = await this.store.patchWorkPackage(wp.id, { status_id: statusId, lock_version: wp.lock_version });
    const latest = this.store.items().find((item) => item.id === wp.id);
    const effective =
      res && !res.approval_locked_initiated ? res.status_id : (latest?.status_id ?? prev);
    if (effective !== statusId) {
      this.resetNgModel(model, effective);
    }
  }

  async onInlinePriorityChange(
    wp: WorkPackageDto,
    priorityId: number | null,
    model?: NgModel,
  ): Promise<void> {
    const prev = wp.priority_id;
    if (priorityId === prev) {
      return;
    }
    const res = await this.store.patchWorkPackage(wp.id, {
      priority_id: priorityId,
      lock_version: wp.lock_version,
    });
    if (!res) {
      const latest = this.store.items().find((item) => item.id === wp.id);
      this.resetNgModel(model, latest?.priority_id ?? prev);
    }
  }

  async onInlineAssigneeChange(
    wp: WorkPackageDto,
    assignedToId: number | null,
    model?: NgModel,
  ): Promise<void> {
    const prev = wp.assigned_to_id;
    if (assignedToId === prev) {
      return;
    }
    const res = await this.store.patchWorkPackage(wp.id, {
      assigned_to_id: assignedToId,
      lock_version: wp.lock_version,
    });
    if (!res) {
      const latest = this.store.items().find((item) => item.id === wp.id);
      this.resetNgModel(model, latest?.assigned_to_id ?? prev);
    }
  }

  private resetNgModel(model: NgModel | undefined, value: unknown): void {
    if (!model) {
      return;
    }
    model.control.setValue(value, { emitEvent: false, emitViewToModelChange: false });
    model.viewModel = value;
  }
}
