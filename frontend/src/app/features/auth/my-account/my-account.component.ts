import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { CreatePatResponse, PatSummaryDto, TotpSetupResponse } from '../../../core/models/auth.models';
import { ApiClientService } from '../../../core/services/api-client.service';

@Component({
  selector: 'oh-my-account',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    DialogModule,
    InputTextModule,
    TableModule,
    TagModule,
  ],
  templateUrl: './my-account.component.html',
})
export class MyAccountComponent implements OnInit {
  readonly auth = inject(AuthStore);
  private readonly api = inject(ApiClientService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly totpSetup = signal<TotpSetupResponse | null>(null);
  readonly totpVerifyCode = signal('');
  readonly disableDialogOpen = signal(false);
  readonly disablePassword = signal('');
  readonly disableCode = signal('');
  readonly totpBusy = signal(false);

  readonly tokens = signal<PatSummaryDto[]>([]);
  readonly patName = signal('');
  readonly patScopes = signal('api');
  readonly patExpiresAt = signal('');
  readonly createdPlaintext = signal<string | null>(null);
  readonly patBusy = signal(false);

  ngOnInit(): void {
    void this.loadTokens();
  }

  async loadTokens(): Promise<void> {
    const list = await firstValueFrom(this.api.get<PatSummaryDto[]>('/auth/tokens'));
    this.tokens.set(list);
  }

  async startTotpSetup(): Promise<void> {
    this.totpBusy.set(true);
    try {
      const setup = await firstValueFrom(this.api.post<TotpSetupResponse>('/auth/totp/setup', {}));
      this.totpSetup.set(setup);
      this.totpVerifyCode.set('');
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'TOTP', detail: extractApiErrorMessage(err) });
    } finally {
      this.totpBusy.set(false);
    }
  }

  async verifyTotp(): Promise<void> {
    const code = this.totpVerifyCode().trim();
    if (!code) {
      return;
    }
    this.totpBusy.set(true);
    try {
      await firstValueFrom(this.api.post('/auth/totp/verify', { code }));
      this.totpSetup.set(null);
      this.totpVerifyCode.set('');
      await this.auth.loadMe();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'TOTP', detail: extractApiErrorMessage(err) });
    } finally {
      this.totpBusy.set(false);
    }
  }

  async disableTotp(): Promise<void> {
    this.totpBusy.set(true);
    try {
      await firstValueFrom(
        this.api.delete('/auth/totp', {
          current_password: this.disablePassword().trim() || undefined,
          code: this.disableCode().trim() || undefined,
        }),
      );
      this.disableDialogOpen.set(false);
      this.disablePassword.set('');
      this.disableCode.set('');
      await this.auth.loadMe();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'TOTP', detail: extractApiErrorMessage(err) });
    } finally {
      this.totpBusy.set(false);
    }
  }

  async createPat(): Promise<void> {
    const name = this.patName().trim();
    if (!name) {
      return;
    }
    const scopes = this.patScopes()
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);

    this.patBusy.set(true);
    try {
      const res = await firstValueFrom(
        this.api.post<CreatePatResponse>('/auth/tokens', {
          name,
          scopes: scopes.length ? scopes : ['api'],
          expires_at: this.patExpiresAt().trim() ? new Date(this.patExpiresAt().trim()).toISOString() : undefined,
        }),
      );
      this.createdPlaintext.set(res.plaintext_token);
      this.patName.set('');
      this.patExpiresAt.set('');
      await this.loadTokens();
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'PAT', detail: extractApiErrorMessage(err) });
    } finally {
      this.patBusy.set(false);
    }
  }

  async revokePat(id: number): Promise<void> {
    try {
      await firstValueFrom(this.api.delete(`/auth/tokens/${id}`));
      await this.loadTokens();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'PAT', detail: extractApiErrorMessage(err) });
    }
  }

  async copyText(val: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(val);
      this.messages.add({ severity: 'info', summary: this.transloco.translate('COMMON.COPIED') });
    } catch {
      // Ignore clipboard failures
    }
  }
}
