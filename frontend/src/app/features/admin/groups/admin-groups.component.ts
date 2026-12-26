import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { DrawerModule } from '@openng/optimus-ui/drawer';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { MultiSelectModule } from '@openng/optimus-ui/multiselect';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { AdminUserDto, GroupDto, GroupMemberDto } from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-groups',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    CheckboxModule,
    DialogModule,
    DrawerModule,
    InputTextModule,
    MultiSelectModule,
    SelectModule,
    TableModule,
    TagModule,
  ],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.GROUPS_TITLE' | transloco }}</h1>
        <p-button data-testid="new-group-btn" [label]="'ADMIN.GROUP_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="flex items-center gap-3 rounded-lg border border-slate-200 bg-white p-3">
        <input
          pInputText
          type="search"
          [placeholder]="'COMMON.SEARCH' | transloco"
          [ngModel]="searchQ()"
          (ngModelChange)="searchQ.set($event)"
          (keyup.enter)="loadGroups()"
          class="w-full sm:w-64"
        />
        <p-button [label]="'COMMON.FILTER' | transloco" severity="secondary" [outlined]="true" (onClick)="loadGroups()" />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="groups()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'COMMON.DESCRIPTION' | transloco }}</th>
              <th>{{ 'ADMIN.GROUP_ORG_UNIT' | transloco }}</th>
              <th>{{ 'ADMIN.GROUP_MEMBER_COUNT' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-g>
            <tr>
              <td class="font-medium">{{ g.name }}</td>
              <td class="text-sm text-slate-600">{{ g.description || '-' }}</td>
              <td>
                @if (g.organizational_unit) {
                  <p-tag [value]="'COMMON.YES' | transloco" severity="info" />
                } @else {
                  <span class="text-xs text-slate-400">-</span>
                }
              </td>
              <td>{{ g.member_count }}</td>
              <td class="whitespace-nowrap space-x-1">
                <p-button [label]="'ADMIN.GROUP_MEMBERS' | transloco" icon="pi pi-users" [text]="true" size="small" (onClick)="openMembers(g)" />
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(g)" />
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" (onClick)="deleteGroup(g.id)" />
              </td>
            </tr>
          </ng-template>
          <ng-template #emptymessage>
            <tr>
              <td colspan="5" class="py-6 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-dialog [(visible)]="dialogOpen" [modal]="true" [header]="editingId() ? ('ADMIN.GROUP_EDIT' | transloco) : ('ADMIN.GROUP_NEW' | transloco)" [style]="{ width: '28rem' }">
      <form (ngSubmit)="saveGroup()" class="space-y-3">
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'COMMON.NAME' | transloco }}</label>
          <input pInputText name="name" [ngModel]="formName()" (ngModelChange)="formName.set($event)" class="w-full" required />
        </div>
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'COMMON.DESCRIPTION' | transloco }}</label>
          <input pInputText name="desc" [ngModel]="formDescription()" (ngModelChange)="formDescription.set($event)" class="w-full" />
        </div>
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.GROUP_PARENT' | transloco }}</label>
          <p-select
            [options]="parentOptions()"
            optionLabel="name"
            optionValue="id"
            [showClear]="true"
            [ngModel]="formParentId()"
            (ngModelChange)="formParentId.set($event)"
            name="parent_id"
            styleClass="w-full"
          />
        </div>
        <div class="flex items-center gap-2 pt-1">
          <p-checkbox [binary]="true" [ngModel]="formOrgUnit()" (ngModelChange)="formOrgUnit.set($event)" name="org_unit" inputId="g-ou" />
          <label for="g-ou" class="text-sm">{{ 'ADMIN.GROUP_ORG_UNIT' | transloco }}</label>
        </div>
        <div class="flex justify-end gap-2 pt-3">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="dialogOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.SAVE' | transloco" />
        </div>
      </form>
    </p-dialog>

    <p-drawer [(visible)]="membersDrawerOpen" position="right" [header]="selectedGroup()?.name || ('ADMIN.GROUP_MEMBERS' | transloco)" styleClass="w-full sm:w-[460px]">
      <div class="space-y-4">
        <div class="flex gap-2">
          <p-multiselect
            [options]="allUsers()"
            optionLabel="login"
            optionValue="id"
            [filter]="true"
            [ngModel]="selectedUserIds()"
            (ngModelChange)="selectedUserIds.set($event)"
            [placeholder]="'ADMIN.GROUP_ADD_MEMBERS' | transloco"
            styleClass="flex-1"
          />
          <p-button [label]="'COMMON.ADD' | transloco" (onClick)="addMembers()" />
        </div>

        <p-table [value]="members()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'ADMIN.USER_LOGIN' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th></th>
            </tr>
          </ng-template>
          <ng-template #body let-m>
            <tr>
              <td class="font-medium">{{ m.login }}</td>
              <td>{{ m.firstname }} {{ m.lastname }}</td>
              <td class="text-right">
                <p-button icon="pi pi-times" [text]="true" size="small" severity="danger" (onClick)="removeMember(m.user_id)" />
              </td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </p-drawer>
  `,
})
export class AdminGroupsComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly groups = signal<GroupDto[]>([]);
  readonly allUsers = signal<AdminUserDto[]>([]);
  readonly loading = signal(false);
  readonly searchQ = signal('');

  readonly dialogOpen = signal(false);
  readonly editingId = signal<number | null>(null);
  readonly formName = signal('');
  readonly formDescription = signal('');
  readonly formOrgUnit = signal(false);
  readonly formParentId = signal<number | null>(null);

  readonly membersDrawerOpen = signal(false);
  readonly selectedGroup = signal<GroupDto | null>(null);
  readonly members = signal<GroupMemberDto[]>([]);
  readonly selectedUserIds = signal<number[]>([]);

  parentOptions(): GroupDto[] {
    const id = this.editingId();
    return this.groups().filter((g) => g.id !== id);
  }

  ngOnInit(): void {
    void this.loadGroups();
    void this.loadUsers();
  }

  async loadGroups(): Promise<void> {
    this.loading.set(true);
    try {
      const res = await firstValueFrom(this.adminApi.listGroups({ q: this.searchQ().trim() || undefined, page_size: 100 }));
      this.groups.set(res.items);
    } finally {
      this.loading.set(false);
    }
  }

  async loadUsers(): Promise<void> {
    const res = await firstValueFrom(this.adminApi.listUsers({ status: 'active', page_size: 200 }));
    this.allUsers.set(res.items);
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formName.set('');
    this.formDescription.set('');
    this.formOrgUnit.set(false);
    this.formParentId.set(null);
    this.dialogOpen.set(true);
  }

  openEdit(g: GroupDto): void {
    this.editingId.set(g.id);
    this.formName.set(g.name);
    this.formDescription.set(g.description ?? '');
    this.formOrgUnit.set(g.organizational_unit);
    this.formParentId.set(g.parent_id);
    this.dialogOpen.set(true);
  }

  async saveGroup(): Promise<void> {
    try {
      const id = this.editingId();
      const desc = this.formDescription().trim();
      if (id === null) {
        await firstValueFrom(
          this.adminApi.createGroup({
            name: this.formName().trim(),
            description: desc || undefined,
            organizational_unit: this.formOrgUnit(),
            parent_id: this.formParentId() ?? undefined,
          }),
        );
      } else {
        await firstValueFrom(
          this.adminApi.updateGroup(id, {
            name: this.formName().trim(),
            description: desc || null,
            organizational_unit: this.formOrgUnit(),
            parent_id: this.formParentId(),
          }),
        );
      }
      this.dialogOpen.set(false);
      await this.loadGroups();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteGroup(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteGroup(id));
      await this.loadGroups();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async openMembers(g: GroupDto): Promise<void> {
    this.selectedGroup.set(g);
    this.selectedUserIds.set([]);
    this.membersDrawerOpen.set(true);
    const list = await firstValueFrom(this.adminApi.listGroupMembers(g.id));
    this.members.set(list);
  }

  async addMembers(): Promise<void> {
    const g = this.selectedGroup();
    const ids = this.selectedUserIds();
    if (!g || ids.length === 0) {
      return;
    }
    try {
      const list = await firstValueFrom(this.adminApi.addGroupMembers(g.id, ids));
      this.members.set(list);
      this.selectedUserIds.set([]);
      await this.loadGroups();
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async removeMember(userId: number): Promise<void> {
    const g = this.selectedGroup();
    if (!g) {
      return;
    }
    try {
      await firstValueFrom(this.adminApi.removeGroupMember(g.id, userId));
      const list = await firstValueFrom(this.adminApi.listGroupMembers(g.id));
      this.members.set(list);
      await this.loadGroups();
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
