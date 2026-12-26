import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ConfirmationService, MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { AdminUserDto, UserStatus } from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-users',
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
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.USERS_TITLE' | transloco }}</h1>
        <p-button [label]="'ADMIN.USER_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="flex flex-wrap items-center gap-3 rounded-lg border border-slate-200 bg-white p-3">
        <input
          pInputText
          type="search"
          [placeholder]="'COMMON.SEARCH' | transloco"
          [ngModel]="searchQ()"
          (ngModelChange)="searchQ.set($event)"
          (keyup.enter)="loadUsers(1)"
          class="w-full sm:w-64"
        />
        <p-select
          [options]="statusFilterOptions()"
          optionLabel="label"
          optionValue="value"
          [ngModel]="statusFilter()"
          (ngModelChange)="statusFilter.set($event); loadUsers(1)"
          styleClass="w-full sm:w-44"
        />
        <p-button [label]="'COMMON.FILTER' | transloco" severity="secondary" [outlined]="true" (onClick)="loadUsers(1)" />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="users()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>ID</th>
              <th>{{ 'ADMIN.USER_LOGIN' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'ADMIN.USER_EMAIL' | transloco }}</th>
              <th>{{ 'ADMIN.USER_IS_ADMIN' | transloco }}</th>
              <th>{{ 'COMMON.STATUS' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-u>
            <tr>
              <td class="font-mono text-xs">{{ u.id }}</td>
              <td class="font-medium">{{ u.login }}</td>
              <td>{{ u.firstname }} {{ u.lastname }}</td>
              <td class="text-sm text-slate-600">{{ u.email }}</td>
              <td>
                @if (u.is_admin) {
                  <p-tag [value]="'ADMIN.USER_IS_ADMIN' | transloco" severity="info" />
                } @else {
                  <span class="text-xs text-slate-400">-</span>
                }
              </td>
              <td>
                <p-tag
                  [value]="statusLabelKey(u.status) | transloco"
                  [severity]="u.status === 'active' ? 'success' : u.status === 'locked' ? 'warn' : 'danger'"
                />
              </td>
              <td class="whitespace-nowrap space-x-1">
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(u)" />
                @if (u.status !== 'deleted') {
                  <p-button
                    [label]="u.status === 'locked' ? ('ADMIN.USER_UNLOCK' | transloco) : ('ADMIN.USER_LOCK' | transloco)"
                    [text]="true"
                    size="small"
                    severity="warn"
                    (onClick)="toggleLock(u)"
                  />
                  <p-button
                    icon="pi pi-trash"
                    [text]="true"
                    size="small"
                    severity="danger"
                    [disabled]="u.id === auth.user()?.id"
                    (onClick)="confirmDelete(u)"
                  />
                }
              </td>
            </tr>
          </ng-template>
          <ng-template #emptymessage>
            <tr>
              <td colspan="7" class="py-6 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-dialog [(visible)]="dialogOpen" [modal]="true" [header]="editingId() ? ('ADMIN.USER_EDIT' | transloco) : ('ADMIN.USER_NEW' | transloco)" [style]="{ width: '32rem' }">
      <form (ngSubmit)="saveUser()" class="space-y-3">
        @if (!editingId()) {
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.USER_LOGIN' | transloco }}</label>
            <input pInputText name="login" [ngModel]="formLogin()" (ngModelChange)="formLogin.set($event)" class="w-full" required />
          </div>
        }
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.USER_FIRSTNAME' | transloco }}</label>
            <input pInputText name="firstname" [ngModel]="formFirstname()" (ngModelChange)="formFirstname.set($event)" class="w-full" required />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.USER_LASTNAME' | transloco }}</label>
            <input pInputText name="lastname" [ngModel]="formLastname()" (ngModelChange)="formLastname.set($event)" class="w-full" required />
          </div>
        </div>
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.USER_EMAIL' | transloco }}</label>
          <input pInputText name="email" type="email" [ngModel]="formEmail()" (ngModelChange)="formEmail.set($event)" class="w-full" required />
        </div>
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.USER_PASSWORD_OPT' | transloco }}</label>
          <input pInputText name="password" type="password" [ngModel]="formPassword()" (ngModelChange)="formPassword.set($event)" class="w-full" />
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'COMMON.STATUS' | transloco }}</label>
            <p-select
              [options]="userStatusOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="formStatus()"
              (ngModelChange)="formStatus.set($event)"
              name="status"
              styleClass="w-full"
            />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.LANGUAGE' | transloco }}</label>
            <p-select
              [options]="languageOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="formLanguage()"
              (ngModelChange)="formLanguage.set($event)"
              name="language"
              styleClass="w-full"
            />
          </div>
        </div>
        <div class="flex items-center gap-2 pt-1">
          <p-checkbox [binary]="true" [ngModel]="formIsAdmin()" (ngModelChange)="formIsAdmin.set($event)" name="is_admin" inputId="u-admin" />
          <label for="u-admin" class="text-sm">{{ 'ADMIN.USER_IS_ADMIN' | transloco }}</label>
        </div>
        <div class="flex justify-end gap-2 pt-3">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="dialogOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.SAVE' | transloco" [loading]="saving()" />
        </div>
      </form>
    </p-dialog>
  `,
})
export class AdminUsersComponent implements OnInit {
  readonly auth = inject(AuthStore);
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly confirm = inject(ConfirmationService);
  private readonly transloco = inject(TranslocoService);

  readonly users = signal<AdminUserDto[]>([]);
  readonly loading = signal(false);
  readonly saving = signal(false);
  readonly searchQ = signal('');
  readonly statusFilter = signal<string>('');

  readonly dialogOpen = signal(false);
  readonly editingId = signal<number | null>(null);
  readonly formLogin = signal('');
  readonly formFirstname = signal('');
  readonly formLastname = signal('');
  readonly formEmail = signal('');
  readonly formPassword = signal('');
  readonly formStatus = signal<UserStatus>('active');
  readonly formLanguage = signal('en');
  readonly formIsAdmin = signal(false);

  private readonly loadedTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly userStatusOptions = computed(() => {
    this.loadedTranslations();
    return [
      { label: this.transloco.translate('ADMIN.USER_STATUS_ACTIVE'), value: 'active' as UserStatus },
      { label: this.transloco.translate('ADMIN.USER_STATUS_REGISTERED'), value: 'registered' as UserStatus },
      { label: this.transloco.translate('ADMIN.USER_STATUS_LOCKED'), value: 'locked' as UserStatus },
      { label: this.transloco.translate('ADMIN.USER_STATUS_INVITED'), value: 'invited' as UserStatus },
    ];
  });

  readonly statusFilterOptions = computed(() => {
    this.loadedTranslations();
    return [
      { label: this.transloco.translate('COMMON.ALL'), value: '' },
      { label: this.transloco.translate('ADMIN.USER_STATUS_ACTIVE'), value: 'active' },
      { label: this.transloco.translate('ADMIN.USER_STATUS_LOCKED'), value: 'locked' },
      { label: this.transloco.translate('ADMIN.USER_STATUS_REGISTERED'), value: 'registered' },
      { label: this.transloco.translate('ADMIN.USER_STATUS_INVITED'), value: 'invited' },
      { label: this.transloco.translate('ADMIN.USER_STATUS_DELETED'), value: 'deleted' },
    ];
  });

  readonly languageOptions = computed(() => {
    this.loadedTranslations();
    return [
      { label: this.transloco.translate('COMMON.LANGUAGE_EN'), value: 'en' },
      { label: this.transloco.translate('COMMON.LANGUAGE_ZH_HK'), value: 'zh-HK' },
    ];
  });

  statusLabelKey(status: UserStatus): string {
    switch (status) {
      case 'active':
        return 'ADMIN.USER_STATUS_ACTIVE';
      case 'locked':
        return 'ADMIN.USER_STATUS_LOCKED';
      case 'registered':
        return 'ADMIN.USER_STATUS_REGISTERED';
      case 'invited':
        return 'ADMIN.USER_STATUS_INVITED';
      case 'deleted':
        return 'ADMIN.USER_STATUS_DELETED';
      default:
        return 'ADMIN.USER_STATUS_ACTIVE';
    }
  }

  ngOnInit(): void {
    void this.loadUsers();
  }

  async loadUsers(page = 1): Promise<void> {
    this.loading.set(true);
    try {
      const res = await firstValueFrom(
        this.adminApi.listUsers({
          q: this.searchQ().trim() || undefined,
          status: this.statusFilter() || undefined,
          page,
          page_size: 100,
        }),
      );
      this.users.set(res.items);
    } finally {
      this.loading.set(false);
    }
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formLogin.set('');
    this.formFirstname.set('');
    this.formLastname.set('');
    this.formEmail.set('');
    this.formPassword.set('');
    this.formStatus.set('active');
    this.formLanguage.set('en');
    this.formIsAdmin.set(false);
    this.dialogOpen.set(true);
  }

  openEdit(u: AdminUserDto): void {
    this.editingId.set(u.id);
    this.formLogin.set(u.login);
    this.formFirstname.set(u.firstname);
    this.formLastname.set(u.lastname);
    this.formEmail.set(u.email);
    this.formPassword.set('');
    this.formStatus.set(u.status);
    this.formLanguage.set(u.language || 'en');
    this.formIsAdmin.set(u.is_admin);
    this.dialogOpen.set(true);
  }

  async saveUser(): Promise<void> {
    this.saving.set(true);
    try {
      const id = this.editingId();
      const pw = this.formPassword();
      if (id === null) {
        await firstValueFrom(
          this.adminApi.createUser({
            login: this.formLogin().trim(),
            firstname: this.formFirstname().trim(),
            lastname: this.formLastname().trim(),
            email: this.formEmail().trim(),
            password: pw.length > 0 ? pw : undefined,
            status: this.formStatus(),
            language: this.formLanguage(),
            is_admin: this.formIsAdmin(),
          }),
        );
      } else {
        await firstValueFrom(
          this.adminApi.updateUser(id, {
            firstname: this.formFirstname().trim(),
            lastname: this.formLastname().trim(),
            email: this.formEmail().trim(),
            password: pw.length > 0 ? pw : undefined,
            status: this.formStatus(),
            language: this.formLanguage(),
            is_admin: this.formIsAdmin(),
          }),
        );
      }
      this.dialogOpen.set(false);
      await this.loadUsers();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    } finally {
      this.saving.set(false);
    }
  }

  async toggleLock(u: AdminUserDto): Promise<void> {
    const nextStatus: UserStatus = u.status === 'locked' ? 'active' : 'locked';
    try {
      await firstValueFrom(this.adminApi.updateUser(u.id, { status: nextStatus }));
      await this.loadUsers();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  confirmDelete(u: AdminUserDto): void {
    this.confirm.confirm({
      message: this.transloco.translate('COMMON.CONFIRM_DELETE'),
      accept: () => {
        void this.deleteUser(u.id);
      },
    });
  }

  private async deleteUser(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteUser(id));
      await this.loadUsers();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
