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
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { PriorityDto } from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-priorities',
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
    TableModule,
    TagModule,
  ],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.PRIORITIES_TITLE' | transloco }}</h1>
        <p-button [label]="'ADMIN.PRIORITY_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="priorities()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.POSITION' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'COMMON.COLOR' | transloco }}</th>
              <th>{{ 'COMMON.DEFAULT' | transloco }}</th>
              <th>{{ 'COMMON.ACTIVE' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-p>
            <tr>
              <td>{{ p.position }}</td>
              <td class="font-medium">{{ p.name }}</td>
              <td>
                <span class="inline-flex items-center gap-1.5 text-xs font-mono">
                  <span class="inline-block h-3.5 w-3.5 rounded border border-slate-300" [style.background-color]="p.color"></span>
                  {{ p.color }}
                </span>
              </td>
              <td>@if (p.is_default) { <p-tag [value]="'COMMON.YES' | transloco" severity="success" /> }</td>
              <td><p-tag [value]="p.active ? ('COMMON.ACTIVE' | transloco) : ('COMMON.INACTIVE' | transloco)" [severity]="p.active ? 'info' : 'secondary'" /></td>
              <td class="whitespace-nowrap space-x-1">
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(p)" />
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" (onClick)="deletePriority(p.id)" />
              </td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-dialog [(visible)]="dialogOpen" [modal]="true" [header]="editingId() ? ('ADMIN.PRIORITY_EDIT' | transloco) : ('ADMIN.PRIORITY_NEW' | transloco)" [style]="{ width: '26rem' }">
      <form (ngSubmit)="savePriority()" class="space-y-3">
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
        <div class="space-y-2 pt-1">
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formIsDefault()" (ngModelChange)="formIsDefault.set($event)" name="is_default" />
            <span>{{ 'COMMON.DEFAULT' | transloco }}</span>
          </label>
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formActive()" (ngModelChange)="formActive.set($event)" name="active" />
            <span>{{ 'COMMON.ACTIVE' | transloco }}</span>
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
export class AdminPrioritiesComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly priorities = signal<PriorityDto[]>([]);
  readonly loading = signal(false);
  readonly dialogOpen = signal(false);
  readonly editingId = signal<number | null>(null);

  readonly formName = signal('');
  readonly formColor = signal('#737373');
  readonly formPosition = signal(10);
  readonly formIsDefault = signal(false);
  readonly formActive = signal(true);

  ngOnInit(): void {
    void this.loadPriorities();
  }

  async loadPriorities(): Promise<void> {
    this.loading.set(true);
    try {
      const list = await firstValueFrom(this.adminApi.listPriorities());
      this.priorities.set([...list].sort((a, b) => a.position - b.position));
    } finally {
      this.loading.set(false);
    }
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formName.set('');
    this.formColor.set('#737373');
    this.formPosition.set(10);
    this.formIsDefault.set(false);
    this.formActive.set(true);
    this.dialogOpen.set(true);
  }

  openEdit(p: PriorityDto): void {
    this.editingId.set(p.id);
    this.formName.set(p.name);
    this.formColor.set(p.color || '#737373');
    this.formPosition.set(p.position);
    this.formIsDefault.set(p.is_default);
    this.formActive.set(p.active);
    this.dialogOpen.set(true);
  }

  async savePriority(): Promise<void> {
    const payload = {
      name: this.formName().trim(),
      color: this.formColor(),
      position: this.formPosition(),
      is_default: this.formIsDefault(),
      active: this.formActive(),
    };
    try {
      const id = this.editingId();
      if (id === null) {
        await firstValueFrom(this.adminApi.createPriority(payload));
      } else {
        await firstValueFrom(this.adminApi.updatePriority(id, payload));
      }
      this.dialogOpen.set(false);
      await this.loadPriorities();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deletePriority(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deletePriority(id));
      await this.loadPriorities();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
