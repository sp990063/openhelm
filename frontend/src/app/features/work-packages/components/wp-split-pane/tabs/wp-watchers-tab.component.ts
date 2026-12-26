import { CommonModule } from '@angular/common';
import { Component, computed, inject, Input, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { SelectModule } from '@openng/optimus-ui/select';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../../../core/interceptors/error.interceptor';
import { WorkPackageDetailResponse } from '../../../../../core/models/work-package.models';
import { MetadataService } from '../../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../../core/services/project-context.service';
import { WpApiService } from '../../../services/wp-api.service';
import { WpWorkspaceStore } from '../../../state/wp-workspace.store';

@Component({
  selector: 'oh-wp-watchers-tab',
  standalone: true,
  imports: [CommonModule, FormsModule, TranslocoPipe, ButtonModule, SelectModule],
  template: `
    @if (wp) {
      <div class="space-y-4">
        @if (!canView()) {
          <p class="text-sm text-slate-500">{{ 'ERRORS.FORBIDDEN_DESC' | transloco }}</p>
        } @else {
          @if (canManage()) {
            <div class="flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 bg-slate-50 p-3">
              <p-select
                [options]="candidateUserOptions()"
                optionLabel="label"
                optionValue="value"
                [ngModel]="selectedUserId()"
                (ngModelChange)="selectedUserId.set($event)"
                [filter]="true"
                [placeholder]="'WP.ADD_WATCHER' | transloco"
                styleClass="w-60 text-sm"
              />
              <p-button
                [label]="'COMMON.ADD' | transloco"
                icon="pi pi-plus"
                size="small"
                [disabled]="!selectedUserId()"
                (onClick)="addSelectedWatcher()"
              />
              @if (!isSelfWatching()) {
                <p-button
                  [label]="'WP.WATCH' | transloco"
                  icon="pi pi-eye"
                  size="small"
                  [outlined]="true"
                  (onClick)="watchSelf()"
                />
              } @else {
                <p-button
                  [label]="'WP.UNWATCH' | transloco"
                  icon="pi pi-eye-slash"
                  size="small"
                  severity="secondary"
                  [outlined]="true"
                  (onClick)="removeWatcher(auth.user()!.id)"
                />
              }
            </div>
          }

          <div class="space-y-2">
            @for (w of wp.watchers; track w.id) {
              <div class="flex items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white p-3 text-sm">
                <div>
                  <div class="font-medium text-slate-900">
                    {{ (w.firstname + ' ' + w.lastname).trim() || w.login }}
                  </div>
                  <div class="text-xs text-slate-500">{{ w.login }}</div>
                </div>
                @if (canManage()) {
                  <p-button
                    icon="pi pi-times"
                    [text]="true"
                    severity="danger"
                    size="small"
                    (onClick)="removeWatcher(w.user_id)"
                  />
                }
              </div>
            } @empty {
              <p class="text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
            }
          </div>
        }
      </div>
    }
  `,
})
export class WpWatchersTabComponent {
  private readonly wpApi = inject(WpApiService);
  private readonly store = inject(WpWorkspaceStore);
  private readonly metadata = inject(MetadataService);
  private readonly projectCtx = inject(ProjectContextService);
  readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  @Input() set wp(value: WorkPackageDetailResponse | null) {
    this._wp.set(value);
  }
  get wp(): WorkPackageDetailResponse | null {
    return this._wp();
  }

  private readonly _wp = signal<WorkPackageDetailResponse | null>(null);
  readonly selectedUserId = signal<number | null>(null);

  readonly canView = computed(
    () => this.auth.isAdmin() || this.projectCtx.hasPermission('view_work_package_watchers'),
  );
  readonly canManage = computed(
    () => this.auth.isAdmin() || this.projectCtx.hasPermission('manage_work_package_watchers'),
  );

  readonly isSelfWatching = computed(() => {
    const uid = this.auth.user()?.id;
    return !!uid && !!this._wp()?.watchers.some((w) => w.user_id === uid);
  });

  readonly candidateUserOptions = computed(() => {
    const existing = new Set((this._wp()?.watchers ?? []).map((w) => w.user_id));
    return this.metadata
      .activeUsers()
      .filter((u) => !existing.has(u.id))
      .map((u) => ({ label: this.metadata.userDisplayName(u), value: u.id }));
  });

  async addSelectedWatcher(): Promise<void> {
    const wp = this._wp();
    const uid = this.selectedUserId();
    if (!wp || !uid) {
      return;
    }
    try {
      await firstValueFrom(this.wpApi.addWatcher(wp.id, uid));
      this.selectedUserId.set(null);
      await this.store.loadDetail(wp.id);
    } catch (err) {
      this.toastError(err);
    }
  }

  async watchSelf(): Promise<void> {
    const wp = this._wp();
    if (!wp) {
      return;
    }
    try {
      await firstValueFrom(this.wpApi.addWatcher(wp.id));
      await this.store.loadDetail(wp.id);
    } catch (err) {
      this.toastError(err);
    }
  }

  async removeWatcher(userId: number): Promise<void> {
    const wp = this._wp();
    if (!wp) {
      return;
    }
    try {
      await firstValueFrom(this.wpApi.removeWatcher(wp.id, userId));
      await this.store.loadDetail(wp.id);
    } catch (err) {
      this.toastError(err);
    }
  }

  private toastError(err: unknown): void {
    this.messageService.add({
      severity: 'error',
      summary: this.transloco.translate('ERRORS.UNEXPECTED'),
      detail: extractApiErrorMessage(err),
    });
  }
}
