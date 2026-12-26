import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputNumberModule } from '@openng/optimus-ui/inputnumber';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { StatusCategory, WpStatusDto } from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-statuses',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    CheckboxModule,
    DialogModule,
    InputNumberModule,
    InputTextModule,
    SelectModule,
    TableModule,
    TagModule,
  ],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.STATUSES_TITLE' | transloco }}</h1>
        <p-button [label]="'ADMIN.STATUS_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="statuses()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.POSITION' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'COMMON.COLOR' | transloco }}</th>
              <th>{{ 'ADMIN.STATUS_CATEGORY' | transloco }}</th>
              <th>{{ 'ADMIN.STATUS_DONE_RATIO' | transloco }}</th>
              <th>{{ 'ADMIN.STATUS_IS_CLOSED' | transloco }}</th>
              <th>{{ 'ADMIN.STATUS_IS_READONLY' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-s>
            <tr>
              <td>{{ s.position }}</td>
              <td class="font-medium">
                {{ s.name }}
                @if (s.is_default) { <p-tag [value]="'COMMON.DEFAULT' | transloco" severity="success" styleClass="ml-1" /> }
              </td>
              <td>
                <span class="inline-flex items-center gap-1.5 text-xs font-mono">
                  <span class="inline-block h-3.5 w-3.5 rounded border border-slate-300" [style.background-color]="s.color"></span>
                  {{ s.color }}
                </span>
              </td>
              <td class="text-xs font-mono">{{ s.category }}</td>
              <td>{{ s.default_done_ratio }}%</td>
              <td>@if (s.is_closed) { <p-tag [value]="'COMMON.YES' | transloco" severity="secondary" /> }</td>
              <td>@if (s.is_readonly) { <p-tag [value]="'COMMON.YES' | transloco" severity="warn" /> }</td>
              <td class="whitespace-nowrap space-x-1">
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(s)" />
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" (onClick)="deleteStatus(s.id)" />
              </td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-dialog [(visible)]="dialogOpen" [modal]="true" [header]="editingId() ? ('ADMIN.STATUS_EDIT' | transloco) : ('ADMIN.STATUS_NEW' | transloco)" [style]="{ width: '30rem' }">
      <form (ngSubmit)="saveStatus()" class="space-y-3">
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'COMMON.NAME' | transloco }}</label>
          <input pInputText name="name" [ngModel]="formName()" (ngModelChange)="formName.set($event)" class="w-full" required />
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.COLOR' | transloco }}</label>
            <div class="flex items-center gap-2">
              <input type="color" name="color_picker" [ngModel]="formColor()" (ngModelChange)="formColor.set($event)" class="h-9 w-12 cursor-pointer rounded border border-slate-300" />
              <input pInputText name="color" [ngModel]="formColor()" (ngModelChange)="formColor.set($event)" class="w-full font-mono text-xs" />
            </div>
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.POSITION' | transloco }}</label>
            <p-inputnumber [ngModel]="formPosition()" (ngModelChange)="formPosition.set($event)" name="position" styleClass="w-full" />
          </div>
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.STATUS_CATEGORY' | transloco }}</label>
            <p-select
              [options]="categories"
              [ngModel]="formCategory()"
              (ngModelChange)="formCategory.set($event)"
              name="category"
              styleClass="w-full"
            />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.STATUS_DONE_RATIO' | transloco }}</label>
            <p-inputnumber [ngModel]="formDoneRatio()" (ngModelChange)="formDoneRatio.set($event)" [min]="0" [max]="100" name="done_ratio" styleClass="w-full" />
          </div>
        </div>
        <div class="space-y-2 pt-1">
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formIsDefault()" (ngModelChange)="formIsDefault.set($event)" name="is_default" />
            <span>{{ 'COMMON.DEFAULT' | transloco }}</span>
          </label>
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formIsClosed()" (ngModelChange)="formIsClosed.set($event)" name="is_closed" />
            <span>{{ 'ADMIN.STATUS_IS_CLOSED' | transloco }}</span>
          </label>
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formIsReadonly()" (ngModelChange)="formIsReadonly.set($event)" name="is_readonly" />
            <span>{{ 'ADMIN.STATUS_IS_READONLY' | transloco }}</span>
          </label>
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formExcludedFromTotals()" (ngModelChange)="formExcludedFromTotals.set($event)" name="excluded_from_totals" />
            <span>{{ 'ADMIN.STATUS_EXCLUDED_TOTALS' | transloco }}</span>
          </label>
        </div>
        <div class="flex justify-end gap-2 pt-3">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="dialogOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.SAVE' | transloco" />
        </div>
      </form>
    </p-dialog>
  `,
})
export class AdminStatusesComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly statuses = signal<WpStatusDto[]>([]);
  readonly loading = signal(false);
  readonly dialogOpen = signal(false);
  readonly editingId = signal<number | null>(null);
  readonly categories: StatusCategory[] = ['to_do', 'in_progress', 'closed'];

  readonly formName = signal('');
  readonly formColor = signal('#1A67A3');
  readonly formPosition = signal(10);
  readonly formCategory = signal<StatusCategory>('in_progress');
  readonly formDoneRatio = signal(0);
  readonly formIsDefault = signal(false);
  readonly formIsClosed = signal(false);
  readonly formIsReadonly = signal(false);
  readonly formExcludedFromTotals = signal(false);

  ngOnInit(): void {
    void this.loadStatuses();
  }

  async loadStatuses(): Promise<void> {
    this.loading.set(true);
    try {
      const list = await firstValueFrom(this.adminApi.listStatuses());
      this.statuses.set([...list].sort((a, b) => a.position - b.position));
    } finally {
      this.loading.set(false);
    }
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formName.set('');
    this.formColor.set('#1A67A3');
    this.formPosition.set(10);
    this.formCategory.set('in_progress');
    this.formDoneRatio.set(0);
    this.formIsDefault.set(false);
    this.formIsClosed.set(false);
    this.formIsReadonly.set(false);
    this.formExcludedFromTotals.set(false);
    this.dialogOpen.set(true);
  }

  openEdit(s: WpStatusDto): void {
    this.editingId.set(s.id);
    this.formName.set(s.name);
    this.formColor.set(s.color || '#1A67A3');
    this.formPosition.set(s.position);
    this.formCategory.set(s.category);
    this.formDoneRatio.set(s.default_done_ratio);
    this.formIsDefault.set(s.is_default);
    this.formIsClosed.set(s.is_closed);
    this.formIsReadonly.set(s.is_readonly);
    this.formExcludedFromTotals.set(s.excluded_from_totals);
    this.dialogOpen.set(true);
  }

  async saveStatus(): Promise<void> {
    const payload = {
      name: this.formName().trim(),
      color: this.formColor(),
      position: this.formPosition(),
      category: this.formCategory(),
      default_done_ratio: this.formDoneRatio(),
      is_default: this.formIsDefault(),
      is_closed: this.formIsClosed(),
      is_readonly: this.formIsReadonly(),
      excluded_from_totals: this.formExcludedFromTotals(),
    };
    try {
      const id = this.editingId();
      if (id === null) {
        await firstValueFrom(this.adminApi.createStatus(payload));
      } else {
        await firstValueFrom(this.adminApi.updateStatus(id, payload));
      }
      this.dialogOpen.set(false);
      await this.loadStatuses();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteStatus(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteStatus(id));
      await this.loadStatuses();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
