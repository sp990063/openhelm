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
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import {
  AdminUserDto,
  CustomActionDto,
  PriorityDto,
  RoleDto,
  WpStatusDto,
  WpTypeDto,
} from '../../../core/models/admin.models';
import { ProjectDto } from '../../../core/models/shell.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-custom-actions',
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
    TextareaModule,
  ],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.CA_TITLE' | transloco }}</h1>
          <p class="text-sm text-slate-500">{{ 'ADMIN.CA_SUBTITLE' | transloco }}</p>
        </div>
        <p-button
          [label]="'ADMIN.CA_NEW' | transloco"
          icon="pi pi-plus"
          data-testid="ca-new-btn"
          (onClick)="openCreate()"
        />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="actions()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.POSITION' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'COMMON.DESCRIPTION' | transloco }}</th>
              <th>{{ 'ADMIN.CA_CONDITIONS' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-ca>
            <tr>
              <td class="font-mono text-xs">{{ ca.position }}</td>
              <td class="font-medium">{{ ca.name }}</td>
              <td class="text-xs text-slate-600">{{ ca.description || '—' }}</td>
              <td class="text-xs space-x-1">
                @if (ca.conditions?.project_ids?.length) {
                  <p-tag [value]="'P:' + ca.conditions.project_ids.length" severity="info" />
                }
                @if (ca.conditions?.role_ids?.length) {
                  <p-tag [value]="'R:' + ca.conditions.role_ids.length" severity="warn" />
                }
                @if (ca.conditions?.type_ids?.length) {
                  <p-tag [value]="'T:' + ca.conditions.type_ids.length" severity="secondary" />
                }
                @if (ca.conditions?.status_ids?.length) {
                  <p-tag [value]="'S:' + ca.conditions.status_ids.length" severity="success" />
                }
                @if (!ca.conditions?.project_ids?.length && !ca.conditions?.role_ids?.length && !ca.conditions?.type_ids?.length && !ca.conditions?.status_ids?.length) {
                  <span class="text-slate-400">{{ 'COMMON.ALL' | transloco }}</span>
                }
              </td>
              <td class="whitespace-nowrap space-x-1">
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(ca)" />
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" (onClick)="deleteAction(ca.id)" />
              </td>
            </tr>
          </ng-template>
          <ng-template #emptymessage>
            <tr>
              <td colspan="5" class="text-center text-xs text-slate-500 py-6">{{ 'COMMON.NO_DATA' | transloco }}</td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-drawer
      [(visible)]="drawerOpen"
      position="right"
      [header]="editingId() ? ('ADMIN.CA_EDIT' | transloco) : ('ADMIN.CA_NEW' | transloco)"
      styleClass="w-full sm:w-[560px]"
    >
      <form (ngSubmit)="save()" class="space-y-4">
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div class="sm:col-span-2">
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.NAME' | transloco }}</label>
            <input
              pInputText
              name="ca_name"
              data-testid="ca-name-input"
              [ngModel]="formName()"
              (ngModelChange)="formName.set($event)"
              class="w-full"
              required
            />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.POSITION' | transloco }}</label>
            <p-inputnumber [ngModel]="formPosition()" (ngModelChange)="formPosition.set($event ?? 0)" name="ca_pos" styleClass="w-full" />
          </div>
        </div>

        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'COMMON.DESCRIPTION' | transloco }}</label>
          <input
            pInputText
            name="ca_desc"
            [ngModel]="formDescription()"
            (ngModelChange)="formDescription.set($event)"
            class="w-full"
          />
        </div>

        <!-- Conditions -->
        <div class="rounded border border-slate-200 p-3 space-y-3">
          <div class="text-xs font-semibold uppercase tracking-wide text-slate-600">
            {{ 'ADMIN.CA_CONDITIONS' | transloco }}
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CA_COND_PROJECTS' | transloco }}</label>
              <p-multiselect
                [options]="projects()"
                optionLabel="name"
                optionValue="id"
                [ngModel]="condProjectIds()"
                (ngModelChange)="condProjectIds.set($event ?? [])"
                name="cond_projects"
                styleClass="w-full"
                [placeholder]="'COMMON.ALL' | transloco"
                appendTo="body"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CA_COND_ROLES' | transloco }}</label>
              <p-multiselect
                [options]="roles()"
                optionLabel="name"
                optionValue="id"
                [ngModel]="condRoleIds()"
                (ngModelChange)="condRoleIds.set($event ?? [])"
                name="cond_roles"
                styleClass="w-full"
                [placeholder]="'COMMON.ALL' | transloco"
                appendTo="body"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CA_COND_TYPES' | transloco }}</label>
              <p-multiselect
                [options]="types()"
                optionLabel="name"
                optionValue="id"
                [ngModel]="condTypeIds()"
                (ngModelChange)="condTypeIds.set($event ?? [])"
                name="cond_types"
                styleClass="w-full"
                [placeholder]="'COMMON.ALL' | transloco"
                appendTo="body"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CA_COND_STATUSES' | transloco }}</label>
              <p-multiselect
                [options]="statuses()"
                optionLabel="name"
                optionValue="id"
                [ngModel]="condStatusIds()"
                (ngModelChange)="condStatusIds.set($event ?? [])"
                name="cond_statuses"
                styleClass="w-full"
                [placeholder]="'COMMON.ALL' | transloco"
                appendTo="body"
              />
            </div>
          </div>
        </div>

        <!-- Actions -->
        <div class="rounded border border-slate-200 p-3 space-y-3">
          <div class="text-xs font-semibold uppercase tracking-wide text-slate-600">
            {{ 'ADMIN.CA_ACTIONS' | transloco }}
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'COMMON.STATUS' | transloco }}</label>
              <p-select
                [options]="statuses()"
                optionLabel="name"
                optionValue="id"
                [showClear]="true"
                [ngModel]="actStatusId()"
                (ngModelChange)="actStatusId.set($event ?? null)"
                name="act_status"
                styleClass="w-full"
                [placeholder]="'COMMON.NONE' | transloco"
                appendTo="body"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'WP.TYPE' | transloco }}</label>
              <p-select
                [options]="types()"
                optionLabel="name"
                optionValue="id"
                [showClear]="true"
                [ngModel]="actTypeId()"
                (ngModelChange)="actTypeId.set($event ?? null)"
                name="act_type"
                styleClass="w-full"
                [placeholder]="'COMMON.NONE' | transloco"
                appendTo="body"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'WP.PRIORITY' | transloco }}</label>
              <p-select
                [options]="priorities()"
                optionLabel="name"
                optionValue="id"
                [showClear]="true"
                [ngModel]="actPriorityId()"
                (ngModelChange)="actPriorityId.set($event ?? null)"
                name="act_priority"
                styleClass="w-full"
                [placeholder]="'COMMON.NONE' | transloco"
                appendTo="body"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'WP.ASSIGNEE' | transloco }}</label>
              <p-select
                [options]="users()"
                optionLabel="login"
                optionValue="id"
                [showClear]="true"
                [ngModel]="actAssignedToId()"
                (ngModelChange)="actAssignedToId.set($event ?? null)"
                name="act_assignee"
                styleClass="w-full"
                [placeholder]="'COMMON.NONE' | transloco"
                appendTo="body"
              />
            </div>
          </div>

          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.CA_COMMENT' | transloco }}</label>
            <textarea
              pTextarea
              name="act_comment"
              rows="2"
              [ngModel]="actComment()"
              (ngModelChange)="actComment.set($event)"
              class="w-full text-sm"
            ></textarea>
          </div>

          <label class="flex items-center gap-2 text-xs">
            <p-checkbox [binary]="true" [ngModel]="actIsInternal()" (ngModelChange)="actIsInternal.set($event)" name="act_internal" />
            <span>{{ 'WP.INTERNAL_COMMENT' | transloco }}</span>
          </label>
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="drawerOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.SAVE' | transloco" data-testid="ca-save-btn" />
        </div>
      </form>
    </p-drawer>
  `,
})
export class AdminCustomActionsComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly actions = signal<CustomActionDto[]>([]);
  readonly projects = signal<ProjectDto[]>([]);
  readonly roles = signal<RoleDto[]>([]);
  readonly types = signal<WpTypeDto[]>([]);
  readonly statuses = signal<WpStatusDto[]>([]);
  readonly priorities = signal<PriorityDto[]>([]);
  readonly users = signal<AdminUserDto[]>([]);
  readonly loading = signal(false);

  readonly drawerOpen = signal(false);
  readonly editingId = signal<number | null>(null);

  readonly formName = signal('');
  readonly formDescription = signal('');
  readonly formPosition = signal(0);

  readonly condProjectIds = signal<number[]>([]);
  readonly condRoleIds = signal<number[]>([]);
  readonly condTypeIds = signal<number[]>([]);
  readonly condStatusIds = signal<number[]>([]);

  readonly actStatusId = signal<number | null>(null);
  readonly actTypeId = signal<number | null>(null);
  readonly actPriorityId = signal<number | null>(null);
  readonly actAssignedToId = signal<number | null>(null);
  readonly actComment = signal('');
  readonly actIsInternal = signal(false);

  ngOnInit(): void {
    void this.loadAll();
  }

  async loadAll(): Promise<void> {
    this.loading.set(true);
    try {
      const [cas, projs, rls, tps, sts, pris, usrs] = await Promise.all([
        firstValueFrom(this.adminApi.listCustomActions()),
        firstValueFrom(this.adminApi.listProjects()),
        firstValueFrom(this.adminApi.listRoles()),
        firstValueFrom(this.adminApi.listTypes()),
        firstValueFrom(this.adminApi.listStatuses()),
        firstValueFrom(this.adminApi.listPriorities()),
        firstValueFrom(this.adminApi.listUsers({ page: 1, page_size: 200 })),
      ]);
      this.actions.set(cas);
      this.projects.set(projs);
      this.roles.set(rls);
      this.types.set(tps);
      this.statuses.set(sts);
      this.priorities.set(pris);
      this.users.set(usrs.items);
    } finally {
      this.loading.set(false);
    }
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formName.set('');
    this.formDescription.set('');
    this.formPosition.set(this.actions().length + 1);
    this.condProjectIds.set([]);
    this.condRoleIds.set([]);
    this.condTypeIds.set([]);
    this.condStatusIds.set([]);
    this.actStatusId.set(null);
    this.actTypeId.set(null);
    this.actPriorityId.set(null);
    this.actAssignedToId.set(null);
    this.actComment.set('');
    this.actIsInternal.set(false);
    this.drawerOpen.set(true);
  }

  openEdit(ca: CustomActionDto): void {
    this.editingId.set(ca.id);
    this.formName.set(ca.name);
    this.formDescription.set(ca.description ?? '');
    this.formPosition.set(ca.position);
    this.condProjectIds.set(ca.conditions?.project_ids ?? []);
    this.condRoleIds.set(ca.conditions?.role_ids ?? []);
    this.condTypeIds.set(ca.conditions?.type_ids ?? []);
    this.condStatusIds.set(ca.conditions?.status_ids ?? []);
    const act = ca.actions ?? {};
    this.actStatusId.set(typeof act['status_id'] === 'number' ? act['status_id'] : null);
    this.actTypeId.set(typeof act['type_id'] === 'number' ? act['type_id'] : null);
    this.actPriorityId.set(typeof act['priority_id'] === 'number' ? act['priority_id'] : null);
    this.actAssignedToId.set(typeof act['assigned_to_id'] === 'number' ? act['assigned_to_id'] : null);
    this.actComment.set(typeof act['comment'] === 'string' ? act['comment'] : '');
    this.actIsInternal.set(act['is_internal'] === true);
    this.drawerOpen.set(true);
  }

  async save(): Promise<void> {
    const actObj: Record<string, unknown> = {};
    if (this.actStatusId() !== null) actObj['status_id'] = this.actStatusId();
    if (this.actTypeId() !== null) actObj['type_id'] = this.actTypeId();
    if (this.actPriorityId() !== null) actObj['priority_id'] = this.actPriorityId();
    if (this.actAssignedToId() !== null) actObj['assigned_to_id'] = this.actAssignedToId();
    if (this.actComment().trim()) {
      actObj['comment'] = this.actComment().trim();
      if (this.actIsInternal()) actObj['is_internal'] = true;
    }

    const conditions = {
      project_ids: this.condProjectIds(),
      role_ids: this.condRoleIds(),
      type_ids: this.condTypeIds(),
      status_ids: this.condStatusIds(),
    };

    try {
      const id = this.editingId();
      if (id === null) {
        await firstValueFrom(
          this.adminApi.createCustomAction({
            name: this.formName().trim(),
            description: this.formDescription().trim() || null,
            position: this.formPosition(),
            conditions,
            actions: actObj,
          }),
        );
      } else {
        await firstValueFrom(
          this.adminApi.updateCustomAction(id, {
            name: this.formName().trim(),
            description: this.formDescription().trim() || null,
            position: this.formPosition(),
            conditions,
            actions: actObj,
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

  async deleteAction(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteCustomAction(id));
      await this.loadAll();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
