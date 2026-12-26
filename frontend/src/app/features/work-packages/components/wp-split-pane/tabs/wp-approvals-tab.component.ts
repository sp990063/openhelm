import { CommonModule } from '@angular/common';
import { Component, computed, inject, Input, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { SelectModule } from '@openng/optimus-ui/select';
import { TagModule } from '@openng/optimus-ui/tag';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../../../core/interceptors/error.interceptor';
import {
  ApprovalDecisionDto,
  ApprovalRequestDetailDto,
  WorkPackageDetailResponse,
} from '../../../../../core/models/work-package.models';
import { MetadataService } from '../../../../../core/services/metadata.service';
import { NotificationService } from '../../../../../core/services/notification.service';
import { ProjectContextService } from '../../../../../core/services/project-context.service';
import { WpApiService } from '../../../services/wp-api.service';
import { WpWorkspaceStore } from '../../../state/wp-workspace.store';

@Component({
  selector: 'oh-wp-approvals-tab',
  standalone: true,
  imports: [CommonModule, FormsModule, TranslocoPipe, ButtonModule, TextareaModule, TagModule, SelectModule],
  template: `
    @if (wp) {
      <div class="space-y-4">
        <!-- Request Approval if no active pending request & matching gates exist -->
        @if (!pendingRequest() && availableGateTargets().length > 0 && canRequestApproval()) {
          <div class="flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 bg-slate-50 p-3">
            <p-select
              [options]="availableGateTargets()"
              optionLabel="label"
              optionValue="targetStatusId"
              [ngModel]="selectedTargetStatusId()"
              (ngModelChange)="selectedTargetStatusId.set($event)"
              [placeholder]="'APPROVALS.TARGET_STATUS' | transloco"
              styleClass="w-56 text-sm"
            />
            <p-button
              [label]="'APPROVALS.REQUEST_APPROVAL' | transloco"
              icon="pi pi-send"
              size="small"
              [loading]="acting()"
              [disabled]="!selectedTargetStatusId()"
              (onClick)="requestApproval()"
            />
          </div>
        }

        @for (req of requests(); track req.id) {
          <div
            class="space-y-3 rounded-lg border p-4"
            [class.border-amber-300]="req.status === 'pending'"
            [class.bg-amber-50/40]="req.status === 'pending'"
            [class.border-slate-200]="req.status !== 'pending'"
            [class.bg-white]="req.status !== 'pending'"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div>
                <div class="text-sm font-bold text-slate-900">{{ req.gate_name }}</div>
                <div class="text-xs text-slate-600">
                  {{ statusName(req.from_status_id) }} → {{ statusName(req.target_status_id) }}
                  · {{ 'APPROVALS.STEP' | transloco }} {{ req.current_step_order }} / {{ req.total_steps }}
                </div>
              </div>
              <p-tag [value]="statusTagLabel(req.status)" [severity]="requestSeverity(req.status)" />
            </div>

            <!-- Step Chain 1..N -->
            <div class="space-y-2">
              @for (d of req.decisions; track d.id) {
                <div class="rounded border border-slate-200 bg-white p-2.5 text-xs">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <div class="font-semibold text-slate-800">
                      {{ 'APPROVALS.STEP' | transloco }} {{ d.step_order }}:
                      {{ d.step_name || d.approver_type }}
                      @if (d.expected_approver_login) {
                        <span class="font-normal text-slate-500">({{ d.expected_approver_login }})</span>
                      }
                    </div>
                    <p-tag [value]="d.decision" [severity]="decisionSeverity(d.decision)" />
                  </div>

                  @if (delegationDisplay(d); as delNote) {
                    <div class="mt-1 font-medium text-amber-800">{{ delNote }}</div>
                  }
                  @if (d.actual_approver_login && !d.delegation_note) {
                    <div class="mt-1 text-slate-600">
                      {{ 'APPROVALS.DECIDED_BY' | transloco }}: {{ d.actual_approver_login }}
                    </div>
                  }
                  @if (d.reason) {
                    <div class="mt-1 rounded bg-slate-50 px-2 py-1 text-slate-700">{{ d.reason }}</div>
                  }
                </div>
              }
            </div>

            <!-- Approve / Reject Actions for Pending Request -->
            @if (req.status === 'pending') {
              <div class="space-y-2 border-t border-amber-200 pt-3">
                <label class="block text-xs font-semibold text-slate-700">
                  {{ req.require_comment_on_approve ? ('APPROVALS.REASON_REQUIRED' | transloco) : ('APPROVALS.REASON' | transloco) }}
                </label>
                <textarea
                  pTextarea
                  rows="2"
                  data-testid="approval-reason-input"
                  [ngModel]="reason()"
                  (ngModelChange)="reason.set($event)"
                  [placeholder]="'APPROVALS.REASON_OPTIONAL' | transloco"
                  class="w-full text-sm bg-white"
                ></textarea>

                <div class="flex flex-wrap gap-2">
                  <button
                    type="button"
                    data-testid="approval-approve-btn"
                    [disabled]="acting() || (req.require_comment_on_approve && !reason().trim())"
                    (click)="approve()"
                    class="inline-flex items-center gap-1.5 rounded bg-emerald-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-emerald-700 disabled:opacity-50 cursor-pointer"
                  >
                    <i class="pi pi-check text-xs" aria-hidden="true"></i>
                    <span>{{ 'APPROVALS.APPROVE' | transloco }}</span>
                  </button>

                  <button
                    type="button"
                    data-testid="approval-reject-btn"
                    [disabled]="acting() || !reason().trim()"
                    (click)="reject()"
                    class="inline-flex items-center gap-1.5 rounded bg-red-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-red-700 disabled:opacity-50 cursor-pointer"
                  >
                    <i class="pi pi-times text-xs" aria-hidden="true"></i>
                    <span>{{ 'APPROVALS.REJECT' | transloco }}</span>
                  </button>
                </div>
              </div>
            }
          </div>
        } @empty {
          <p class="text-sm text-slate-500">{{ 'APPROVALS.NO_REQUESTS' | transloco }}</p>
        }
      </div>
    }
  `,
})
export class WpApprovalsTabComponent {
  private readonly wpApi = inject(WpApiService);
  private readonly store = inject(WpWorkspaceStore);
  private readonly metadata = inject(MetadataService);
  private readonly notifications = inject(NotificationService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  @Input() set wp(value: WorkPackageDetailResponse | null) {
    this._wp.set(value);
  }
  get wp(): WorkPackageDetailResponse | null {
    return this._wp();
  }

  private readonly _wp = signal<WorkPackageDetailResponse | null>(null);
  readonly reason = signal('');
  readonly acting = signal(false);
  readonly selectedTargetStatusId = signal<number | null>(null);

  readonly requests = computed<ApprovalRequestDetailDto[]>(() => {
    const list = this.store.approvals();
    if (list.length > 0) {
      return list;
    }
    const pending = this._wp()?.pending_approval;
    return pending ? [pending] : [];
  });

  readonly pendingRequest = computed(() =>
    this.requests().find((r) => r.status === 'pending') ?? null,
  );

  readonly canRequestApproval = computed(
    () => this.auth.isAdmin() || this.projectCtx.hasPermission('edit_work_packages'),
  );

  readonly availableGateTargets = computed(() => {
    const wp = this._wp();
    if (!wp) {
      return [];
    }
    return this.metadata
      .approvalGates()
      .filter((g) => g.enabled && g.type_id === wp.type_id && g.from_status_id === wp.status_id)
      .map((g) => ({
        targetStatusId: g.to_status_id,
        label: `${g.name} → ${this.statusName(g.to_status_id)}`,
      }));
  });

  statusName(statusId: number): string {
    return this.metadata.findStatus(statusId)?.name ?? `#${statusId}`;
  }

  statusTagLabel(status: string): string {
    switch (status) {
      case 'pending':
        return this.transloco.translate('APPROVALS.STATUS_PENDING');
      case 'approved':
        return this.transloco.translate('APPROVALS.STATUS_APPROVED');
      case 'rejected':
        return this.transloco.translate('APPROVALS.STATUS_REJECTED');
      default:
        return status;
    }
  }

  requestSeverity(status: string): 'warn' | 'success' | 'danger' | 'secondary' {
    switch (status) {
      case 'pending':
        return 'warn';
      case 'approved':
        return 'success';
      case 'rejected':
        return 'danger';
      default:
        return 'secondary';
    }
  }

  decisionSeverity(decision: string): 'warn' | 'success' | 'danger' | 'secondary' {
    switch (decision) {
      case 'pending':
        return 'warn';
      case 'approved':
        return 'success';
      case 'rejected':
        return 'danger';
      default:
        return 'secondary';
    }
  }

  delegationDisplay(d: ApprovalDecisionDto): string | null {
    if (d.delegation_note) {
      return d.delegation_note;
    }
    if (d.delegation_id && d.actual_approver_login && d.expected_approver_login) {
      return this.transloco.translate('APPROVALS.APPROVED_ON_BEHALF', {
        actual: d.actual_approver_login,
        expected: d.expected_approver_login,
      });
    }
    return null;
  }

  async requestApproval(): Promise<void> {
    const wp = this._wp();
    const target = this.selectedTargetStatusId();
    if (!wp || !target || this.acting()) {
      return;
    }
    this.acting.set(true);
    try {
      await firstValueFrom(this.wpApi.requestApproval(wp.id, target));
      await Promise.all([
        this.store.loadDetail(wp.id),
        this.store.loadWorkPackages(),
        this.notifications.refreshPendingApprovals(),
      ]);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
      });
    } catch (err) {
      this.toastError(err);
    } finally {
      this.acting.set(false);
    }
  }

  async approve(): Promise<void> {
    const wp = this._wp();
    if (!wp || this.acting()) {
      return;
    }
    const pend = this.pendingRequest();
    if (pend?.require_comment_on_approve && !this.reason().trim()) {
      return;
    }
    this.acting.set(true);
    try {
      await firstValueFrom(this.wpApi.approve(wp.id, this.reason()));
      this.reason.set('');
      await Promise.all([
        this.store.loadDetail(wp.id),
        this.store.loadWorkPackages(),
        this.notifications.refreshPendingApprovals(),
      ]);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
      });
    } catch (err) {
      this.toastError(err);
    } finally {
      this.acting.set(false);
    }
  }

  async reject(): Promise<void> {
    const wp = this._wp();
    const reasonText = this.reason().trim();
    if (!wp || !reasonText || this.acting()) {
      return;
    }
    this.acting.set(true);
    try {
      await firstValueFrom(this.wpApi.reject(wp.id, reasonText));
      this.reason.set('');
      await Promise.all([
        this.store.loadDetail(wp.id),
        this.store.loadWorkPackages(),
        this.notifications.refreshPendingApprovals(),
      ]);
      this.messageService.add({
        severity: 'info',
        summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
      });
    } catch (err) {
      this.toastError(err);
    } finally {
      this.acting.set(false);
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
