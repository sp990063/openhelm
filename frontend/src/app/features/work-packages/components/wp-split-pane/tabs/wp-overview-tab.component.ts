import { CommonModule } from '@angular/common';
import { Component, computed, effect, inject, Input, Output, EventEmitter, signal } from '@angular/core';
import { FormsModule, NgModel } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ButtonModule } from 'primeng/button';
import { CheckboxModule } from 'primeng/checkbox';
import { InputTextModule } from 'primeng/inputtext';
import { SelectModule } from 'primeng/select';
import { TagModule } from 'primeng/tag';
import { TextareaModule } from 'primeng/textarea';
import { AuthStore } from '../../../../../core/auth/auth.store';
import { CustomFieldDto } from '../../../../../core/models/admin.models';
import {
  UpdateWorkPackageRequest,
  WorkPackageDetailResponse,
} from '../../../../../core/models/work-package.models';
import { MetadataService } from '../../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../../core/services/project-context.service';
import { WpWorkspaceStore } from '../../../state/wp-workspace.store';

@Component({
  selector: 'oh-wp-overview-tab',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    InputTextModule,
    TextareaModule,
    SelectModule,
    CheckboxModule,
    TagModule,
  ],
  template: `
    @if (wp) {
      <div class="space-y-5">
        <!-- Status Gate Pending Banner -->
        @if (wp.pending_approval || store.approvalLockInitiated()) {
          <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-amber-300 bg-amber-50 p-3 text-xs text-amber-900">
            <div>
              <div class="font-semibold">{{ 'APPROVALS.LOCKED_STATUS_HINT' | transloco }}</div>
              @if (wp.pending_approval) {
                <div class="mt-0.5 text-amber-800">
                  {{ wp.pending_approval.gate_name }} · {{ 'APPROVALS.STEP' | transloco }}
                  {{ wp.pending_approval.current_step_order }}/{{ wp.pending_approval.total_steps }}
                </div>
              }
            </div>
            <p-button
              [label]="'WP.TAB_APPROVALS' | transloco"
              size="small"
              severity="warn"
              (onClick)="goApprovals.emit()"
            />
          </div>
        }

        <!-- Core Fields Grid -->
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.TYPE' | transloco }}</label>
            <p-select
              #typeModel="ngModel"
              [options]="typeOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="wp.type_id"
              (ngModelChange)="saveField({ type_id: $event }, typeModel, 'type_id')"
              [disabled]="!canEdit()"
              styleClass="w-full"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.PRIORITY' | transloco }}</label>
            <p-select
              #prioModel="ngModel"
              [options]="priorityOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="wp.priority_id"
              (ngModelChange)="saveField({ priority_id: $event }, prioModel, 'priority_id')"
              [showClear]="true"
              [disabled]="!canEdit()"
              styleClass="w-full"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.ASSIGNEE' | transloco }}</label>
            <p-select
              #asgModel="ngModel"
              [options]="userOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="wp.assigned_to_id"
              (ngModelChange)="saveField({ assigned_to_id: $event }, asgModel, 'assigned_to_id')"
              [filter]="true"
              [showClear]="true"
              [disabled]="!canEdit() || !canAssign()"
              styleClass="w-full"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.RESPONSIBLE' | transloco }}</label>
            <p-select
              #respModel="ngModel"
              [options]="userOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="wp.responsible_id"
              (ngModelChange)="saveField({ responsible_id: $event }, respModel, 'responsible_id')"
              [filter]="true"
              [showClear]="true"
              [disabled]="!canEdit()"
              styleClass="w-full"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.VERSION' | transloco }}</label>
            <p-select
              #verModel="ngModel"
              [options]="versionOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="wp.version_id"
              (ngModelChange)="saveField({ version_id: $event }, verModel, 'version_id')"
              [showClear]="true"
              [disabled]="!canEdit()"
              styleClass="w-full"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.CATEGORY' | transloco }}</label>
            <p-select
              #catModel="ngModel"
              [options]="categoryOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="wp.category_id"
              (ngModelChange)="saveField({ category_id: $event }, catModel, 'category_id')"
              [showClear]="true"
              [disabled]="!canEdit()"
              styleClass="w-full"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.START_DATE' | transloco }}</label>
            <input
              type="date"
              pInputText
              #startDateModel="ngModel"
              [ngModel]="wp.start_date || ''"
              (change)="saveField({ start_date: $any($event.target).value || null }, startDateModel, 'start_date', $any($event.target))"
              [disabled]="!canEdit()"
              class="w-full text-sm"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.DUE_DATE' | transloco }}</label>
            <input
              type="date"
              pInputText
              #dueDateModel="ngModel"
              [ngModel]="wp.due_date || ''"
              (change)="saveField({ due_date: $any($event.target).value || null }, dueDateModel, 'due_date', $any($event.target))"
              [disabled]="!canEdit()"
              class="w-full text-sm"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.ESTIMATED_HOURS' | transloco }}</label>
            <input
              type="number"
              step="0.5"
              min="0"
              pInputText
              #estHoursModel="ngModel"
              [ngModel]="wp.estimated_hours"
              (change)="saveNumberField('estimated_hours', $any($event.target).value, estHoursModel, $any($event.target))"
              [disabled]="!canEdit()"
              class="w-full text-sm"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.REMAINING_HOURS' | transloco }}</label>
            <input
              type="number"
              step="0.5"
              min="0"
              pInputText
              #remHoursModel="ngModel"
              [ngModel]="wp.remaining_hours"
              (change)="saveNumberField('remaining_hours', $any($event.target).value, remHoursModel, $any($event.target))"
              [disabled]="!canEdit()"
              class="w-full text-sm"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.DONE_RATIO' | transloco }}</label>
            <input
              type="number"
              min="0"
              max="100"
              pInputText
              #doneRatioModel="ngModel"
              [ngModel]="wp.done_ratio"
              (change)="saveIntField('done_ratio', $any($event.target).value, doneRatioModel, $any($event.target))"
              [disabled]="!canEdit()"
              class="w-full text-sm"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.STORY_POINTS' | transloco }}</label>
            <input
              type="number"
              min="0"
              pInputText
              #storyPointsModel="ngModel"
              [ngModel]="wp.story_points"
              (change)="saveIntField('story_points', $any($event.target).value, storyPointsModel, $any($event.target))"
              [disabled]="!canEdit()"
              class="w-full text-sm"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.PARENT' | transloco }}</label>
            <input
              type="number"
              pInputText
              #parentModel="ngModel"
              [ngModel]="wp.parent_id"
              (change)="saveIntField('parent_id', $any($event.target).value, parentModel, $any($event.target))"
              [disabled]="!canEdit()"
              class="w-full text-sm"
              placeholder="#ID"
            />
          </div>

          <div class="flex items-end pb-1">
            <label class="flex items-center gap-2 text-xs text-slate-700 cursor-pointer">
              <p-checkbox
                #schedModel="ngModel"
                [binary]="true"
                [ngModel]="wp.schedule_manually"
                (ngModelChange)="saveField({ schedule_manually: $event }, schedModel, 'schedule_manually')"
                [disabled]="!canEdit()"
              />
              <span>{{ 'WP.SCHEDULE_MANUALLY' | transloco }}</span>
            </label>
          </div>
        </div>

        <!-- Description -->
        <div>
          <div class="mb-1 flex items-center justify-between">
            <label class="text-xs font-semibold text-slate-600">{{ 'COMMON.DESCRIPTION' | transloco }}</label>
            @if (canEdit() && descDirty()) {
              <p-button [label]="'COMMON.SAVE' | transloco" size="small" (onClick)="saveDescription()" />
            }
          </div>
          <textarea
            pTextarea
            rows="4"
            [ngModel]="descDraft()"
            (ngModelChange)="descDraft.set($event); descDirty.set(true)"
            [disabled]="!canEdit()"
            class="w-full text-sm"
          ></textarea>
        </div>

        <!-- Dynamic Custom Fields (JSONB) -->
        @if (applicableCustomFields().length > 0) {
          <div class="border-t border-slate-200 pt-4 space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wide text-slate-500">
              {{ 'WP.CUSTOM_FIELDS' | transloco }}
            </h3>
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
              @for (cf of applicableCustomFields(); track cf.id) {
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-600">
                    {{ cf.name }}
                    @if (cf.is_required) {
                      <span class="text-red-500">*</span>
                    }
                  </label>

                  @switch (cf.field_format) {
                    @case ('bool') {
                      <label class="flex items-center gap-2 text-sm">
                        <p-checkbox
                          #cfBoolModel="ngModel"
                          [binary]="true"
                          [ngModel]="!!customValue(cf)"
                          (ngModelChange)="saveCustomField(cf, $event, cfBoolModel)"
                          [disabled]="!canEditCustomField(cf)"
                        />
                        <span>{{ customValue(cf) ? ('COMMON.YES' | transloco) : ('COMMON.NO' | transloco) }}</span>
                      </label>
                    }
                    @case ('text') {
                      <textarea
                        pTextarea
                        rows="2"
                        #cfTextModel="ngModel"
                        [ngModel]="customValueString(cf)"
                        (change)="saveCustomField(cf, $any($event.target).value || null, cfTextModel, $any($event.target))"
                        [disabled]="!canEditCustomField(cf)"
                        class="w-full text-sm"
                      ></textarea>
                    }
                    @case ('int') {
                      <input
                        type="number"
                        step="1"
                        pInputText
                        #cfIntModel="ngModel"
                        [ngModel]="customValue(cf)"
                        (change)="saveCustomField(cf, $any($event.target).value === '' ? null : parseIntVal($any($event.target).value), cfIntModel, $any($event.target))"
                        [disabled]="!canEditCustomField(cf)"
                        class="w-full text-sm"
                      />
                    }
                    @case ('float') {
                      <input
                        type="number"
                        step="any"
                        pInputText
                        #cfFloatModel="ngModel"
                        [ngModel]="customValue(cf)"
                        (change)="saveCustomField(cf, $any($event.target).value === '' ? null : +$any($event.target).value, cfFloatModel, $any($event.target))"
                        [disabled]="!canEditCustomField(cf)"
                        class="w-full text-sm"
                      />
                    }
                    @case ('date') {
                      <input
                        type="date"
                        pInputText
                        #cfDateModel="ngModel"
                        [ngModel]="customValueString(cf)"
                        (change)="saveCustomField(cf, $any($event.target).value || null, cfDateModel, $any($event.target))"
                        [disabled]="!canEditCustomField(cf)"
                        class="w-full text-sm"
                      />
                    }
                    @case ('datetime') {
                      <input
                        type="text"
                        pInputText
                        #cfDtModel="ngModel"
                        placeholder="YYYY-MM-DDTHH:mm:ssZ"
                        [ngModel]="customValueString(cf)"
                        (change)="saveCustomField(cf, $any($event.target).value || null, cfDtModel, $any($event.target))"
                        [disabled]="!canEditCustomField(cf)"
                        class="w-full text-sm"
                      />
                    }
                    @case ('list') {
                      @if (cf.multi_value) {
                        <div class="flex flex-wrap gap-2 rounded border border-slate-200 p-2">
                          @for (opt of cf.options; track opt.value) {
                            <label class="flex items-center gap-1.5 text-xs">
                              <p-checkbox
                                #cfMultiModel="ngModel"
                                [binary]="true"
                                [ngModel]="isMultiListSelected(cf, opt.value)"
                                (ngModelChange)="toggleMultiList(cf, opt.value, $event, cfMultiModel)"
                                [disabled]="!canEditCustomField(cf)"
                              />
                              <span>{{ opt.value }}</span>
                            </label>
                          }
                        </div>
                      } @else {
                        <select
                          #cfListModel="ngModel"
                          [ngModel]="customValue(cf) ?? ''"
                          (ngModelChange)="saveCustomField(cf, $event || null, cfListModel)"
                          [disabled]="!canEditCustomField(cf)"
                          class="w-full rounded border border-slate-300 bg-white px-2.5 py-2 text-sm"
                        >
                          <option value="">—</option>
                          @for (opt of cf.options; track opt.value) {
                            <option [value]="opt.value">{{ opt.value }}</option>
                          }
                        </select>
                      }
                    }
                    @case ('user') {
                      <p-select
                        #cfUserModel="ngModel"
                        [options]="userOptions()"
                        optionLabel="label"
                        optionValue="value"
                        [ngModel]="customValueNumber(cf)"
                        (ngModelChange)="saveCustomField(cf, $event, cfUserModel)"
                        [showClear]="true"
                        [filter]="true"
                        [disabled]="!canEditCustomField(cf)"
                        styleClass="w-full"
                      />
                    }
                    @case ('version') {
                      <p-select
                        #cfVerModel="ngModel"
                        [options]="versionOptions()"
                        optionLabel="label"
                        optionValue="value"
                        [ngModel]="customValueNumber(cf)"
                        (ngModelChange)="saveCustomField(cf, $event, cfVerModel)"
                        [showClear]="true"
                        [disabled]="!canEditCustomField(cf)"
                        styleClass="w-full"
                      />
                    }
                    @default {
                      <input
                        [type]="cf.field_format === 'link' ? 'url' : 'text'"
                        pInputText
                        #cfStrModel="ngModel"
                        [ngModel]="customValueString(cf)"
                        (change)="saveCustomField(cf, $any($event.target).value || null, cfStrModel, $any($event.target))"
                        [disabled]="!canEditCustomField(cf)"
                        class="w-full text-sm"
                      />
                    }
                  }
                </div>
              }
            </div>
          </div>
        }

        <!-- Metadata Footer -->
        <div class="border-t border-slate-100 pt-3 text-xs text-slate-500 flex flex-wrap gap-4">
          <span>{{ 'WP.AUTHOR' | transloco }}: {{ wp.author_name || wp.author_login }}</span>
          <span>{{ 'COMMON.CREATED_AT' | transloco }}: {{ wp.created_at | date: 'short' }}</span>
          <span>{{ 'COMMON.UPDATED_AT' | transloco }}: {{ wp.updated_at | date: 'short' }}</span>
        </div>
      </div>
    }
  `,
})
export class WpOverviewTabComponent {
  readonly store = inject(WpWorkspaceStore);
  readonly metadata = inject(MetadataService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly transloco = inject(TranslocoService);

  @Input() set wp(value: WorkPackageDetailResponse | null) {
    const prevId = this._wp()?.id;
    this._wp.set(value);
    if (value?.id !== prevId || !this.descDirty()) {
      this.descDraft.set(value?.description ?? '');
      this.descDirty.set(false);
    }
  }
  get wp(): WorkPackageDetailResponse | null {
    return this._wp();
  }

  @Output() goApprovals = new EventEmitter<void>();

  private readonly _wp = signal<WorkPackageDetailResponse | null>(null);
  readonly descDraft = signal('');
  readonly descDirty = signal(false);

  readonly typeOptions = computed(() =>
    this.metadata.types().map((t) => ({ label: t.name, value: t.id })),
  );
  readonly priorityOptions = computed(() =>
    this.metadata.priorities().map((p) => ({ label: p.name, value: p.id })),
  );
  readonly userOptions = computed(() =>
    this.metadata.activeUsers().map((u) => ({ label: this.metadata.userDisplayName(u), value: u.id })),
  );
  readonly versionOptions = computed(() =>
    this.store.versions().map((v) => ({ label: v.name, value: v.id })),
  );
  readonly categoryOptions = computed(() =>
    this.store.categories().map((c) => ({ label: c.name, value: c.id })),
  );
  readonly applicableCustomFields = computed(() => {
    const cur = this._wp();
    if (!cur) {
      return [];
    }
    return this.metadata.customFieldsFor(cur.project_id, cur.type_id);
  });

  constructor() {
    effect(() => {
      void this.transloco.langChanges$;
    });
  }

  canEdit(): boolean {
    const cur = this._wp();
    if (!cur) {
      return false;
    }
    if (this.auth.isAdmin()) {
      return true;
    }
    if (cur.status_is_readonly) {
      return false;
    }
    return this.projectCtx.hasPermissionForProject(cur.project_id, 'edit_work_packages');
  }

  canAssign(): boolean {
    const cur = this._wp();
    if (!cur) {
      return false;
    }
    return (
      this.auth.isAdmin() ||
      this.projectCtx.hasPermissionForProject(cur.project_id, 'assign_work_packages')
    );
  }

  canEditCustomField(cf: CustomFieldDto): boolean {
    if (!this.canEdit()) {
      return false;
    }
    if (this.auth.isAdmin()) {
      return true;
    }
    return cf.editable && !cf.admin_only;
  }

  customValue(cf: CustomFieldDto): unknown {
    const cur = this._wp();
    return cur?.custom_data?.[cf.field_key] ?? null;
  }

  customValueString(cf: CustomFieldDto): string {
    const val = this.customValue(cf);
    return val == null ? '' : String(val);
  }

  customValueNumber(cf: CustomFieldDto): number | null {
    const val = this.customValue(cf);
    if (val === null || val === undefined || val === '') {
      return null;
    }
    const n = Number(val);
    return Number.isFinite(n) ? n : null;
  }

  isMultiListSelected(cf: CustomFieldDto, val: string): boolean {
    const cur = this.customValue(cf);
    return Array.isArray(cur) && cur.includes(val);
  }

  toggleMultiList(cf: CustomFieldDto, val: string, checked: boolean, model?: NgModel): void {
    const cur = this.customValue(cf);
    const arr = Array.isArray(cur) ? [...(cur as string[])] : [];
    const next = checked ? Array.from(new Set([...arr, val])) : arr.filter((x) => x !== val);
    void this.saveCustomField(cf, next, model, undefined, val);
  }

  parseIntVal(raw: string): number {
    return Number.parseInt(raw, 10);
  }

  async saveField(
    patch: Omit<UpdateWorkPackageRequest, 'lock_version'>,
    model?: NgModel,
    fieldKey?: keyof WorkPackageDetailResponse,
    domEl?: HTMLInputElement | HTMLTextAreaElement,
  ): Promise<void> {
    const cur = this._wp();
    if (!cur) {
      return;
    }
    const res = await this.store.patchWorkPackage(cur.id, { ...patch, lock_version: cur.lock_version });
    if (!res && model && fieldKey) {
      const latest = this.store.detail();
      const rawVal = (latest ?? cur)[fieldKey];
      const resetVal =
        fieldKey === 'start_date' || fieldKey === 'due_date' ? (rawVal ?? '') : rawVal;
      this.resetNgModel(model, resetVal, domEl);
    }
  }

  async saveNumberField(
    key: 'estimated_hours' | 'remaining_hours',
    raw: string,
    model?: NgModel,
    domEl?: HTMLInputElement,
  ): Promise<void> {
    const val = raw === '' ? null : Number(raw);
    await this.saveField({ [key]: val }, model, key, domEl);
  }

  async saveIntField(
    key: 'done_ratio' | 'story_points' | 'parent_id',
    raw: string,
    model?: NgModel,
    domEl?: HTMLInputElement,
  ): Promise<void> {
    const val = raw === '' ? null : Number.parseInt(raw, 10);
    if (key === 'done_ratio') {
      await this.saveField({ done_ratio: val ?? 0 }, model, key, domEl);
    } else {
      await this.saveField({ [key]: val }, model, key, domEl);
    }
  }

  async saveDescription(): Promise<void> {
    const cur = this._wp();
    if (!cur) {
      return;
    }
    const res = await this.store.patchWorkPackage(cur.id, {
      description: this.descDraft().trim() || null,
      lock_version: cur.lock_version,
    });
    if (res) {
      this.descDirty.set(false);
    }
  }

  async saveCustomField(
    cf: CustomFieldDto,
    val: unknown,
    model?: NgModel,
    domEl?: HTMLInputElement | HTMLTextAreaElement,
    multiOptionValue?: string,
  ): Promise<void> {
    const cur = this._wp();
    if (!cur) {
      return;
    }
    const res = await this.store.patchWorkPackage(cur.id, {
      custom_data: { [cf.field_key]: val },
      lock_version: cur.lock_version,
    });
    if (!res && model) {
      const latest = this.store.detail() ?? cur;
      const serverVal = latest.custom_data?.[cf.field_key] ?? null;
      let resetVal: unknown = serverVal;
      if (cf.field_format === 'bool') {
        resetVal = !!serverVal;
      } else if (cf.field_format === 'list' && cf.multi_value && multiOptionValue !== undefined) {
        resetVal = Array.isArray(serverVal) && serverVal.includes(multiOptionValue);
      } else if (cf.field_format === 'list' && !cf.multi_value) {
        resetVal = serverVal ?? '';
      } else if (
        cf.field_format === 'string' ||
        cf.field_format === 'text' ||
        cf.field_format === 'link' ||
        cf.field_format === 'date' ||
        cf.field_format === 'datetime'
      ) {
        resetVal = serverVal == null ? '' : String(serverVal);
      } else if (cf.field_format === 'user' || cf.field_format === 'version') {
        const n = serverVal == null || serverVal === '' ? null : Number(serverVal);
        resetVal = n !== null && Number.isFinite(n) ? n : null;
      }
      this.resetNgModel(model, resetVal, domEl);
    }
  }

  private resetNgModel(
    model: NgModel,
    value: unknown,
    domEl?: HTMLInputElement | HTMLTextAreaElement,
  ): void {
    model.control.setValue(value, { emitEvent: false, emitViewToModelChange: false });
    model.viewModel = value;
    if (domEl) {
      domEl.value = value == null ? '' : String(value);
    }
  }
}
