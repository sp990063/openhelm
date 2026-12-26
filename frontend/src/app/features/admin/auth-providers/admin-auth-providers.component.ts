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
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { AuthProviderDto, AuthProviderKind, LdapTlsMode, ScimClientDto } from '../../../core/models/admin.models';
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
    TextareaModule,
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

      <!-- SCIM 2.0 Clients & Bearer Tokens -->
      <div class="pt-4 space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 class="text-lg font-semibold text-slate-900">{{ 'ADMIN.SCIM_TITLE' | transloco }}</h2>
            <p class="text-xs text-slate-500">
              {{ 'ADMIN.SCIM_ENDPOINT_LABEL' | transloco }}:
              <code class="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-slate-800">{{ scimEndpointUrl() }}</code>
            </p>
          </div>
          <p-button
            [label]="'ADMIN.SCIM_NEW_CLIENT' | transloco"
            icon="pi pi-key"
            data-testid="scim-new-client-btn"
            (onClick)="openCreateScim()"
          />
        </div>

        @if (revealedScimToken()) {
          <div
            data-testid="scim-token-reveal"
            class="rounded-lg border border-amber-300 bg-amber-50 p-4 text-sm text-amber-900 space-y-2"
          >
            <div class="font-semibold">{{ 'ADMIN.SCIM_TOKEN_REVEAL_TITLE' | transloco }}</div>
            <p class="text-xs">{{ 'ADMIN.SCIM_TOKEN_REVEAL_WARN' | transloco }}</p>
            <div class="flex items-center gap-2">
              <code class="flex-1 break-all rounded border border-amber-200 bg-white px-2.5 py-1.5 font-mono text-xs text-slate-900">
                {{ revealedScimToken() }}
              </code>
              <p-button
                icon="pi pi-copy"
                [label]="'COMMON.COPY' | transloco"
                size="small"
                (onClick)="copyText(revealedScimToken()!)"
              />
              <p-button
                icon="pi pi-times"
                [text]="true"
                size="small"
                (onClick)="revealedScimToken.set(null)"
              />
            </div>
          </div>
        }

        <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
          <p-table [value]="scimClients()" [loading]="scimLoading()" styleClass="p-datatable-sm">
            <ng-template #header>
              <tr>
                <th>{{ 'COMMON.NAME' | transloco }}</th>
                <th>{{ 'ADMIN.SCIM_TOKEN_PREFIX' | transloco }}</th>
                <th>{{ 'COMMON.STATUS' | transloco }}</th>
                <th>{{ 'ADMIN.SCIM_LAST_USED' | transloco }}</th>
                <th>{{ 'COMMON.ACTIONS' | transloco }}</th>
              </tr>
            </ng-template>
            <ng-template #body let-c>
              <tr>
                <td class="font-medium">{{ c.name }}</td>
                <td class="font-mono text-xs">{{ c.token_prefix }}...</td>
                <td>
                  <p-tag
                    [value]="c.enabled ? ('COMMON.ENABLED' | transloco) : ('COMMON.DISABLED' | transloco)"
                    [severity]="c.enabled ? 'success' : 'secondary'"
                  />
                </td>
                <td class="text-xs text-slate-600">{{ c.last_used_at || '—' }}</td>
                <td class="whitespace-nowrap space-x-1">
                  <p-button
                    [icon]="c.enabled ? 'pi pi-pause' : 'pi pi-play'"
                    [text]="true"
                    size="small"
                    [attr.title]="c.enabled ? ('COMMON.DISABLED' | transloco) : ('COMMON.ENABLED' | transloco)"
                    (onClick)="toggleScimEnabled(c)"
                  />
                  <p-button
                    icon="pi pi-refresh"
                    [text]="true"
                    size="small"
                    [attr.title]="'ADMIN.SCIM_ROTATE' | transloco"
                    (onClick)="rotateScimToken(c.id)"
                  />
                  <p-button
                    icon="pi pi-trash"
                    [text]="true"
                    size="small"
                    severity="danger"
                    (onClick)="deleteScimClient(c.id)"
                  />
                </td>
              </tr>
            </ng-template>
            <ng-template #emptymessage>
              <tr>
                <td colspan="5" class="text-center text-xs text-slate-500 py-4">{{ 'COMMON.NO_DATA' | transloco }}</td>
              </tr>
            </ng-template>
          </p-table>
        </div>
      </div>
    </div>

    <p-drawer [(visible)]="scimDrawerOpen" position="right" [header]="'ADMIN.SCIM_NEW_CLIENT' | transloco" styleClass="w-full sm:w-[420px]">
      <form (ngSubmit)="createScimClient()" class="space-y-4">
        <div>
          <label class="mb-1 block text-xs font-medium">{{ 'COMMON.NAME' | transloco }}</label>
          <input
            pInputText
            name="scim_name"
            data-testid="scim-client-name-input"
            [ngModel]="scimName()"
            (ngModelChange)="scimName.set($event)"
            class="w-full"
            required
          />
        </div>
        <label class="flex items-center gap-2 text-sm">
          <p-checkbox [binary]="true" [ngModel]="scimEnabled()" (ngModelChange)="scimEnabled.set($event)" name="scim_enabled" />
          <span>{{ 'COMMON.ENABLED' | transloco }}</span>
        </label>
        <div class="flex justify-end gap-2 pt-2">
          <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="scimDrawerOpen.set(false)" />
          <p-button type="submit" [label]="'COMMON.CREATE' | transloco" data-testid="scim-create-submit" />
        </div>
      </form>
    </p-drawer>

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
        } @else if (formType() === 'saml') {
          <div class="space-y-3 rounded border border-slate-200 p-3">
            @if (formSlug().trim()) {
              <div class="rounded bg-slate-50 p-2.5 text-xs space-y-1 border border-slate-200">
                <div>
                  <span class="font-semibold">{{ 'ADMIN.AUTH_SAML_METADATA_URL' | transloco }}:</span>
                  <code class="ml-1 break-all font-mono">{{ samlMetadataUrl() }}</code>
                </div>
                <div>
                  <span class="font-semibold">{{ 'ADMIN.AUTH_SAML_ACS_URL' | transloco }}:</span>
                  <code class="ml-1 break-all font-mono">{{ samlAcsUrl() }}</code>
                </div>
              </div>
            }
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_SAML_SSO_URL' | transloco }}</label>
              <input pInputText name="saml_sso_url" [ngModel]="samlSsoUrl()" (ngModelChange)="samlSsoUrl.set($event)" class="w-full" required />
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_SAML_SP_ENTITY_ID' | transloco }}</label>
                <input pInputText name="saml_sp_entity_id" [ngModel]="samlSpEntityId()" (ngModelChange)="samlSpEntityId.set($event)" class="w-full text-xs" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_SAML_IDP_ENTITY_ID' | transloco }}</label>
                <input pInputText name="saml_idp_entity_id" [ngModel]="samlIdpEntityId()" (ngModelChange)="samlIdpEntityId.set($event)" class="w-full text-xs" />
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_SAML_IDP_CERT' | transloco }}</label>
              <textarea
                pTextarea
                name="saml_idp_cert"
                rows="4"
                [ngModel]="samlIdpCert()"
                (ngModelChange)="samlIdpCert.set($event)"
                class="w-full font-mono text-xs"
                required
              ></textarea>
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_SAML_NAMEID_FORMAT' | transloco }}</label>
              <input pInputText name="saml_nameid_format" [ngModel]="samlNameIdFormat()" (ngModelChange)="samlNameIdFormat.set($event)" class="w-full font-mono text-xs" />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_ATTR_LOGIN' | transloco }}</label>
                <input pInputText name="saml_attr_login" [ngModel]="samlAttrLogin()" (ngModelChange)="samlAttrLogin.set($event)" class="w-full text-xs" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_ATTR_MAIL' | transloco }}</label>
                <input pInputText name="saml_attr_mail" [ngModel]="samlAttrMail()" (ngModelChange)="samlAttrMail.set($event)" class="w-full text-xs" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_ATTR_FIRST' | transloco }}</label>
                <input pInputText name="saml_attr_first" [ngModel]="samlAttrFirst()" (ngModelChange)="samlAttrFirst.set($event)" class="w-full text-xs" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-medium">{{ 'ADMIN.AUTH_LDAP_ATTR_LAST' | transloco }}</label>
                <input pInputText name="saml_attr_last" [ngModel]="samlAttrLast()" (ngModelChange)="samlAttrLast.set($event)" class="w-full text-xs" />
              </div>
            </div>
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

  readonly providerTypes: AuthProviderKind[] = ['oidc', 'ldap', 'saml'];
  readonly tlsModes: LdapTlsMode[] = ['plain', 'start_tls', 'ldaps'];

  readonly scimClients = signal<ScimClientDto[]>([]);
  readonly scimLoading = signal(false);
  readonly scimDrawerOpen = signal(false);
  readonly scimName = signal('');
  readonly scimEnabled = signal(true);
  readonly revealedScimToken = signal<string | null>(null);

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

  readonly samlSsoUrl = signal('');
  readonly samlSpEntityId = signal('');
  readonly samlIdpEntityId = signal('');
  readonly samlIdpCert = signal('');
  readonly samlNameIdFormat = signal('urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress');
  readonly samlAttrLogin = signal('uid');
  readonly samlAttrMail = signal('email');
  readonly samlAttrFirst = signal('firstName');
  readonly samlAttrLast = signal('lastName');

  ngOnInit(): void {
    void this.loadProviders();
    void this.loadScimClients();
  }

  scimEndpointUrl(): string {
    return `${window.location.origin}/scim/v2`;
  }

  samlMetadataUrl(): string {
    return `${window.location.origin}/api/v1/auth/saml/${this.formSlug().trim()}/metadata`;
  }

  samlAcsUrl(): string {
    return `${window.location.origin}/api/v1/auth/saml/${this.formSlug().trim()}/acs`;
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
    this.samlSsoUrl.set('');
    this.samlSpEntityId.set('');
    this.samlIdpEntityId.set('');
    this.samlIdpCert.set('');
    this.samlNameIdFormat.set('urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress');
    this.samlAttrLogin.set('uid');
    this.samlAttrMail.set('email');
    this.samlAttrFirst.set('firstName');
    this.samlAttrLast.set('lastName');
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
    } else if (p.provider_type === 'saml') {
      this.samlSsoUrl.set(String(o['idp_sso_service_url'] ?? ''));
      this.samlSpEntityId.set(String(o['sp_entity_id'] ?? ''));
      this.samlIdpEntityId.set(String(o['idp_entity_id'] ?? ''));
      this.samlIdpCert.set(String(o['idp_cert'] ?? ''));
      this.samlNameIdFormat.set(
        String(o['name_identifier_format'] ?? 'urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress'),
      );
      this.samlAttrLogin.set(String(o['attr_login'] ?? 'uid'));
      this.samlAttrMail.set(String(o['attr_mail'] ?? 'email'));
      this.samlAttrFirst.set(String(o['attr_firstname'] ?? 'firstName'));
      this.samlAttrLast.set(String(o['attr_lastname'] ?? 'lastName'));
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

    if (this.formType() === 'saml') {
      const opts: Record<string, unknown> = {
        idp_sso_service_url: this.samlSsoUrl().trim(),
        idp_cert: this.samlIdpCert().trim(),
        name_identifier_format:
          this.samlNameIdFormat().trim() || 'urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress',
        attr_login: this.samlAttrLogin().trim() || 'uid',
        attr_mail: this.samlAttrMail().trim() || 'email',
        attr_firstname: this.samlAttrFirst().trim() || 'firstName',
        attr_lastname: this.samlAttrLast().trim() || 'lastName',
        want_assertions_signed: true,
      };
      if (this.samlSpEntityId().trim()) opts['sp_entity_id'] = this.samlSpEntityId().trim();
      if (this.samlIdpEntityId().trim()) opts['idp_entity_id'] = this.samlIdpEntityId().trim();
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

  async loadScimClients(): Promise<void> {
    this.scimLoading.set(true);
    try {
      const list = await firstValueFrom(this.adminApi.listScimClients());
      this.scimClients.set(list);
    } finally {
      this.scimLoading.set(false);
    }
  }

  openCreateScim(): void {
    this.scimName.set('');
    this.scimEnabled.set(true);
    this.scimDrawerOpen.set(true);
  }

  async createScimClient(): Promise<void> {
    try {
      const res = await firstValueFrom(
        this.adminApi.createScimClient({
          name: this.scimName().trim(),
          enabled: this.scimEnabled(),
        }),
      );
      this.revealedScimToken.set(res.token);
      this.scimDrawerOpen.set(false);
      await Promise.all([this.loadScimClients(), this.loadProviders()]);
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.CREATED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async toggleScimEnabled(client: ScimClientDto): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.updateScimClient(client.id, { enabled: !client.enabled }));
      await this.loadScimClients();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async rotateScimToken(id: number): Promise<void> {
    try {
      const res = await firstValueFrom(this.adminApi.rotateScimClientToken(id));
      this.revealedScimToken.set(res.token);
      await this.loadScimClients();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteScimClient(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteScimClient(id));
      await this.loadScimClients();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  copyText(val: string): void {
    void navigator.clipboard?.writeText(val);
    this.messages.add({ severity: 'info', summary: this.transloco.translate('COMMON.COPIED') });
  }
}
