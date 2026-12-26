import { CommonModule } from '@angular/common';
import { Component, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { LangToggleComponent } from '../../../shared/lang-toggle/lang-toggle.component';

@Component({
  selector: 'oh-reset-password',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    RouterLink,
    TranslocoPipe,
    LangToggleComponent,
    ButtonModule,
    InputTextModule,
  ],
  templateUrl: './reset-password.component.html',
})
export class ResetPasswordComponent {
  private readonly auth = inject(AuthStore);
  private readonly route = inject(ActivatedRoute);

  readonly token = this.route.snapshot.queryParamMap.get('token') ?? '';
  readonly newPassword = signal('');
  readonly confirmPassword = signal('');
  readonly submitting = signal(false);
  readonly succeeded = signal(false);
  readonly errorKey = signal<string | null>(
    this.token ? null : 'AUTH.RESET_INVALID_TOKEN',
  );
  readonly errorMessage = signal<string | null>(null);

  async submit(): Promise<void> {
    this.errorKey.set(null);
    this.errorMessage.set(null);

    if (!this.token) {
      this.errorKey.set('AUTH.RESET_INVALID_TOKEN');
      return;
    }
    if (this.newPassword().length < 10) {
      this.errorKey.set('AUTH.RESET_PASSWORD_TOO_SHORT');
      return;
    }
    if (this.newPassword() !== this.confirmPassword()) {
      this.errorKey.set('AUTH.RESET_PASSWORD_MISMATCH');
      return;
    }

    this.submitting.set(true);
    try {
      await this.auth.confirmPasswordReset(this.token, this.newPassword());
      this.succeeded.set(true);
    } catch (err) {
      const msg = extractApiErrorMessage(err, '');
      if (msg.toLowerCase().includes('token')) {
        this.errorKey.set('AUTH.RESET_INVALID_TOKEN');
      } else if (msg) {
        this.errorMessage.set(msg);
      } else {
        this.errorKey.set('AUTH.RESET_FAILED');
      }
    } finally {
      this.submitting.set(false);
    }
  }
}
