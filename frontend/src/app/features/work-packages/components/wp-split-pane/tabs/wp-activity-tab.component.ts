import { CommonModule } from '@angular/common';
import { Component, computed, inject, Input, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { TagModule } from '@openng/optimus-ui/tag';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../../../core/interceptors/error.interceptor';
import { JournalDto, WorkPackageDetailResponse } from '../../../../../core/models/work-package.models';
import { ProjectContextService } from '../../../../../core/services/project-context.service';
import { WpApiService } from '../../../services/wp-api.service';
import { WpWorkspaceStore } from '../../../state/wp-workspace.store';

@Component({
  selector: 'oh-wp-activity-tab',
  standalone: true,
  imports: [CommonModule, FormsModule, TranslocoPipe, ButtonModule, CheckboxModule, TextareaModule, TagModule],
  template: `
    @if (wp) {
      <div class="space-y-4">
        @if (canComment()) {
          <form (ngSubmit)="submitComment()" class="space-y-2 rounded-lg border border-slate-200 bg-slate-50 p-3">
            <textarea
              pTextarea
              rows="3"
              name="notes"
              [ngModel]="notes()"
              (ngModelChange)="notes.set($event)"
              [placeholder]="'WP.COMMENT_PLACEHOLDER' | transloco"
              class="w-full text-sm bg-white"
            ></textarea>
            <div class="flex flex-wrap items-center justify-between gap-2">
              @if (canAddInternal()) {
                <label class="flex items-center gap-2 text-xs font-medium text-amber-900 cursor-pointer">
                  <p-checkbox
                    [binary]="true"
                    [ngModel]="isInternal()"
                    (ngModelChange)="isInternal.set($event)"
                    name="is_internal"
                    data-testid="wp-internal-comment-checkbox"
                  />
                  <span>{{ 'WP.INTERNAL_COMMENT' | transloco }}</span>
                </label>
              } @else {
                <span></span>
              }
              <p-button
                type="submit"
                [label]="'WP.POST_COMMENT' | transloco"
                size="small"
                [loading]="posting()"
                [disabled]="!notes().trim()"
              />
            </div>
          </form>
        }

        <div class="space-y-3">
          @for (j of wp.journals; track j.id) {
            <div
              class="rounded-lg border p-3 text-sm"
              [class.border-amber-300]="j.is_internal"
              [class.bg-amber-50]="j.is_internal"
              [class.border-slate-200]="!j.is_internal"
              [class.bg-white]="!j.is_internal"
            >
              <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-slate-500">
                <div class="flex items-center gap-2">
                  <span class="font-semibold text-slate-800">{{ j.user_name || j.user_login }}</span>
                  <span>#{{ j.version }}</span>
                  @if (j.is_internal) {
                    <p-tag [value]="'WP.INTERNAL_BADGE' | transloco" severity="warn" />
                  }
                </div>
                <span>{{ j.created_at | date: 'short' }}</span>
              </div>

              @if (j.changes.length > 0) {
                <ul class="mt-2 space-y-1 border-l-2 border-slate-200 pl-3 text-xs text-slate-600">
                  @for (c of j.changes; track c.id) {
                    <li>
                      <span class="font-semibold text-slate-700">{{ c.field_name }}</span>:
                      <span class="line-through text-slate-400">{{ formatVal(c.old_value) }}</span>
                      →
                      <span class="font-medium text-slate-800">{{ formatVal(c.new_value) }}</span>
                    </li>
                  }
                </ul>
              }

              @if (delegationAttribution(j); as delAttr) {
                <p data-testid="wp-journal-delegation" class="mt-2 text-xs font-medium text-amber-800">
                  {{ delAttr.key | transloco: delAttr.params }}
                </p>
              }

              @if (j.notes) {
                <p class="mt-2 whitespace-pre-wrap text-sm text-slate-800">{{ j.notes }}</p>
              }
            </div>
          } @empty {
            <p class="text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
          }
        </div>
      </div>
    }
  `,
})
export class WpActivityTabComponent {
  private readonly wpApi = inject(WpApiService);
  private readonly store = inject(WpWorkspaceStore);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  @Input() wp: WorkPackageDetailResponse | null = null;

  readonly notes = signal('');
  readonly isInternal = signal(false);
  readonly posting = signal(false);

  readonly canComment = computed(() => {
    if (this.auth.isAdmin()) {
      return true;
    }
    return (
      this.projectCtx.hasPermission('add_work_package_notes') ||
      this.projectCtx.hasPermission('add_internal_comments')
    );
  });

  readonly canAddInternal = computed(
    () => this.auth.isAdmin() || this.projectCtx.hasPermission('add_internal_comments'),
  );

  delegationAttribution(
    j: JournalDto,
  ): { key: string; params: { actual: string; expected: string } } | null {
    const cause = j.cause;
    if (!cause || cause['delegated'] !== true) {
      return null;
    }
    const actual = cause['actual_approver_name'];
    const expected = cause['delegator_name'];
    if (typeof actual !== 'string' || typeof expected !== 'string' || !actual || !expected) {
      return null;
    }
    return {
      key:
        cause['decision'] === 'rejected'
          ? 'APPROVALS.REJECTED_ON_BEHALF'
          : 'APPROVALS.APPROVED_ON_BEHALF',
      params: { actual, expected },
    };
  }

  formatVal(v: unknown): string {
    if (v === null || v === undefined || v === '') {
      return '—';
    }
    if (typeof v === 'object') {
      return JSON.stringify(v);
    }
    return String(v);
  }

  async submitComment(): Promise<void> {
    if (!this.wp || !this.notes().trim() || this.posting()) {
      return;
    }
    this.posting.set(true);
    try {
      await firstValueFrom(
        this.wpApi.createJournal(this.wp.id, {
          notes: this.notes().trim(),
          is_internal: this.canAddInternal() && this.isInternal(),
        }),
      );
      this.notes.set('');
      this.isInternal.set(false);
      await this.store.loadDetail(this.wp.id);
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail: extractApiErrorMessage(err),
      });
    } finally {
      this.posting.set(false);
    }
  }
}
