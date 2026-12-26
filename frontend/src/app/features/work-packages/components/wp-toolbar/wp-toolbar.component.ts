import { CommonModule } from '@angular/common';
import { Component, computed, EventEmitter, inject, Output, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../../core/interceptors/error.interceptor';
import { SavedQueryDto, WpFilterSpec, WpSortTuple } from '../../../../core/models/work-package.models';
import { MetadataService } from '../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../core/services/project-context.service';
import { QuickCreateWpService } from '../../../../core/services/quick-create-wp.service';
import {
  extractBlobErrorMessage,
  triggerBlobDownload,
} from '../../../../shared/utils/file-download.util';
import { WpApiService } from '../../services/wp-api.service';
import { WpWorkspaceStore } from '../../state/wp-workspace.store';

@Component({
  selector: 'oh-wp-toolbar',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    InputTextModule,
    SelectModule,
    CheckboxModule,
    DialogModule,
    TagModule,
  ],
  template: `
    <div class="space-y-3 rounded-lg border border-slate-200 bg-white p-3">
      <!-- Top Row -->
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <div class="relative">
            <input
              type="search"
              pInputText
              data-testid="wp-filter-input"
              [ngModel]="store.quickSearch()"
              (ngModelChange)="store.quickSearch.set($event)"
              (keydown.enter)="$event.preventDefault(); applyQuickFilter()"
              [placeholder]="'WP.FILTER_PLACEHOLDER' | transloco"
              class="w-56 text-sm"
            />
          </div>

          <p-button
            [label]="'WP.FILTERS' | transloco"
            icon="pi pi-filter"
            size="small"
            [outlined]="!filterPanelOpen()"
            [badge]="store.filters().length > 0 ? '' + store.filters().length : undefined"
            (onClick)="filterPanelOpen.update((v) => !v)"
          />

          <p-select
            [options]="groupByOptions()"
            optionLabel="label"
            optionValue="value"
            [ngModel]="store.groupBy()"
            (ngModelChange)="onGroupByChange($event)"
            [placeholder]="'WP.GROUP_BY' | transloco"
            styleClass="w-40 text-xs"
          />

          <label class="flex items-center gap-1.5 rounded border border-slate-200 px-2.5 py-1.5 text-xs cursor-pointer">
            <p-checkbox
              [binary]="true"
              [ngModel]="store.showHierarchies()"
              (ngModelChange)="onHierarchiesChange($event)"
            />
            <span>{{ 'WP.SHOW_HIERARCHIES' | transloco }}</span>
          </label>

          <label class="flex items-center gap-1.5 rounded border border-slate-200 px-2.5 py-1.5 text-xs cursor-pointer">
            <p-checkbox
              [binary]="true"
              [ngModel]="store.showSums()"
              (ngModelChange)="onSumsChange($event)"
            />
            <span>{{ 'WP.SHOW_SUMS' | transloco }}</span>
          </label>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <p-button
            [label]="'COMMON.EXPORT_CSV' | transloco"
            icon="pi pi-download"
            size="small"
            severity="secondary"
            [outlined]="true"
            data-testid="wp-export-csv-btn"
            [loading]="exportingFormat() === 'csv'"
            [disabled]="exportingFormat() !== null"
            (onClick)="exportWorkPackages('csv')"
          />
          <p-button
            [label]="'COMMON.EXPORT_XLSX' | transloco"
            icon="pi pi-file-excel"
            size="small"
            severity="secondary"
            [outlined]="true"
            data-testid="wp-export-xlsx-btn"
            [loading]="exportingFormat() === 'xlsx'"
            [disabled]="exportingFormat() !== null"
            (onClick)="exportWorkPackages('xlsx')"
          />
          <p-button
            [label]="'WP.SAVED_QUERIES' | transloco"
            icon="pi pi-bookmark"
            size="small"
            [outlined]="!queriesPanelOpen()"
            (onClick)="queriesPanelOpen.update((v) => !v)"
          />
          @if (canSaveQuery()) {
            <p-button
              [label]="'WP.SAVE_QUERY' | transloco"
              icon="pi pi-save"
              size="small"
              [outlined]="true"
              (onClick)="openSaveQueryDialog()"
            />
          }
          @if (canCreateWp()) {
            <p-button
              [label]="'COMMON.CREATE' | transloco"
              icon="pi pi-plus"
              size="small"
              data-testid="wp-toolbar-create-btn"
              (onClick)="openCreate()"
            />
          }
        </div>
      </div>

      <!-- Active Query Banner -->
      @if (store.activeQuery()) {
        <div class="flex flex-wrap items-center justify-between gap-2 rounded bg-sky-50 px-3 py-1.5 text-xs text-sky-900">
          <div class="flex items-center gap-2">
            <i class="pi pi-bookmark-fill text-[#1A67A3]" aria-hidden="true"></i>
            <span class="font-semibold">{{ store.activeQuery()!.name }}</span>
            @if (store.activeQuery()!.is_public) {
              <p-tag [value]="'WP.QUERY_PUBLIC' | transloco" severity="info" />
            }
          </div>
          <button
            type="button"
            (click)="resetToDefault()"
            class="text-xs font-medium text-[#1A67A3] hover:underline cursor-pointer"
          >
            {{ 'COMMON.RESET' | transloco }}
          </button>
        </div>
      }

      <!-- Multi-condition Filter & Sort Panel -->
      @if (filterPanelOpen()) {
        <div class="space-y-3 rounded border border-slate-200 bg-slate-50 p-3">
          <div class="space-y-2">
            <div class="flex items-center justify-between">
              <span class="text-xs font-semibold uppercase tracking-wide text-slate-600">
                {{ 'WP.FILTERS' | transloco }}
              </span>
              <p-button [label]="'WP.ADD_FILTER' | transloco" icon="pi pi-plus" [text]="true" size="small" (onClick)="addFilterRow()" />
            </div>

            @for (f of draftFilters(); track $index; let i = $index) {
              <div class="flex flex-wrap items-center gap-2">
                <p-select
                  [options]="filterFieldOptions()"
                  optionLabel="label"
                  optionValue="value"
                  [ngModel]="f.field"
                  (ngModelChange)="updateFilterField(i, $event)"
                  styleClass="w-44 text-xs"
                />
                <p-select
                  [options]="operatorOptionsFor(f.field)"
                  optionLabel="label"
                  optionValue="value"
                  [ngModel]="f.operator"
                  (ngModelChange)="updateFilterOp(i, $event)"
                  styleClass="w-36 text-xs"
                />
                @if (!['o', 'c', '*', '!*', 't', 'w'].includes(f.operator)) {
                  @if (valueOptionsFor(f.field).length > 0) {
                    <p-select
                      [options]="valueOptionsFor(f.field)"
                      optionLabel="label"
                      optionValue="value"
                      [ngModel]="f.values[0] ?? null"
                      (ngModelChange)="updateFilterVal(i, $event)"
                      styleClass="w-48 text-xs"
                    />
                  } @else {
                    <input
                      type="text"
                      pInputText
                      [ngModel]="f.values.join(',')"
                      (ngModelChange)="updateFilterTextVal(i, $event)"
                      class="w-48 text-xs"
                    />
                  }
                }
                <p-button icon="pi pi-times" [text]="true" severity="danger" size="small" (onClick)="removeFilterRow(i)" />
              </div>
            }
          </div>

          <div class="border-t border-slate-200 pt-2 space-y-2">
            <div class="flex items-center justify-between">
              <span class="text-xs font-semibold uppercase tracking-wide text-slate-600">
                {{ 'WP.SORT_BY' | transloco }}
              </span>
              <p-button [label]="'COMMON.ADD' | transloco" icon="pi pi-plus" [text]="true" size="small" (onClick)="addSortRow()" />
            </div>
            @for (s of draftSorts(); track $index; let i = $index) {
              <div class="flex flex-wrap items-center gap-2">
                <p-select
                  [options]="sortFieldOptions()"
                  optionLabel="label"
                  optionValue="value"
                  [ngModel]="s[0]"
                  (ngModelChange)="updateSortCol(i, $event)"
                  styleClass="w-44 text-xs"
                />
                <p-select
                  [options]="sortDirOptions"
                  [ngModel]="s[1]"
                  (ngModelChange)="updateSortDir(i, $event)"
                  styleClass="w-28 text-xs"
                />
                @if (draftSorts().length > 1) {
                  <p-button icon="pi pi-times" [text]="true" severity="danger" size="small" (onClick)="removeSortRow(i)" />
                }
              </div>
            }
          </div>

          <div class="flex justify-end gap-2 pt-1">
            <p-button [label]="'COMMON.RESET' | transloco" [text]="true" size="small" (onClick)="resetToDefault()" />
            <p-button [label]="'COMMON.FILTER' | transloco" size="small" (onClick)="applyFilterBuilder()" />
          </div>
        </div>
      }

      <!-- Saved Queries Panel -->
      @if (queriesPanelOpen()) {
        <div class="rounded border border-slate-200 bg-slate-50 p-3">
          <div class="mb-2 text-xs font-semibold uppercase tracking-wide text-slate-600">
            {{ 'WP.SAVED_QUERIES' | transloco }}
          </div>
          @if (store.savedQueries().length === 0) {
            <p class="text-xs text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
          } @else {
            <div class="flex flex-wrap gap-2">
              @for (q of store.savedQueries(); track q.id) {
                <div
                  class="inline-flex items-center gap-1.5 rounded border px-2.5 py-1 text-xs"
                  [class.border-[#1A67A3]]="store.activeQueryId() === q.id"
                  [class.bg-sky-50]="store.activeQueryId() === q.id"
                  [class.border-slate-200]="store.activeQueryId() !== q.id"
                  [class.bg-white]="store.activeQueryId() !== q.id"
                >
                  <button type="button" (click)="selectSavedQuery(q)" class="font-medium text-slate-800 hover:underline cursor-pointer">
                    @if (q.starred) {
                      <i class="pi pi-star-fill mr-1 text-amber-500 text-[10px]" aria-hidden="true"></i>
                    }
                    {{ q.name }}
                  </button>
                  <button
                    type="button"
                    (click)="toggleStarQuery(q)"
                    [attr.aria-label]="'WP.QUERY_STARRED' | transloco"
                    class="text-slate-400 hover:text-amber-500 cursor-pointer"
                  >
                    <i [class]="q.starred ? 'pi pi-star-fill text-[10px]' : 'pi pi-star text-[10px]'" aria-hidden="true"></i>
                  </button>
                  <button
                    type="button"
                    (click)="deleteSavedQuery(q)"
                    [attr.aria-label]="'COMMON.DELETE' | transloco"
                    class="text-slate-400 hover:text-red-600 cursor-pointer"
                  >
                    <i class="pi pi-trash text-[10px]" aria-hidden="true"></i>
                  </button>
                </div>
              }
            </div>
          }
        </div>
      }

      <!-- Save Query Dialog -->
      <p-dialog [visible]="saveDialogOpen()" (visibleChange)="saveDialogOpen.set($event)" [modal]="true" [header]="'WP.SAVE_QUERY' | transloco" styleClass="w-full max-w-md">
        <div class="space-y-3">
          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'WP.QUERY_NAME' | transloco }} *</label>
            <input type="text" pInputText [ngModel]="queryName()" (ngModelChange)="queryName.set($event)" class="w-full" />
          </div>
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="queryPublic()" (ngModelChange)="queryPublic.set($event)" />
            <span>{{ 'WP.QUERY_PUBLIC' | transloco }}</span>
          </label>
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="queryStarred()" (ngModelChange)="queryStarred.set($event)" />
            <span>{{ 'WP.QUERY_STARRED' | transloco }}</span>
          </label>
          <div class="flex justify-end gap-2 pt-2">
            <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="saveDialogOpen.set(false)" />
            @if (canEditActiveQuery()) {
              <p-button
                [label]="'WP.SAVE_AS_NEW' | transloco"
                severity="secondary"
                [outlined]="true"
                data-testid="save-query-as-new-btn"
                (onClick)="commitSaveQuery(true)"
                [disabled]="!queryName().trim()"
              />
              <p-button
                [label]="'COMMON.SAVE' | transloco"
                data-testid="save-query-submit-btn"
                (onClick)="commitSaveQuery(false)"
                [disabled]="!queryName().trim()"
              />
            } @else {
              <p-button
                [label]="'COMMON.SAVE' | transloco"
                data-testid="save-query-submit-btn"
                (onClick)="commitSaveQuery(true)"
                [disabled]="!queryName().trim()"
              />
            }
          </div>
        </div>
      </p-dialog>
    </div>
  `,
})
export class WpToolbarComponent {
  readonly store = inject(WpWorkspaceStore);
  private readonly wpApi = inject(WpApiService);
  private readonly metadata = inject(MetadataService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly quickCreate = inject(QuickCreateWpService);
  private readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  @Output() querySelected = new EventEmitter<number | null>();

  readonly filterPanelOpen = signal(false);
  readonly queriesPanelOpen = signal(false);
  readonly saveDialogOpen = signal(false);
  readonly exportingFormat = signal<'csv' | 'xlsx' | null>(null);

  readonly draftFilters = signal<WpFilterSpec[]>([]);
  readonly draftSorts = signal<WpSortTuple[]>([['id', 'desc']]);
  readonly queryName = signal('');
  readonly queryPublic = signal(false);
  readonly queryStarred = signal(false);

  readonly sortDirOptions = ['asc', 'desc'];

  readonly canCreateWp = computed(() => {
    if (this.auth.isAdmin()) {
      return true;
    }
    const pid = this.store.projectId();
    if (pid !== null) {
      return this.projectCtx.hasPermissionForProject(pid, 'add_work_packages');
    }
    return this.projectCtx.hasAnyProjectPermission('add_work_packages');
  });

  readonly canSaveQuery = computed(() => {
    if (this.auth.isAdmin()) {
      return true;
    }
    const pid = this.store.projectId();
    if (pid !== null) {
      return this.projectCtx.hasPermissionForProject(pid, 'save_queries');
    }
    return true;
  });

  readonly canEditActiveQuery = computed(() => {
    const active = this.store.activeQuery();
    if (!active) {
      return false;
    }
    if (this.auth.isAdmin()) {
      return true;
    }
    const userId = this.auth.user()?.id;
    if (active.project_id != null) {
      const requiredPerm = active.is_public ? 'manage_public_queries' : 'save_queries';
      if (!this.projectCtx.hasPermissionForProject(active.project_id, requiredPerm)) {
        return false;
      }
      return active.user_id === userId || active.is_public;
    }
    return active.user_id === userId;
  });

  readonly groupByOptions = computed(() => {
    this.activeTranslations();
    return [
      { label: this.transloco.translate('WP.NO_GROUP'), value: null },
      { label: this.transloco.translate('COMMON.STATUS'), value: 'status_id' },
      { label: this.transloco.translate('WP.TYPE'), value: 'type_id' },
      { label: this.transloco.translate('WP.PRIORITY'), value: 'priority_id' },
      { label: this.transloco.translate('WP.ASSIGNEE'), value: 'assigned_to_id' },
      { label: this.transloco.translate('WP.AUTHOR'), value: 'author_id' },
      { label: this.transloco.translate('WP.VERSION'), value: 'version_id' },
      { label: this.transloco.translate('WP.CATEGORY'), value: 'category_id' },
      { label: this.transloco.translate('PROJECTS.TITLE'), value: 'project_id' },
    ];
  });

  readonly filterFieldOptions = computed(() => {
    this.activeTranslations();
    const base = [
      { label: this.transloco.translate('COMMON.STATUS'), value: 'status_id' },
      { label: this.transloco.translate('WP.TYPE'), value: 'type_id' },
      { label: this.transloco.translate('WP.PRIORITY'), value: 'priority_id' },
      { label: this.transloco.translate('WP.ASSIGNEE'), value: 'assigned_to_id' },
      { label: this.transloco.translate('WP.AUTHOR'), value: 'author_id' },
      { label: this.transloco.translate('WP.SUBJECT'), value: 'subject' },
      { label: this.transloco.translate('WP.VERSION'), value: 'version_id' },
      { label: this.transloco.translate('WP.CATEGORY'), value: 'category_id' },
      { label: this.transloco.translate('WP.START_DATE'), value: 'start_date' },
      { label: this.transloco.translate('WP.DUE_DATE'), value: 'due_date' },
      { label: this.transloco.translate('WP.ESTIMATED_HOURS'), value: 'estimated_hours' },
    ];
    for (const cf of this.metadata.wpCustomFields()) {
      if (cf.is_filter) {
        base.push({ label: cf.name, value: `custom_field_${cf.id}` });
      }
    }
    return base;
  });

  readonly sortFieldOptions = computed(() => {
    this.activeTranslations();
    return [
      { label: '#ID', value: 'id' },
      { label: this.transloco.translate('WP.SUBJECT'), value: 'subject' },
      { label: this.transloco.translate('COMMON.STATUS'), value: 'status_id' },
      { label: this.transloco.translate('WP.TYPE'), value: 'type_id' },
      { label: this.transloco.translate('WP.PRIORITY'), value: 'priority_id' },
      { label: this.transloco.translate('WP.ASSIGNEE'), value: 'assigned_to_id' },
      { label: this.transloco.translate('WP.START_DATE'), value: 'start_date' },
      { label: this.transloco.translate('WP.DUE_DATE'), value: 'due_date' },
      { label: this.transloco.translate('WP.ESTIMATED_HOURS'), value: 'estimated_hours' },
      { label: this.transloco.translate('WP.STORY_POINTS'), value: 'story_points' },
      { label: this.transloco.translate('COMMON.UPDATED_AT'), value: 'updated_at' },
    ];
  });

  operatorOptionsFor(field: string): { label: string; value: string }[] {
    if (field === 'status_id' || field === 'status') {
      return [
        { label: 'Open', value: 'o' },
        { label: 'Closed', value: 'c' },
        { label: '=', value: '=' },
        { label: '!=', value: '!' },
      ];
    }
    if (field === 'subject' || field === 'description') {
      return [
        { label: '~ (contains)', value: '~' },
        { label: '!~', value: '!~' },
        { label: '=', value: '=' },
      ];
    }
    if (field === 'type_id' || field === 'author_id') {
      return [
        { label: '=', value: '=' },
        { label: '!=', value: '!' },
      ];
    }
    if (field === 'start_date' || field === 'due_date' || field === 'estimated_hours') {
      return [
        { label: '=', value: '=' },
        { label: '>=', value: '>=' },
        { label: '<=', value: '<=' },
        { label: '*', value: '*' },
        { label: '!*', value: '!*' },
      ];
    }
    if (field.startsWith('custom_field_')) {
      const cfId = Number(field.slice('custom_field_'.length));
      const cf = this.metadata.wpCustomFields().find((c) => c.id === cfId);
      if (cf && (cf.field_format === 'string' || cf.field_format === 'text' || cf.field_format === 'link')) {
        return [
          { label: '~ (contains)', value: '~' },
          { label: '=', value: '=' },
          { label: '!=', value: '!' },
          { label: '*', value: '*' },
          { label: '!*', value: '!*' },
        ];
      }
      if (cf && (cf.field_format === 'int' || cf.field_format === 'float' || cf.field_format === 'date' || cf.field_format === 'datetime')) {
        return [
          { label: '=', value: '=' },
          { label: '!=', value: '!' },
          { label: '>=', value: '>=' },
          { label: '<=', value: '<=' },
          { label: '*', value: '*' },
          { label: '!*', value: '!*' },
        ];
      }
    }
    return [
      { label: '=', value: '=' },
      { label: '!=', value: '!' },
      { label: '*', value: '*' },
      { label: '!*', value: '!*' },
    ];
  }

  valueOptionsFor(field: string): { label: string; value: string | number }[] {
    switch (field) {
      case 'status_id':
        return this.metadata.statuses().map((s) => ({ label: s.name, value: s.id }));
      case 'type_id':
        return this.metadata.types().map((t) => ({ label: t.name, value: t.id }));
      case 'priority_id':
        return this.metadata.priorities().map((p) => ({ label: p.name, value: p.id }));
      case 'assigned_to_id':
      case 'author_id':
        return [
          { label: 'me', value: 'me' },
          ...this.metadata.users().map((u) => ({ label: this.metadata.userDisplayName(u), value: u.id })),
        ];
      case 'version_id':
        return this.store.versions().map((v) => ({ label: v.name, value: v.id }));
      case 'category_id':
        return this.store.categories().map((c) => ({ label: c.name, value: c.id }));
      default:
        return [];
    }
  }

  openCreate(): void {
    this.quickCreate.open({ projectId: this.store.projectId() });
  }

  async exportWorkPackages(format: 'csv' | 'xlsx'): Promise<void> {
    if (this.exportingFormat() !== null) {
      return;
    }
    this.exportingFormat.set(format);
    try {
      const filters = this.store.effectiveFilters();
      const activeCols = this.store.activeQuery()?.columns;
      const blob = await firstValueFrom(
        this.wpApi.exportWorkPackages(format, {
          project_id: this.store.projectId() ?? undefined,
          include_subprojects: this.store.includeSubprojects(),
          filters: filters.length > 0 ? JSON.stringify(filters) : undefined,
          sort_by: JSON.stringify(this.store.sortBy()),
          group_by: this.store.groupBy() ?? undefined,
          show_hierarchies: this.store.showHierarchies(),
          show_sums: this.store.showSums(),
          columns:
            Array.isArray(activeCols) && activeCols.length > 0
              ? JSON.stringify(activeCols)
              : undefined,
        }),
      );
      triggerBlobDownload(blob, `work-packages.${format}`);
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
      this.exportingFormat.set(null);
    }
  }

  applyQuickFilter(): void {
    void this.store.loadWorkPackages();
  }

  onGroupByChange(val: string | null): void {
    this.store.groupBy.set(val);
    void this.store.loadWorkPackages();
  }

  onHierarchiesChange(val: boolean): void {
    this.store.showHierarchies.set(val);
    void this.store.loadWorkPackages();
  }

  onSumsChange(val: boolean): void {
    this.store.showSums.set(val);
    void this.store.loadWorkPackages();
  }

  addFilterRow(): void {
    this.draftFilters.update((list) => [...list, { field: 'status_id', operator: 'o', values: [] }]);
  }

  removeFilterRow(idx: number): void {
    this.draftFilters.update((list) => list.filter((_, i) => i !== idx));
  }

  updateFilterField(idx: number, field: string): void {
    const defaultOp = field === 'status_id' ? 'o' : field === 'subject' ? '~' : '=';
    this.draftFilters.update((list) =>
      list.map((item, i) => (i === idx ? { field, operator: defaultOp, values: [] } : item)),
    );
  }

  updateFilterOp(idx: number, operator: string): void {
    this.draftFilters.update((list) =>
      list.map((item, i) => (i === idx ? { ...item, operator } : item)),
    );
  }

  updateFilterVal(idx: number, val: string | number | null): void {
    this.draftFilters.update((list) =>
      list.map((item, i) => (i === idx ? { ...item, values: val !== null ? [val] : [] } : item)),
    );
  }

  updateFilterTextVal(idx: number, raw: string): void {
    const values = raw
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    this.draftFilters.update((list) =>
      list.map((item, i) => (i === idx ? { ...item, values } : item)),
    );
  }

  addSortRow(): void {
    this.draftSorts.update((list) => [...list, ['priority_id', 'desc']]);
  }

  removeSortRow(idx: number): void {
    this.draftSorts.update((list) => list.filter((_, i) => i !== idx));
  }

  updateSortCol(idx: number, col: string): void {
    this.draftSorts.update((list) => list.map((item, i) => (i === idx ? [col, item[1]] : item)));
  }

  updateSortDir(idx: number, dir: 'asc' | 'desc'): void {
    this.draftSorts.update((list) => list.map((item, i) => (i === idx ? [item[0], dir] : item)));
  }

  applyFilterBuilder(): void {
    this.store.filters.set(this.draftFilters().map((f) => ({ ...f })));
    this.store.sortBy.set(this.draftSorts().map((s) => [...s] as WpSortTuple));
    void this.store.loadWorkPackages();
  }

  resetToDefault(): void {
    this.draftFilters.set([]);
    this.draftSorts.set([['id', 'desc']]);
    this.store.resetQuery();
    this.querySelected.emit(null);
    void this.store.loadWorkPackages();
  }

  selectSavedQuery(q: SavedQueryDto): void {
    this.store.applyQuery(q);
    this.draftFilters.set(Array.isArray(q.filters) ? (q.filters as WpFilterSpec[]) : []);
    this.draftSorts.set(
      Array.isArray(q.sort_by) && q.sort_by.length > 0 ? (q.sort_by as WpSortTuple[]) : [['id', 'desc']],
    );
    this.queriesPanelOpen.set(false);
    this.querySelected.emit(q.id);
    void this.store.loadWorkPackages();
  }

  openSaveQueryDialog(): void {
    const active = this.store.activeQuery();
    this.queryName.set(active?.name ?? '');
    this.queryPublic.set(active?.is_public ?? false);
    this.queryStarred.set(active?.starred ?? false);
    this.saveDialogOpen.set(true);
  }

  async commitSaveQuery(forceCreateNew = false): Promise<void> {
    const name = this.queryName().trim();
    if (!name) {
      return;
    }
    const active = this.store.activeQuery();
    const shouldUpdate = !forceCreateNew && !!active && this.canEditActiveQuery();
    try {
      const saved = shouldUpdate
        ? await firstValueFrom(
            this.wpApi.updateQuery(active.id, {
              name,
              is_public: this.queryPublic(),
              starred: this.queryStarred(),
              include_subprojects: this.store.includeSubprojects(),
              show_hierarchies: this.store.showHierarchies(),
              display_sums: this.store.showSums(),
              filters: this.store.effectiveFilters(),
              sort_by: this.store.sortBy(),
              group_by: this.store.groupBy(),
            }),
          )
        : await firstValueFrom(
            this.wpApi.createQuery({
              project_id: this.store.projectId(),
              name,
              is_public: this.queryPublic(),
              starred: this.queryStarred(),
              include_subprojects: this.store.includeSubprojects(),
              show_hierarchies: this.store.showHierarchies(),
              display_sums: this.store.showSums(),
              filters: this.store.effectiveFilters(),
              sort_by: this.store.sortBy(),
              group_by: this.store.groupBy(),
            }),
          );
      this.saveDialogOpen.set(false);
      await this.store.loadSavedQueries();
      this.store.activeQueryId.set(saved.id);
      this.querySelected.emit(saved.id);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
        detail: saved.name,
      });
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail: extractApiErrorMessage(err),
      });
    }
  }

  async toggleStarQuery(q: SavedQueryDto): Promise<void> {
    try {
      const updated = await firstValueFrom(this.wpApi.updateQuery(q.id, { starred: !q.starred }));
      this.store.savedQueries.update((list) => list.map((x) => (x.id === q.id ? updated : x)));
    } catch {
      // Ignore
    }
  }

  async deleteSavedQuery(q: SavedQueryDto): Promise<void> {
    try {
      await firstValueFrom(this.wpApi.deleteQuery(q.id));
      this.store.savedQueries.update((list) => list.filter((x) => x.id !== q.id));
      if (this.store.activeQueryId() === q.id) {
        this.store.activeQueryId.set(null);
        this.querySelected.emit(null);
      }
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail: extractApiErrorMessage(err),
      });
    }
  }
}
