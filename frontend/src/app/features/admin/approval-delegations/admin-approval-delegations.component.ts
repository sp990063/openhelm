import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { AdminUserDto, ApprovalDelegationDto } from '../../../core/models/admin.models';
import { ProjectDto } from '../../../core/models/shell.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-approval-delegations',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    CheckboxModule,
    DialogModule,
    InputTextModule,
    SelectModule,
    TableModule,
    TagModule,
  ],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.DELEGATIONS_TITLE' | transloco }}</h1>
        <p-button [label]="'ADMIN.DELEGATION_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="flex flex-wrap items-center gap-4 rounded-lg border border-slate-200 bg-white p-3">
        <p-select
          [options]="users()"
          optionLabel="login"
          optionValue="id"
          [showClear]="true"
          [filter]="true"
          [placeholder]="'ADMIN.DELEGATION_DELEGATOR' | transloco"
          [ngModel]="filterDelegatorId()"
          (ngModelChange)="filterDelegatorId.set($event); loadDelegations()"
          styleClass="w-56"
        />
        <div class="flex items-center gap-2">
          <p-checkbox
            [binary]="true"
            [ngModel]="activeOnly()"
            (ngModelChange)="activeOnly.set($event); loadDelegations()"
            inputId="del-active-only"
          />
          <label for="del-active-only" class="text-sm">{{ 'ADMIN.DELEGATION_ACTIVE_ONLY' | transloco }}</label>
        </div>
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="delegations()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'ADMIN.DELEGATION_DELEGATOR' | transloco }}</th>
              <th>{{ 'ADMIN.DELEGATION_DELEGATE' | transloco }}</th>
              <th>{{ 'ADMIN.DELEGATION_PROJECT' | transloco }}</th>
              <th>{{ 'ADMIN.DELEGATION_VALID_FROM' | transloco }}</th>
              <th>{{ 'ADMIN.DELEGATION_VALID_UNTIL' | transloco }}</th>
              <th>{{ 'ADMIN.DELEGATION_REASON' | transloco }}</th>
              <th>{{ 'COMMON.STATUS' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-d>
            <tr>
              <td class="font-medium">{{ d.delegator_login || d.delegator_id }}</td>
              <td class="font-medium">{{ d.delegate_login || d.delegate_id }}</td>
              <td class="text-xs">{{ d.project_id ? projectName(d.project_id) : ('COMMON.ALL' | transloco) }}</td>
              <td class="text-xs font-mono">{{ d.valid_from | date: 'short' }}</td>
              <td class="text-xs font-mono">{{ d.valid_until | date: 'short' }}</td>
              <td class="text-xs">{{ d.reason || '-' }}</td>
              <td>
                <p-tag [value]="d.active ? ('COMMON.ACTIVE' | transloco) : ('COMMON.INACTIVE' | transloco)" [severity]="d.active ? 'success' : 'secondary'" />
              </td>
              <td>
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" (onClick)="deleteDelegation(d.id)" />
              </td>
            </tr>
          </ng-template>
          <ng-template #emptymessage>
            <tr>
              <td colspan="8" class="py-6 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-dialog [(visible)]="dialogOpen" [modal]="true" [header]="'ADMIN.DELEGATION_NEW' | transloco" [style]="{ width: '30rem' }">
      <form (ngSubmit)="createDelegation()" class="space-y-3">
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.DELEGATION_DELEGATOR' | transloco }}</label>
          <p-select
            [options]="users()"
            optionLabel="login"
            optionValue="id"
            [filter]="true"
            [ngModel]="formDelegatorId()"
            (ngModelChange)="formDelegatorId.set($event)"
            name="delegator_id"
            styleClass="w-full"
          />
        </div>
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.DELEGATION_DELEGATE' | transloco }}</label>
          <p-select
            [options]="users()"
            optionLabel="login"
            optionValue="id"
            [filter]="true"
            [ngModel]="formDelegateId()"
            (ngModelChange)="formDelegateId.set($event)"
            name="delegate_id"
            styleClass="w-full"
          />
        </div>
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.DELEGATION_PROJECT' | transloco }}</label>
          <p-select
            [options]="projects()"
            optionLabel="name"
            optionValue="id"
            [showClear]="true"
            [ngModel]="formProjectId()"
            (ngModelChange)="formProjectId.set($event)"
            name="project_id"
            styleClass="w-full"
          />
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.DELEGATION_VALID_FROM' | transloco }}</label>
            <input pInputText type="datetime-local" name="valid_from" [ngModel]="formValidFrom()" (ngModelChange)="formValidFrom.set($event)" class="w-full" required />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.DELEGATION_VALID_UNTIL' | transloco }}</label>
            <input pInputText type="datetime-local" name="valid_until" [ngModel]="formValidUntil()" (ngModelChange)="formValidUntil.set($event)" class="w-full" required />
          </div>
        </div>
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.DELEGATION_REASON' | transloco }}</label>
          <input pInputText name="reason" [ngModel]="formReason()" (ngModelChange)="formReason.set($event)" class="w-full" />
        </div>
        <div class="flex justify-end gap-2 pt-3">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="dialogOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.CREATE' | transloco" />
        </div>
      </form>
    </p-dialog>
  `,
})
export class AdminApprovalDelegationsComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly delegations = signal<ApprovalDelegationDto[]>([]);
  readonly users = signal<AdminUserDto[]>([]);
  readonly projects = signal<ProjectDto[]>([]);
  readonly loading = signal(false);

  readonly filterDelegatorId = signal<number | null>(null);
  readonly activeOnly = signal(false);

  readonly dialogOpen = signal(false);
  readonly formDelegatorId = signal<number | null>(null);
  readonly formDelegateId = signal<number | null>(null);
  readonly formProjectId = signal<number | null>(null);
  readonly formValidFrom = signal('');
  readonly formValidUntil = signal('');
  readonly formReason = signal('');

  ngOnInit(): void {
    void this.loadAll();
  }

  private async loadAll(): Promise<void> {
    const [uRes, pRes] = await Promise.all([
      firstValueFrom(this.adminApi.listUsers({ page_size: 200 })),
      firstValueFrom(this.adminApi.listProjects()),
    ]);
    this.users.set(uRes.items);
    this.projects.set(pRes);
    await this.loadDelegations();
  }

  async loadDelegations(): Promise<void> {
    this.loading.set(true);
    try {
      const list = await firstValueFrom(
        this.adminApi.listDelegations({
          delegator_id: this.filterDelegatorId() ?? undefined,
          active_only: this.activeOnly() ? true : undefined,
        }),
      );
      this.delegations.set(list);
    } finally {
      this.loading.set(false);
    }
  }

  projectName(id: number): string {
    return this.projects().find((p) => p.id === id)?.name ?? `#${id}`;
  }

  openCreate(): void {
    const now = new Date();
    const nextWeek = new Date(now.getTime() + 7 * 86400_000);
    this.formDelegatorId.set(null);
    this.formDelegateId.set(null);
    this.formProjectId.set(null);
    this.formValidFrom.set(now.toISOString().slice(0, 16));
    this.formValidUntil.set(nextWeek.toISOString().slice(0, 16));
    this.formReason.set('');
    this.dialogOpen.set(true);
  }

  async createDelegation(): Promise<void> {
    const delegator = this.formDelegatorId();
    const delegate = this.formDelegateId();
    if (!delegator || !delegate) {
      return;
    }
    try {
      await firstValueFrom(
        this.adminApi.createDelegation({
          delegator_id: delegator,
          delegate_id: delegate,
          project_id: this.formProjectId() ?? undefined,
          valid_from: new Date(this.formValidFrom()).toISOString(),
          valid_until: new Date(this.formValidUntil()).toISOString(),
          reason: this.formReason().trim() || undefined,
        }),
      );
      this.dialogOpen.set(false);
      await this.loadDelegations();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.CREATED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteDelegation(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteDelegation(id));
      await this.loadDelegations();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
