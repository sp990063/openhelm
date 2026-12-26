import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { DrawerModule } from '@openng/optimus-ui/drawer';
import { InputNumberModule } from '@openng/optimus-ui/inputnumber';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { MultiSelectModule } from '@openng/optimus-ui/multiselect';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import {
  CustomFieldDto,
  CustomFieldFormat,
  CustomFieldOptionDto,
  CustomFieldTarget,
  WpTypeDto,
} from '../../../core/models/admin.models';
import { ProjectDto } from '../../../core/models/shell.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-custom-fields',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    CheckboxModule,
    DrawerModule,
    InputNumberModule,
    InputTextModule,
    MultiSelectModule,
    SelectModule,
    TableModule,
    TagModule,
  ],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.CF_TITLE' | transloco }}</h1>
        <p-button [label]="'ADMIN.CF_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="fields()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.POSITION' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'ADMIN.CF_KEY' | transloco }}</th>
              <th>{{ 'ADMIN.CF_TARGET' | transloco }}</th>
              <th>{{ 'ADMIN.CF_FORMAT' | transloco }}</th>
              <th>{{ 'ADMIN.CF_REQUIRED' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-f>
            <tr>
              <td>{{ f.position }}</td>
              <td class="font-medium">{{ f.name }}</td>
              <td class="font-mono text-xs">{{ f.field_key }}</td>
              <td class="text-xs">{{ f.customized_type }}</td>
              <td><p-tag [value]="f.field_format" severity="info" /></td>
              <td>@if (f.is_required) { <p-tag [value]="'COMMON.YES' | transloco" severity="warn" /> }</td>
              <td class="whitespace-nowrap space-x-1">
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(f)" />
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" (onClick)="deleteField(f.id)" />
              </td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-drawer [(visible)]="drawerOpen" position="right" [header]="editingId() ? ('ADMIN.CF_EDIT' | transloco) : ('ADMIN.CF_NEW' | transloco)" styleClass="w-full sm:w-[540px]">
      <form (ngSubmit)="saveField()" class="space-y-4">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.NAME' | transloco }}</label>
            <input pInputText name="name" [ngModel]="formName()" (ngModelChange)="formName.set($event)" class="w-full" required />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_KEY' | transloco }}</label>
            <input pInputText name="field_key" [ngModel]="formKey()" (ngModelChange)="formKey.set($event)" [disabled]="!!editingId()" placeholder="auto" class="w-full font-mono text-xs" />
          </div>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_TARGET' | transloco }}</label>
            <p-select [options]="targets" [disabled]="!!editingId()" [ngModel]="formTarget()" (ngModelChange)="formTarget.set($event)" name="target" styleClass="w-full" />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_FORMAT' | transloco }}</label>
            <p-select [options]="formats" [disabled]="!!editingId()" [ngModel]="formFormat()" (ngModelChange)="formFormat.set($event)" name="format" styleClass="w-full" />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.POSITION' | transloco }}</label>
            <p-inputnumber [ngModel]="formPosition()" (ngModelChange)="formPosition.set($event)" name="position" styleClass="w-full" />
          </div>
        </div>

        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_DEFAULT_VALUE' | transloco }}</label>
          <input pInputText name="default_value" [ngModel]="formDefaultValue()" (ngModelChange)="formDefaultValue.set($event)" class="w-full" />
        </div>

        @if (formFormat() === 'list') {
          <div class="rounded border border-slate-200 p-3 space-y-2">
            <div class="flex items-center justify-between">
              <span class="text-xs font-semibold">{{ 'ADMIN.CF_OPTIONS' | transloco }}</span>
              <p-button [label]="'ADMIN.CF_ADD_OPTION' | transloco" size="small" [text]="true" (onClick)="addOption()" />
            </div>
            @for (opt of formOptions(); track $index) {
              <div class="flex items-center gap-2">
                <input pInputText [ngModel]="opt.value" (ngModelChange)="updateOptionValue($index, $event)" [ngModelOptions]="{ standalone: true }" class="flex-1 text-xs" />
                <p-checkbox [binary]="true" [ngModel]="opt.is_default" (ngModelChange)="updateOptionDefault($index, $event)" [ngModelOptions]="{ standalone: true }" />
                <p-button icon="pi pi-times" [text]="true" severity="danger" size="small" (onClick)="removeOption($index)" />
              </div>
            }
          </div>
        }

        @if (formFormat() === 'string' || formFormat() === 'text' || formFormat() === 'link') {
          <div class="grid grid-cols-3 gap-2">
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_MIN_LEN' | transloco }}</label>
              <p-inputnumber [ngModel]="formMinLen()" (ngModelChange)="formMinLen.set($event)" name="min_len" styleClass="w-full" />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_MAX_LEN' | transloco }}</label>
              <p-inputnumber [ngModel]="formMaxLen()" (ngModelChange)="formMaxLen.set($event)" name="max_len" styleClass="w-full" />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_REGEXP' | transloco }}</label>
              <input pInputText name="regexp" [ngModel]="formRegexp()" (ngModelChange)="formRegexp.set($event)" class="w-full font-mono text-xs" />
            </div>
          </div>
        }

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_PROJECTS' | transloco }}</label>
            <p-multiselect [options]="projects()" optionLabel="name" optionValue="id" [ngModel]="formProjectIds()" (ngModelChange)="formProjectIds.set($event)" name="project_ids" styleClass="w-full" />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CF_TYPES' | transloco }}</label>
            <p-multiselect [options]="types()" optionLabel="name" optionValue="id" [ngModel]="formTypeIds()" (ngModelChange)="formTypeIds.set($event)" name="type_ids" styleClass="w-full" />
          </div>
        </div>

        <div class="grid grid-cols-2 gap-2 pt-1 text-sm">
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formRequired()" (ngModelChange)="formRequired.set($event)" name="req" />{{ 'ADMIN.CF_REQUIRED' | transloco }}</label>
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formForAll()" (ngModelChange)="formForAll.set($event)" name="for_all" />{{ 'ADMIN.CF_FOR_ALL' | transloco }}</label>
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formFilter()" (ngModelChange)="formFilter.set($event)" name="filter" />{{ 'ADMIN.CF_FILTER' | transloco }}</label>
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formSearchable()" (ngModelChange)="formSearchable.set($event)" name="search" />{{ 'ADMIN.CF_SEARCHABLE' | transloco }}</label>
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formEditable()" (ngModelChange)="formEditable.set($event)" name="edit" />{{ 'ADMIN.CF_EDITABLE' | transloco }}</label>
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formMultiValue()" (ngModelChange)="formMultiValue.set($event)" name="multi" />{{ 'ADMIN.CF_MULTI_VALUE' | transloco }}</label>
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formAdminOnly()" (ngModelChange)="formAdminOnly.set($event)" name="admin_only" />{{ 'ADMIN.CF_ADMIN_ONLY' | transloco }}</label>
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="drawerOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.SAVE' | transloco" />
        </div>
      </form>
    </p-drawer>
  `,
})
export class AdminCustomFieldsComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly fields = signal<CustomFieldDto[]>([]);
  readonly projects = signal<ProjectDto[]>([]);
  readonly types = signal<WpTypeDto[]>([]);
  readonly loading = signal(false);
  readonly drawerOpen = signal(false);
  readonly editingId = signal<number | null>(null);

  readonly targets: CustomFieldTarget[] = ['WorkPackage', 'Project', 'User', 'Group', 'Version', 'TimeEntry'];
  readonly formats: CustomFieldFormat[] = ['string', 'text', 'link', 'int', 'float', 'list', 'date', 'datetime', 'bool', 'user', 'version'];

  readonly formName = signal('');
  readonly formKey = signal('');
  readonly formTarget = signal<CustomFieldTarget>('WorkPackage');
  readonly formFormat = signal<CustomFieldFormat>('string');
  readonly formPosition = signal(1);
  readonly formDefaultValue = signal('');
  readonly formOptions = signal<CustomFieldOptionDto[]>([]);
  readonly formMinLen = signal<number | null>(null);
  readonly formMaxLen = signal<number | null>(null);
  readonly formRegexp = signal('');
  readonly formProjectIds = signal<number[]>([]);
  readonly formTypeIds = signal<number[]>([]);

  readonly formRequired = signal(false);
  readonly formForAll = signal(false);
  readonly formFilter = signal(true);
  readonly formSearchable = signal(false);
  readonly formEditable = signal(true);
  readonly formMultiValue = signal(false);
  readonly formAdminOnly = signal(false);

  ngOnInit(): void {
    void this.loadAll();
  }

  private async loadAll(): Promise<void> {
    this.loading.set(true);
    try {
      const [cf, pr, tp] = await Promise.all([
        firstValueFrom(this.adminApi.listCustomFields()),
        firstValueFrom(this.adminApi.listProjects()),
        firstValueFrom(this.adminApi.listTypes()),
      ]);
      this.fields.set(cf);
      this.projects.set(pr);
      this.types.set(tp);
    } finally {
      this.loading.set(false);
    }
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formName.set('');
    this.formKey.set('');
    this.formTarget.set('WorkPackage');
    this.formFormat.set('string');
    this.formPosition.set(1);
    this.formDefaultValue.set('');
    this.formOptions.set([]);
    this.formMinLen.set(null);
    this.formMaxLen.set(null);
    this.formRegexp.set('');
    this.formProjectIds.set([]);
    this.formTypeIds.set([]);
    this.formRequired.set(false);
    this.formForAll.set(false);
    this.formFilter.set(true);
    this.formSearchable.set(false);
    this.formEditable.set(true);
    this.formMultiValue.set(false);
    this.formAdminOnly.set(false);
    this.drawerOpen.set(true);
  }

  openEdit(f: CustomFieldDto): void {
    this.editingId.set(f.id);
    this.formName.set(f.name);
    this.formKey.set(f.field_key);
    this.formTarget.set(f.customized_type);
    this.formFormat.set(f.field_format);
    this.formPosition.set(f.position);
    this.formDefaultValue.set(f.default_value ?? '');
    this.formOptions.set(f.options.map((o) => ({ ...o })));
    const s = f.settings ?? {};
    this.formMinLen.set(typeof s['min_length'] === 'number' ? s['min_length'] : null);
    this.formMaxLen.set(typeof s['max_length'] === 'number' ? s['max_length'] : null);
    this.formRegexp.set(typeof s['regexp'] === 'string' ? s['regexp'] : '');
    this.formProjectIds.set([...f.project_ids]);
    this.formTypeIds.set([...f.type_ids]);
    this.formRequired.set(f.is_required);
    this.formForAll.set(f.is_for_all);
    this.formFilter.set(f.is_filter);
    this.formSearchable.set(f.searchable);
    this.formEditable.set(f.editable);
    this.formMultiValue.set(f.multi_value);
    this.formAdminOnly.set(f.admin_only);
    this.drawerOpen.set(true);
  }

  addOption(): void {
    this.formOptions.update((list) => [...list, { value: '', position: list.length + 1, is_default: false }]);
  }

  removeOption(idx: number): void {
    this.formOptions.update((list) => list.filter((_, i) => i !== idx));
  }

  updateOptionValue(idx: number, val: string): void {
    this.formOptions.update((list) => list.map((o, i) => (i === idx ? { ...o, value: val } : o)));
  }

  updateOptionDefault(idx: number, val: boolean): void {
    this.formOptions.update((list) => list.map((o, i) => (i === idx ? { ...o, is_default: val } : o)));
  }

  async saveField(): Promise<void> {
    const settings: Record<string, unknown> = {};
    if (this.formMinLen() !== null) settings['min_length'] = this.formMinLen();
    if (this.formMaxLen() !== null) settings['max_length'] = this.formMaxLen();
    if (this.formRegexp().trim()) settings['regexp'] = this.formRegexp().trim();

    const options =
      this.formFormat() === 'list'
        ? this.formOptions()
            .filter((o) => o.value.trim())
            .map((o, i) => ({ value: o.value.trim(), position: i + 1, is_default: o.is_default }))
        : undefined;

    const id = this.editingId();
    try {
      if (id === null) {
        await firstValueFrom(
          this.adminApi.createCustomField({
            customized_type: this.formTarget(),
            name: this.formName().trim(),
            field_key: this.formKey().trim() || undefined,
            field_format: this.formFormat(),
            position: this.formPosition(),
            default_value: this.formDefaultValue().trim() || null,
            settings,
            options,
            project_ids: this.formProjectIds(),
            type_ids: this.formTypeIds(),
            is_required: this.formRequired(),
            is_for_all: this.formForAll(),
            is_filter: this.formFilter(),
            searchable: this.formSearchable(),
            editable: this.formEditable(),
            multi_value: this.formMultiValue(),
            admin_only: this.formAdminOnly(),
          }),
        );
      } else {
        await firstValueFrom(
          this.adminApi.updateCustomField(id, {
            name: this.formName().trim(),
            position: this.formPosition(),
            default_value: this.formDefaultValue().trim() || null,
            settings,
            options,
            project_ids: this.formProjectIds(),
            type_ids: this.formTypeIds(),
            is_required: this.formRequired(),
            is_for_all: this.formForAll(),
            is_filter: this.formFilter(),
            searchable: this.formSearchable(),
            editable: this.formEditable(),
            multi_value: this.formMultiValue(),
            admin_only: this.formAdminOnly(),
          }),
        );
      }
      this.drawerOpen.set(false);
      await this.loadAll();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteField(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteCustomField(id));
      await this.loadAll();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
