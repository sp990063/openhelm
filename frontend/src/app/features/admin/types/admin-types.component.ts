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
import { WpTypeDto } from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-types',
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
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.TYPES_TITLE' | transloco }}</h1>
        <p-button [label]="'ADMIN.TYPE_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="types()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.POSITION' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'COMMON.COLOR' | transloco }}</th>
              <th>{{ 'ADMIN.TYPE_IS_DEFAULT' | transloco }}</th>
              <th>{{ 'ADMIN.TYPE_IS_MILESTONE' | transloco }}</th>
              <th>{{ 'ADMIN.TYPE_IS_IN_ROADMAP' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-t>
            <tr>
              <td>{{ t.position }}</td>
              <td class="font-medium">{{ t.name }}</td>
              <td>
                <span class="inline-flex items-center gap-1.5 text-xs font-mono">
                  <span class="inline-block h-3.5 w-3.5 rounded border border-slate-300" [style.background-color]="t.color"></span>
                  {{ t.color }}
                </span>
              </td>
              <td>@if (t.is_default) { <p-tag [value]="'COMMON.YES' | transloco" severity="success" /> }</td>
              <td>@if (t.is_milestone) { <p-tag [value]="'COMMON.YES' | transloco" severity="info" /> }</td>
              <td>@if (t.is_in_roadmap) { <p-tag [value]="'COMMON.YES' | transloco" severity="secondary" /> }</td>
              <td class="whitespace-nowrap space-x-1">
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(t)" />
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" (onClick)="deleteType(t.id)" />
              </td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-dialog [(visible)]="dialogOpen" [modal]="true" [header]="editingId() ? ('ADMIN.TYPE_EDIT' | transloco) : ('ADMIN.TYPE_NEW' | transloco)" [style]="{ width: '28rem' }">
      <form (ngSubmit)="saveType()" class="space-y-3">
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
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'COMMON.DESCRIPTION' | transloco }}</label>
          <input pInputText name="description" [ngModel]="formDescription()" (ngModelChange)="formDescription.set($event)" class="w-full" />
        </div>
        <div class="space-y-2 pt-1">
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formIsDefault()" (ngModelChange)="formIsDefault.set($event)" name="is_default" />
            <span>{{ 'ADMIN.TYPE_IS_DEFAULT' | transloco }}</span>
          </label>
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formIsMilestone()" (ngModelChange)="formIsMilestone.set($event)" name="is_milestone" />
            <span>{{ 'ADMIN.TYPE_IS_MILESTONE' | transloco }}</span>
          </label>
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formIsInRoadmap()" (ngModelChange)="formIsInRoadmap.set($event)" name="is_in_roadmap" />
            <span>{{ 'ADMIN.TYPE_IS_IN_ROADMAP' | transloco }}</span>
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
export class AdminTypesComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly types = signal<WpTypeDto[]>([]);
  readonly loading = signal(false);
  readonly dialogOpen = signal(false);
  readonly editingId = signal<number | null>(null);

  readonly formName = signal('');
  readonly formColor = signal('#1A67A3');
  readonly formPosition = signal(10);
  readonly formDescription = signal('');
  readonly formIsDefault = signal(false);
  readonly formIsMilestone = signal(false);
  readonly formIsInRoadmap = signal(true);

  ngOnInit(): void {
    void this.loadTypes();
  }

  async loadTypes(): Promise<void> {
    this.loading.set(true);
    try {
      const list = await firstValueFrom(this.adminApi.listTypes());
      this.types.set([...list].sort((a, b) => a.position - b.position));
    } finally {
      this.loading.set(false);
    }
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formName.set('');
    this.formColor.set('#1A67A3');
    this.formPosition.set(10);
    this.formDescription.set('');
    this.formIsDefault.set(false);
    this.formIsMilestone.set(false);
    this.formIsInRoadmap.set(true);
    this.dialogOpen.set(true);
  }

  openEdit(t: WpTypeDto): void {
    this.editingId.set(t.id);
    this.formName.set(t.name);
    this.formColor.set(t.color || '#1A67A3');
    this.formPosition.set(t.position);
    this.formDescription.set(t.description ?? '');
    this.formIsDefault.set(t.is_default);
    this.formIsMilestone.set(t.is_milestone);
    this.formIsInRoadmap.set(t.is_in_roadmap);
    this.dialogOpen.set(true);
  }

  async saveType(): Promise<void> {
    try {
      const id = this.editingId();
      const desc = this.formDescription().trim();
      if (id === null) {
        await firstValueFrom(
          this.adminApi.createType({
            name: this.formName().trim(),
            color: this.formColor(),
            position: this.formPosition(),
            description: desc || undefined,
            is_default: this.formIsDefault(),
            is_milestone: this.formIsMilestone(),
            is_in_roadmap: this.formIsInRoadmap(),
          }),
        );
      } else {
        await firstValueFrom(
          this.adminApi.updateType(id, {
            name: this.formName().trim(),
            color: this.formColor(),
            position: this.formPosition(),
            description: desc || null,
            is_default: this.formIsDefault(),
            is_milestone: this.formIsMilestone(),
            is_in_roadmap: this.formIsInRoadmap(),
          }),
        );
      }
      this.dialogOpen.set(false);
      await this.loadTypes();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteType(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteType(id));
      await this.loadTypes();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
