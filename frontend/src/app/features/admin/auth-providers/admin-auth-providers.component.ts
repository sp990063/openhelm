import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from 'primeng/api';
import { ButtonModule } from 'primeng/button';
import { CheckboxModule } from 'primeng/checkbox';
import { DrawerModule } from 'primeng/drawer';
import { InputNumberModule } from 'primeng/inputnumber';
import { InputTextModule } from 'primeng/inputtext';
import { SelectModule } from 'primeng/select';
import { TableModule } from 'primeng/table';
import { TagModule } from 'primeng/tag';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { AuthProviderDto, AuthProviderKind, LdapTlsMode } from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

@Component({
  selector: 'oh-admin-auth-providers',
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
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.AUTH_PROVIDERS_TITLE' | transloco }}</h1>
        <p-button [label]="'ADMIN.AUTH_PROVIDER_NEW' | transloco" icon="pi pi-plus" (onClick)="openCreate()" />
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="providers()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'ADMIN.AUTH_PROVIDER_TYPE' | transloco }}</th>
              <th>{{ 'ADMIN.AUTH_PROVIDER_SLUG' | transloco }}</th>
              <th>{{ 'ADMIN.AUTH_PROVIDER_DISPLAY' | transloco }}</th>
              <th>{{ 'COMMON.STATUS' | transloco }}</th>
              <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-p>
            <tr>
              <td><p-tag [value]="p.provider_type.toUpperCase()" severity="info" /></td>
              <td class="font-mono text-xs">{{ p.slug }}</td>
              <td class="font-medium">{{ p.display_name }}</td>
              <td>
                <p-tag [value]="p.enabled ? ('COMMON.ENABLED' | transloco) : ('COMMON.DISABLED' | transloco)" [severity]="p.enabled ? 'success' : 'secondary'" />
              </td>
              <td class="whitespace-nowrap space-x-1">
                <p-button icon="pi pi-pencil" [text]="true" size="small" (onClick)="openEdit(p)" />
                <p-button icon="pi pi-trash" [text]="true" size="small" severity="danger" (onClick)="deleteProvider(p.id)" />
              </td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>

    <p-drawer [(visible)]="drawerOpen" position="right" [header]="editingId() ? ('ADMIN.AUTH_PROVIDER_EDIT' | transloco) : ('ADMIN.AUTH_PROVIDER_NEW' | transloco)" styleClass="w-full sm:w-[540px]">
      <form (ngSubmit)="saveProvider()" class="space-y-3">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_PROVIDER_TYPE' | transloco }}</label>
            <p-select [options]="providerTypes" [disabled]="!!editingId()" [ngModel]="formType()" (ngModelChange)="formType.set($event)" name="ptype" styleClass="w-full" />
          </div>
          <div>
            <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_PROVIDER_SLUG' | transloco }}</label>
            <input pInputText name="slug" [disabled]="!!editingId()" [ngModel]="formSlug()" (ngModelChange)="formSlug.set($event)" class="w-full font-mono text-xs" required />
          </div>
        </div>
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_PROVIDER_DISPLAY' | transloco }}</label>
          <input pInputText name="display_name" [ngModel]="formDisplayName()" (ngModelChange)="formDisplayName.set($event)" class="w-full" required />
        </div>
        <div class="flex flex-wrap gap-4 text-sm pt-1">
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formEnabled()" (ngModelChange)="formEnabled.set($event)" name="enabled" />{{ 'COMMON.ENABLED' | transloco }}</label>
          <label class="flex items-center gap-2"><p-checkbox [binary]="true" [ngModel]="formLimitReg()" (ngModelChange)="formLimitReg.set($event)" name="limit_reg" />{{ 'ADMIN.AUTH_PROVIDER_LIMIT_REG' | transloco }}</label>
        </div>

        @if (formType() === 'oidc') {
          <div class="space-y-3 rounded border border-slate-200 p-3">
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_OIDC_ISSUER' | transloco }}</label>
              <input pInputText name="issuer_url" [ngModel]="oidcIssuer()" (ngModelChange)="oidcIssuer.set($event)" class="w-full" required />
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_OIDC_CLIENT_ID' | transloco }}</label>
                <input pInputText name="client_id" [ngModel]="oidcClientId()" (ngModelChange)="oidcClientId.set($event)" class="w-full" required />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_OIDC_CLIENT_SECRET' | transloco }}</label>
                <input pInputText name="client_secret" type="password" [ngModel]="oidcClientSecret()" (ngModelChange)="oidcClientSecret.set($event)" class="w-full" />
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_OIDC_SCOPES' | transloco }}</label>
              <input pInputText name="scopes" [ngModel]="oidcScopes()" (ngModelChange)="oidcScopes.set($event)" class="w-full text-xs" />
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_OIDC_ORIGINS' | transloco }}</label>
              <input pInputText name="origins" [ngModel]="oidcOrigins()" (ngModelChange)="oidcOrigins.set($event)" class="w-full text-xs" />
            </div>
          </div>
        } @else if (formType() === 'ldap') {
          <div class="space-y-3 rounded border border-slate-200 p-3">
            <div class="grid grid-cols-3 gap-2">
              <div class="col-span-2">
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_HOST' | transloco }}</label>
                <input pInputText name="ldap_host" [ngModel]="ldapHost()" (ngModelChange)="ldapHost.set($event)" class="w-full" required />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_PORT' | transloco }}</label>
                <p-inputnumber [ngModel]="ldapPort()" (ngModelChange)="ldapPort.set($event)" name="ldap_port" styleClass="w-full" />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_TLS' | transloco }}</label>
                <p-select [options]="tlsModes" [ngModel]="ldapTls()" (ngModelChange)="ldapTls.set($event)" name="tls_mode" styleClass="w-full" />
              </div>
              <div class="flex items-end pb-2">
                <label class="flex items-center gap-2 text-xs"><p-checkbox [binary]="true" [ngModel]="ldapVerifyPeer()" (ngModelChange)="ldapVerifyPeer.set($event)" name="verify_peer" />{{ 'ADMIN.AUTH_LDAP_VERIFY_PEER' | transloco }}</label>
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_BASE_DN' | transloco }}</label>
              <input pInputText name="base_dn" [ngModel]="ldapBaseDn()" (ngModelChange)="ldapBaseDn.set($event)" class="w-full" required />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_BIND_DN' | transloco }}</label>
                <input pInputText name="bind_dn" [ngModel]="ldapBindDn()" (ngModelChange)="ldapBindDn.set($event)" class="w-full text-xs" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_BIND_PW' | transloco }}</label>
                <input pInputText name="bind_pw" type="password" [ngModel]="ldapBindPw()" (ngModelChange)="ldapBindPw.set($event)" class="w-full text-xs" />
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_FILTER' | transloco }}</label>
              <input pInputText name="user_filter" [ngModel]="ldapFilter()" (ngModelChange)="ldapFilter.set($event)" class="w-full font-mono text-xs" />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_ATTR_LOGIN' | transloco }}</label>
                <input pInputText name="attr_login" [ngModel]="ldapAttrLogin()" (ngModelChange)="ldapAttrLogin.set($event)" class="w-full text-xs" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_ATTR_MAIL' | transloco }}</label>
                <input pInputText name="attr_mail" [ngModel]="ldapAttrMail()" (ngModelChange)="ldapAttrMail.set($event)" class="w-full text-xs" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_ATTR_FIRST' | transloco }}</label>
                <input pInputText name="attr_first" [ngModel]="ldapAttrFirst()" (ngModelChange)="ldapAttrFirst.set($event)" class="w-full text-xs" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_ATTR_LAST' | transloco }}</label>
                <input pInputText name="attr_last" [ngModel]="ldapAttrLast()" (ngModelChange)="ldapAttrLast.set($event)" class="w-full text-xs" />
              </div>
            </div>
            <label class="flex items-center gap-2 text-xs">
              <p-checkbox [binary]="true" [ngModel]="ldapOnTheFly()" (ngModelChange)="ldapOnTheFly.set($event)" name="onthefly" />
              <span>{{ 'ADMIN.AUTH_LDAP_ONTHEFLY' | transloco }}</span>
            </label>
          </div>
        }

        <div class="flex justify-end gap-2 pt-2">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="drawerOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.SAVE' | transloco" />
        </div>
      </form>
    </p-drawer>
  `,
})
export class AdminAuthProvidersComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly providers = signal<AuthProviderDto[]>([]);
  readonly loading = signal(false);
  readonly drawerOpen = signal(false);
  readonly editingId = signal<number | null>(null);

  readonly providerTypes: AuthProviderKind[] = ['oidc', 'ldap'];
  readonly tlsModes: LdapTlsMode[] = ['plain', 'start_tls', 'ldaps'];

  readonly formType = signal<AuthProviderKind>('oidc');
  readonly formSlug = signal('');
  readonly formDisplayName = signal('');
  readonly formEnabled = signal(true);
  readonly formLimitReg = signal(false);

  readonly oidcIssuer = signal('');
  readonly oidcClientId = signal('');
  readonly oidcClientSecret = signal('');
  readonly oidcScopes = signal('openid, profile, email');
  readonly oidcOrigins = signal('');

  readonly ldapHost = signal('');
  readonly ldapPort = signal(3890);
  readonly ldapTls = signal<LdapTlsMode>('plain');
  readonly ldapVerifyPeer = signal(true);
  readonly ldapBaseDn = signal('');
  readonly ldapBindDn = signal('');
  readonly ldapBindPw = signal('');
  readonly ldapFilter = signal('(uid={login})');
  readonly ldapAttrLogin = signal('uid');
  readonly ldapAttrFirst = signal('givenName');
  readonly ldapAttrLast = signal('sn');
  readonly ldapAttrMail = signal('mail');
  readonly ldapOnTheFly = signal(true);

  ngOnInit(): void {
    void this.loadProviders();
  }

  async loadProviders(): Promise<void> {
    this.loading.set(true);
    try {
      const list = await firstValueFrom(this.adminApi.listAuthProviders());
      this.providers.set(list);
    } finally {
      this.loading.set(false);
    }
  }

  openCreate(): void {
    this.editingId.set(null);
    this.formType.set('oidc');
    this.formSlug.set('');
    this.formDisplayName.set('');
    this.formEnabled.set(true);
    this.formLimitReg.set(false);
    this.oidcIssuer.set('');
    this.oidcClientId.set('');
    this.oidcClientSecret.set('');
    this.oidcScopes.set('openid, profile, email');
    this.oidcOrigins.set('');
    this.ldapHost.set('');
    this.ldapPort.set(3890);
    this.ldapTls.set('plain');
    this.ldapVerifyPeer.set(true);
    this.ldapBaseDn.set('');
    this.ldapBindDn.set('');
    this.ldapBindPw.set('');
    this.ldapFilter.set('(uid={login})');
    this.ldapAttrLogin.set('uid');
    this.ldapAttrFirst.set('givenName');
    this.ldapAttrLast.set('sn');
    this.ldapAttrMail.set('mail');
    this.ldapOnTheFly.set(true);
    this.drawerOpen.set(true);
  }

  openEdit(p: AuthProviderDto): void {
    this.editingId.set(p.id);
    this.formType.set(p.provider_type);
    this.formSlug.set(p.slug);
    this.formDisplayName.set(p.display_name);
    this.formEnabled.set(p.enabled);
    this.formLimitReg.set(p.limit_self_registration);
    const o = p.options ?? {};

    if (p.provider_type === 'oidc') {
      this.oidcIssuer.set(String(o['issuer_url'] ?? ''));
      this.oidcClientId.set(String(o['client_id'] ?? ''));
      this.oidcClientSecret.set(String(o['client_secret'] ?? ''));
      this.oidcScopes.set(Array.isArray(o['scopes']) ? (o['scopes'] as string[]).join(', ') : 'openid, profile, email');
      this.oidcOrigins.set(Array.isArray(o['allowed_redirect_origins']) ? (o['allowed_redirect_origins'] as string[]).join(', ') : '');
    } else if (p.provider_type === 'ldap') {
      this.ldapHost.set(String(o['host'] ?? ''));
      this.ldapPort.set(typeof o['port'] === 'number' ? o['port'] : 3890);
      this.ldapTls.set((o['tls_mode'] as LdapTlsMode) ?? 'plain');
      this.ldapVerifyPeer.set(o['verify_peer'] !== false);
      this.ldapBaseDn.set(String(o['base_dn'] ?? ''));
      this.ldapBindDn.set(String(o['bind_dn'] ?? ''));
      this.ldapBindPw.set(String(o['account_password'] ?? ''));
      this.ldapFilter.set(String(o['user_filter'] ?? '(uid={login})'));
      this.ldapAttrLogin.set(String(o['attr_login'] ?? 'uid'));
      this.ldapAttrFirst.set(String(o['attr_firstname'] ?? 'givenName'));
      this.ldapAttrLast.set(String(o['attr_lastname'] ?? 'sn'));
      this.ldapAttrMail.set(String(o['attr_mail'] ?? 'mail'));
      this.ldapOnTheFly.set(o['onthefly_register'] !== false);
    }

    this.drawerOpen.set(true);
  }

  private buildOptions(): Record<string, unknown> {
    if (this.formType() === 'oidc') {
      const scopes = this.oidcScopes().split(',').map((s) => s.trim()).filter(Boolean);
      const origins = this.oidcOrigins().split(',').map((s) => s.trim()).filter(Boolean);
      const opts: Record<string, unknown> = {
        issuer_url: this.oidcIssuer().trim(),
        client_id: this.oidcClientId().trim(),
        scopes: scopes.length ? scopes : ['openid', 'profile', 'email'],
      };
      if (this.oidcClientSecret().trim()) {
        opts['client_secret'] = this.oidcClientSecret().trim();
      }
      if (origins.length) {
        opts['allowed_redirect_origins'] = origins;
      }
      return opts;
    }

    const opts: Record<string, unknown> = {
      host: this.ldapHost().trim(),
      port: this.ldapPort(),
      tls_mode: this.ldapTls(),
      verify_peer: this.ldapVerifyPeer(),
      base_dn: this.ldapBaseDn().trim(),
      user_filter: this.ldapFilter().trim() || '(uid={login})',
      attr_login: this.ldapAttrLogin().trim() || 'uid',
      attr_firstname: this.ldapAttrFirst().trim() || 'givenName',
      attr_lastname: this.ldapAttrLast().trim() || 'sn',
      attr_mail: this.ldapAttrMail().trim() || 'mail',
      onthefly_register: this.ldapOnTheFly(),
    };
    if (this.ldapBindDn().trim()) opts['bind_dn'] = this.ldapBindDn().trim();
    if (this.ldapBindPw().trim()) opts['account_password'] = this.ldapBindPw().trim();
    return opts;
  }

  async saveProvider(): Promise<void> {
    const id = this.editingId();
    const options = this.buildOptions();
    try {
      if (id === null) {
        await firstValueFrom(
          this.adminApi.createAuthProvider({
            provider_type: this.formType(),
            slug: this.formSlug().trim(),
            display_name: this.formDisplayName().trim(),
            enabled: this.formEnabled(),
            limit_self_registration: this.formLimitReg(),
            options,
          }),
        );
      } else {
        await firstValueFrom(
          this.adminApi.updateAuthProvider(id, {
            display_name: this.formDisplayName().trim(),
            enabled: this.formEnabled(),
            limit_self_registration: this.formLimitReg(),
            options,
          }),
        );
      }
      this.drawerOpen.set(false);
      await this.loadProviders();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteProvider(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteAuthProvider(id));
      await this.loadProviders();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
