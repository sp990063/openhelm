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
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { I18nService } from '../../../core/i18n/i18n.service';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { PERMISSION_GROUPS, RoleDto, RoleType } from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-roles',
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
    SelectModule,
    TableModule,
    TagModule,
  ],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.ROLES_TITLE' | transloco }}</h1>
        <p-button [label]="'ADMIN.ROLE_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="roles()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.POSITION' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'ADMIN.ROLE_TYPE' | transloco }}</th>
              <th>{{ 'ADMIN.ROLE_PERMISSIONS' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-r>
            <tr>
              <td>{{ r.position }}</td>
              <td class="font-medium">
                {{ r.name }}
                @if (r.builtin !== 0) {
                  <p-tag [value]="'ADMIN.ROLE_BUILTIN' | transloco" severity="secondary" styleClass="ml-2" />
                }
              </td>
              <td class="text-xs font-mono">{{ r.role_type }}</td>
              <td class="text-xs text-slate-600">{{ r.permissions.length }}</td>
              <td class="whitespace-nowrap space-x-1">
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(r)" />
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" [disabled]="r.builtin !== 0" (onClick)="deleteRole(r.id)" />
              </td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-drawer [(visible)]="drawerOpen" position="right" [header]="editingId() ? ('ADMIN.ROLE_EDIT' | transloco) : ('ADMIN.ROLE_NEW' | transloco)" styleClass="w-full sm:w-[540px]">
      <form (ngSubmit)="saveRole()" class="space-y-4">
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div class="sm:col-span-2">
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.NAME' | transloco }}</label>
            <input pInputText name="name" [ngModel]="formName()" (ngModelChange)="formName.set($event)" class="w-full" required />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.POSITION' | transloco }}</label>
            <p-inputnumber [ngModel]="formPosition()" (ngModelChange)="formPosition.set($event)" name="position" styleClass="w-full" />
          </div>
        </div>

        @if (!editingId()) {
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.ROLE_TYPE' | transloco }}</label>
            <p-select
              [options]="roleTypes"
              [ngModel]="formRoleType()"
              (ngModelChange)="formRoleType.set($event)"
              name="role_type"
              styleClass="w-full"
            />
          </div>
        }

        <div class="space-y-3">
          <div class="text-sm font-semibold text-slate-800">{{ 'ADMIN.ROLE_PERMISSIONS' | transloco }}</div>
          @for (grp of permissionGroups; track grp.groupKey) {
            <div class="rounded border border-slate-200 p-3 space-y-2">
              <div class="text-xs font-semibold uppercase text-slate-600">
                {{ i18n.lang() === 'zh-HK' ? grp.labelZh : grp.labelEn }}
              </div>
              <div class="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
                @for (perm of grp.permissions; track perm) {
                  <label class="flex items-center gap-2 text-xs text-slate-700 cursor-pointer">
                    <p-checkbox
                      [binary]="true"
                      [ngModel]="selectedPerms().has(perm)"
                      (ngModelChange)="togglePerm(perm, $event)"
                      [ngModelOptions]="{ standalone: true }"
                    />
                    <span class="font-mono">{{ perm }}</span>
                  </label>
                }
              </div>
            </div>
          }
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="drawerOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.SAVE' | transloco" />
        </div>
      </form>
    </p-drawer>
  `,
})
export class AdminRolesComponent implements OnInit {
  readonly i18n = inject(I18nService);
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly roles = signal<RoleDto[]>([]);
  readonly loading = signal(false);
  readonly permissionGroups = PERMISSION_GROUPS;
  readonly roleTypes: RoleType[] = ['project', 'global', 'work_package'];

  readonly drawerOpen = signal(false);
  readonly editingId = signal<number | null>(null);
  readonly formName = signal('');
  readonly formRoleType = signal<RoleType>('project');
  readonly formPosition = signal<number>(10);
  readonly selectedPerms = signal<Set<string>>(new Set());

  ngOnInit(): void {
    void this.loadRoles();
  }

  async loadRoles(): Promise<void> {
    this.loading.set(true);
    try {
      const list = await firstValueFrom(this.adminApi.listRoles());
      this.roles.set([...list].sort((a, b) => a.position - b.position));
    } finally {
      this.loading.set(false);
    }
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formName.set('');
    this.formRoleType.set('project');
    this.formPosition.set(10);
    this.selectedPerms.set(new Set(['view_project', 'view_work_packages']));
    this.drawerOpen.set(true);
  }

  openEdit(r: RoleDto): void {
    this.editingId.set(r.id);
    this.formName.set(r.name);
    this.formRoleType.set(r.role_type);
    this.formPosition.set(r.position);
    this.selectedPerms.set(new Set(r.permissions));
    this.drawerOpen.set(true);
  }

  togglePerm(perm: string, checked: boolean): void {
    this.selectedPerms.update((set) => {
      const next = new Set(set);
      if (checked) {
        next.add(perm);
      } else {
        next.delete(perm);
      }
      return next;
    });
  }

  async saveRole(): Promise<void> {
    try {
      const id = this.editingId();
      const permissions = Array.from(this.selectedPerms());
      if (id === null) {
        await firstValueFrom(
          this.adminApi.createRole({
            name: this.formName().trim(),
            role_type: this.formRoleType(),
            position: this.formPosition(),
            permissions,
          }),
        );
      } else {
        await firstValueFrom(
          this.adminApi.updateRole(id, {
            name: this.formName().trim(),
            position: this.formPosition(),
            permissions,
          }),
        );
      }
      this.drawerOpen.set(false);
      await this.loadRoles();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteRole(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteRole(id));
      await this.loadRoles();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
