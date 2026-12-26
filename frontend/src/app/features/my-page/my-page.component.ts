import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router, RouterLink } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { TagModule } from '@openng/optimus-ui/tag';
import { catchError, firstValueFrom, of } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import {
  DashboardWidgetDto,
  NotificationDto,
  PendingApprovalItemDto,
  WorkPackageDto,
  WorkPackageListResponse,
} from '../../core/models/shell.models';
import { TimeEntryDto } from '../../core/models/time-costs.models';
import { ApiClientService } from '../../core/services/api-client.service';
import { NotificationService } from '../../core/services/notification.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import {
  DashboardGridComponent,
  DashboardGridSaveEvent,
} from '../../shared/components/dashboard-grid/dashboard-grid.component';
import { MY_PAGE_WIDGET_CATALOG } from '../../shared/components/dashboard-grid/dashboard-grid.models';
import { GfmMarkdownComponent } from '../../shared/components/gfm-markdown.component';
import { ProjectApiService } from '../projects/services/project-api.service';
import { TimeCostsApiService } from '../time-costs/services/time-costs-api.service';
import { WpApiService } from '../work-packages/services/wp-api.service';

const DEFAULT_MY_PAGE_WIDGETS: DashboardWidgetDto[] = [
  {
    id: 'pending_my_approval',
    identifier: 'pending_my_approval',
    title: 'Pending My Approval',
    start_row: 1,
    end_row: 3,
    start_column: 1,
    end_column: 3,
    options: {},
  },
  {
    id: 'my_work_packages',
    identifier: 'my_work_packages',
    title: 'My Work Packages',
    start_row: 1,
    end_row: 4,
    start_column: 3,
    end_column: 5,
    options: { filter: 'assigned_to_me' },
  },
];

@Component({
  selector: 'oh-my-page',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    RouterLink,
    TranslocoPipe,
    TagModule,
    ButtonModule,
    InputTextModule,
    DashboardGridComponent,
    GfmMarkdownComponent,
  ],
  template: `
    <div class="space-y-6">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h1 class="text-2xl font-bold text-slate-900">{{ 'MY_PAGE.TITLE' | transloco }}</h1>
          <p class="mt-1 text-sm text-slate-600">
            {{ 'MY_PAGE.WELCOME' | transloco }}, <span class="font-semibold">{{ auth.displayName() }}</span>
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <a
            routerLink="/projects"
            class="rounded border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 no-underline hover:bg-slate-50"
          >
            {{ 'NAV.PROJECTS' | transloco }}
          </a>
          <a
            routerLink="/work-packages"
            class="rounded bg-[#1A67A3] px-3 py-1.5 text-xs font-medium text-white no-underline hover:bg-[#155689]"
          >
            {{ 'NAV.WORK_PACKAGES' | transloco }}
          </a>
        </div>
      </div>

      <oh-dashboard-grid
        [widgets]="widgets()"
        [catalog]="widgetCatalog"
        [columnCount]="columnCount()"
        [canEdit]="true"
        (gridChange)="saveGrid($event)"
        (resetRequested)="resetGrid()"
      >
        <ng-template #widgetBody let-w>
          @if (w.identifier === 'pending_my_approval') {
            <div class="mb-3 flex items-center justify-between">
              <h2 class="text-base font-semibold text-slate-800">{{ 'MY_PAGE.PENDING_APPROVALS' | transloco }}</h2>
              <p-tag [value]="'' + notifications.pendingApprovals().length" severity="warn" />
            </div>
            @if (notifications.pendingApprovals().length === 0) {
              <p class="text-sm text-slate-500">{{ 'MY_PAGE.NO_PENDING_APPROVALS' | transloco }}</p>
            } @else {
              <div class="space-y-3">
                @for (item of notifications.pendingApprovals(); track item.request_id) {
                  <div class="rounded border border-amber-200 bg-amber-50/40 p-3 text-sm space-y-2">
                    <div class="flex items-center justify-between gap-2">
                      <a
                        [routerLink]="['/projects', item.project_identifier, 'work-packages', 'details', item.work_package_id, 'approvals']"
                        class="font-semibold text-slate-900 no-underline hover:text-[#1A67A3]"
                      >
                        #{{ item.work_package_id }} {{ item.work_package_subject }}
                      </a>
                      <a
                        [routerLink]="['/projects', item.project_identifier, 'work-packages', 'details', item.work_package_id, 'approvals']"
                        class="text-xs font-medium text-[#1A67A3] no-underline hover:underline"
                      >
                        {{ 'MY_PAGE.QUICK_APPROVE' | transloco }} →
                      </a>
                    </div>
                    <div class="text-xs text-slate-600">
                      {{ item.project_name }} · {{ item.gate_name }} ({{ item.from_status_name }} → {{ item.target_status_name }})
                    </div>
                    @if (item.delegated_for_login) {
                      <div class="text-xs font-medium text-amber-800">
                        {{ 'APPROVALS.DELEGATED_FOR' | transloco }}: {{ item.delegated_for_login }}
                      </div>
                    }
                    <div class="flex flex-wrap items-center gap-2 pt-1">
                      <input
                        type="text"
                        pInputText
                        data-testid="approval-reason-input"
                        [ngModel]="approvalReasons()[item.request_id] || ''"
                        (ngModelChange)="setApprovalReason(item.request_id, $event)"
                        [placeholder]="'APPROVALS.REASON_PLACEHOLDER' | transloco"
                        class="min-w-44 flex-1 text-xs"
                      />
                      <button
                        type="button"
                        pButton
                        size="small"
                        severity="success"
                        data-testid="approval-approve-btn"
                        [disabled]="actingRequestId() === item.request_id"
                        (click)="approvePending(item)"
                      >
                        {{ 'APPROVALS.APPROVE' | transloco }}
                      </button>
                      <button
                        type="button"
                        pButton
                        size="small"
                        severity="danger"
                        data-testid="approval-reject-btn"
                        [disabled]="actingRequestId() === item.request_id || !(approvalReasons()[item.request_id] || '').trim()"
                        (click)="rejectPending(item)"
                      >
                        {{ 'APPROVALS.REJECT' | transloco }}
                      </button>
                    </div>
                  </div>
                }
              </div>
            }
          } @else if (w.identifier === 'my_work_packages') {
            <div class="mb-3 flex items-center justify-between">
              <h2 class="text-base font-semibold text-slate-800">{{ 'MY_PAGE.MY_WORK_PACKAGES' | transloco }}</h2>
              <p-tag [value]="'' + myWorkPackages().length" severity="info" />
            </div>
            @if (loadingWps()) {
              <p class="text-sm text-slate-500">{{ 'COMMON.LOADING' | transloco }}</p>
            } @else if (myWorkPackages().length === 0) {
              <p class="text-sm text-slate-500">{{ 'MY_PAGE.NO_MY_WORK_PACKAGES' | transloco }}</p>
            } @else {
              <div class="space-y-2">
                @for (wp of myWorkPackages(); track wp.id) {
                  <a
                    [routerLink]="['/projects', wp.project_identifier, 'work-packages', 'details', wp.id, 'overview']"
                    class="flex items-center justify-between gap-3 rounded border border-slate-200 p-3 text-sm no-underline hover:bg-slate-50"
                  >
                    <div class="min-w-0">
                      <div class="font-semibold text-slate-900 truncate">
                        <span class="font-mono text-[#1A67A3]">#{{ wp.id }}</span>
                        {{ wp.subject }}
                      </div>
                      <div class="text-xs text-slate-500 truncate">{{ wp.project_name }} · {{ wp.type_name }}</div>
                    </div>
                    <span
                      class="shrink-0 rounded px-2 py-0.5 text-xs font-medium text-white"
                      [style.background-color]="wp.status_color"
                    >
                      {{ wp.status_name }}
                    </span>
                  </a>
                }
              </div>
            }
          } @else if (w.identifier === 'reported_work_packages') {
            <div class="mb-3 flex items-center justify-between">
              <h2 class="text-base font-semibold text-slate-800">{{ 'DASHBOARD.WIDGET_REPORTED_WPS' | transloco }}</h2>
              <p-tag [value]="'' + reportedWps().length" severity="secondary" />
            </div>
            @if (reportedWps().length === 0) {
              <p class="text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
            } @else {
              <div class="space-y-1.5">
                @for (wp of reportedWps().slice(0, 8); track wp.id) {
                  <a
                    [routerLink]="['/projects', wp.project_identifier, 'work-packages', 'details', wp.id, 'overview']"
                    class="flex items-center justify-between gap-2 rounded border border-slate-100 p-2 text-xs no-underline hover:bg-slate-50"
                  >
                    <span class="truncate font-medium text-slate-800">#{{ wp.id }} {{ wp.subject }}</span>
                    <span class="shrink-0 rounded px-1.5 py-0.5 text-[11px] text-white" [style.background-color]="wp.status_color">{{ wp.status_name }}</span>
                  </a>
                }
              </div>
            }
          } @else if (w.identifier === 'watched_work_packages') {
            <div class="mb-3 flex items-center justify-between">
              <h2 class="text-base font-semibold text-slate-800">{{ 'DASHBOARD.WIDGET_WATCHED_WPS' | transloco }}</h2>
              <p-tag [value]="'' + watchedWps().length" severity="secondary" />
            </div>
            @if (watchedWps().length === 0) {
              <p class="text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
            } @else {
              <div class="space-y-1.5">
                @for (wp of watchedWps().slice(0, 8); track wp.id) {
                  <a
                    [routerLink]="['/projects', wp.project_identifier, 'work-packages', 'details', wp.id, 'overview']"
                    class="flex items-center justify-between gap-2 rounded border border-slate-100 p-2 text-xs no-underline hover:bg-slate-50"
                  >
                    <span class="truncate font-medium text-slate-800">#{{ wp.id }} {{ wp.subject }}</span>
                    <span class="shrink-0 rounded px-1.5 py-0.5 text-[11px] text-white" [style.background-color]="wp.status_color">{{ wp.status_name }}</span>
                  </a>
                }
              </div>
            }
          } @else if (w.identifier === 'time_entries_summary' || w.identifier === 'time_entries_current_user') {
            <div class="mb-3 flex items-center justify-between">
              <h2 class="text-base font-semibold text-slate-800">{{ 'DASHBOARD.WIDGET_MY_TIME' | transloco }}</h2>
              <a routerLink="/time-costs" class="text-xs font-medium text-[#1A67A3] hover:underline">{{ 'NAV.TIME_COSTS' | transloco }}</a>
            </div>
            <div class="mb-2 text-lg font-bold text-slate-900">{{ myTotalHours() | number: '1.2-2' }} h</div>
            <div class="space-y-1.5">
              @for (te of myTimeEntries().slice(0, 5); track te.id) {
                <div class="flex items-center justify-between rounded border border-slate-100 px-2.5 py-1.5 text-xs">
                  <span class="truncate text-slate-700">{{ te.project_name }} · {{ te.activity_name }}</span>
                  <span class="font-mono font-semibold text-slate-900">{{ te.hours | number: '1.2-2' }} h</span>
                </div>
              }
            </div>
          } @else if (w.identifier === 'custom_text') {
            <h2 class="mb-2 text-base font-semibold text-slate-800">{{ w.title || ('DASHBOARD.WIDGET_CUSTOM_TEXT' | transloco) }}</h2>
            <oh-gfm-markdown [markdown]="customTextMarkdown(w)" />
          } @else if (w.identifier === 'recent_notifications') {
            <h2 class="mb-2 text-base font-semibold text-slate-800">{{ 'MY_PAGE.RECENT_NOTIFICATIONS' | transloco }}</h2>
            <p class="text-xs text-slate-600">{{ notifications.unreadCount() }} {{ 'NOTIFICATIONS.UNREAD' | transloco }}</p>
          } @else {
            <h2 class="mb-2 text-base font-semibold text-slate-800">{{ w.title || w.identifier }}</h2>
            <a routerLink="/work-packages" class="text-xs font-medium text-[#1A67A3] hover:underline">
              {{ 'NAV.WORK_PACKAGES' | transloco }} →
            </a>
          }
        </ng-template>
      </oh-dashboard-grid>

      <!-- Recent Notifications -->
      <section class="rounded-lg border border-slate-200 bg-white p-5 shadow-xs">
        <div class="mb-3 flex items-center justify-between">
          <h2 class="text-base font-semibold text-slate-800">{{ 'MY_PAGE.RECENT_NOTIFICATIONS' | transloco }}</h2>
          <a routerLink="/notifications" class="text-xs font-medium text-[#1A67A3] hover:underline">
            {{ 'NOTIFICATIONS.VIEW_ALL' | transloco }}
          </a>
        </div>
        @if (notifications.notifications().length === 0) {
          <p class="text-sm text-slate-500">{{ 'NOTIFICATIONS.EMPTY' | transloco }}</p>
        } @else {
          <div class="space-y-2">
            @for (n of notifications.notifications().slice(0, 5); track n.id) {
              <button
                type="button"
                (click)="openNotification(n)"
                class="flex w-full items-center justify-between gap-2 rounded border border-slate-100 bg-slate-50 p-2.5 text-left text-xs hover:bg-slate-100 cursor-pointer"
              >
                <div class="min-w-0">
                  <span class="font-semibold text-slate-800">
                    @if (notifications.isKnownReason(n.reason)) {
                      {{ notifications.reasonLabelKey(n.reason) | transloco }}
                    } @else {
                      {{ n.reason }}
                    }
                  </span>
                  <span class="ml-2 text-slate-600">#{{ n.resource_id }}</span>
                  @if (n.payload['subject']) {
                    <span class="ml-1 text-slate-500">· {{ n.payload['subject'] }}</span>
                  }
                </div>
                <span class="shrink-0 text-[11px] text-slate-400">{{ n.created_at | date: 'short' }}</span>
              </button>
            }
          </div>
        }
      </section>
    </div>
  `,
})
export class MyPageComponent implements OnInit {
  readonly auth = inject(AuthStore);
  readonly notifications = inject(NotificationService);
  private readonly projectApi = inject(ProjectApiService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly tcApi = inject(TimeCostsApiService);
  private readonly wpApi = inject(WpApiService);
  private readonly api = inject(ApiClientService);
  private readonly router = inject(Router);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly widgetCatalog = MY_PAGE_WIDGET_CATALOG;
  readonly widgets = signal<DashboardWidgetDto[]>(DEFAULT_MY_PAGE_WIDGETS);
  readonly columnCount = signal(4);
  readonly myWorkPackages = signal<WorkPackageDto[]>([]);
  readonly reportedWps = signal<WorkPackageDto[]>([]);
  readonly watchedWps = signal<WorkPackageDto[]>([]);
  readonly myTimeEntries = signal<TimeEntryDto[]>([]);
  readonly myTotalHours = signal(0);
  readonly loadingWps = signal(false);

  readonly approvalReasons = signal<Record<number, string>>({});
  readonly actingRequestId = signal<number | null>(null);

  ngOnInit(): void {
    void this.loadAll();
  }

  customTextMarkdown(w: DashboardWidgetDto): string {
    const opts = (w.options ?? {}) as Record<string, unknown>;
    return String(opts['markdown'] ?? '');
  }

  setApprovalReason(requestId: number, value: string): void {
    this.approvalReasons.update((m) => ({ ...m, [requestId]: value }));
  }

  async approvePending(item: PendingApprovalItemDto): Promise<void> {
    this.actingRequestId.set(item.request_id);
    try {
      const reason = this.approvalReasons()[item.request_id];
      await firstValueFrom(this.wpApi.approve(item.work_package_id, reason));
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('DASHBOARD.APPROVE_SUCCESS'),
      });
      await this.notifications.refreshPendingApprovals();
    } catch (err) {
      this.messageService.add({ severity: 'error', summary: extractApiErrorMessage(err) });
    } finally {
      this.actingRequestId.set(null);
    }
  }

  async rejectPending(item: PendingApprovalItemDto): Promise<void> {
    const reason = (this.approvalReasons()[item.request_id] ?? '').trim();
    if (!reason) {
      return;
    }
    this.actingRequestId.set(item.request_id);
    try {
      await firstValueFrom(this.wpApi.reject(item.work_package_id, reason));
      this.messageService.add({
        severity: 'info',
        summary: this.transloco.translate('DASHBOARD.REJECT_SUCCESS'),
      });
      await this.notifications.refreshPendingApprovals();
    } catch (err) {
      this.messageService.add({ severity: 'error', summary: extractApiErrorMessage(err) });
    } finally {
      this.actingRequestId.set(null);
    }
  }

  async saveGrid(event: DashboardGridSaveEvent): Promise<void> {
    const prev = this.widgets();
    this.widgets.set(event.widgets);
    this.columnCount.set(event.column_count);
    try {
      const saved = await firstValueFrom(
        this.projectApi.updateMyPageDashboard({
          name: 'My Page',
          row_count: event.row_count,
          column_count: event.column_count,
          widgets: event.widgets,
        }),
      );
      if (Array.isArray(saved.widgets)) {
        this.widgets.set(saved.widgets as DashboardWidgetDto[]);
      }
    } catch (err) {
      this.widgets.set(prev);
      this.messageService.add({ severity: 'error', summary: extractApiErrorMessage(err) });
    }
  }

  async resetGrid(): Promise<void> {
    await this.saveGrid({
      widgets: DEFAULT_MY_PAGE_WIDGETS,
      row_count: 6,
      column_count: 4,
    });
  }

  async openNotification(n: NotificationDto): Promise<void> {
    if (!n.read_at) {
      void this.notifications.markRead(n.id);
    }
    const route = await this.notifications.resolveNotificationRouteAsync(n, this.projectCtx.projects());
    if (route) {
      void this.router.navigate(route);
    }
  }

  private async loadSecondaryWidgets(widgets: DashboardWidgetDto[]): Promise<void> {
    const idents = new Set(widgets.map((w) => w.identifier));
    const userId = this.auth.user()?.id;
    const tasks: Promise<void>[] = [];

    if (idents.has('reported_work_packages') && userId) {
      tasks.push(
        firstValueFrom(
          this.api
            .get<WorkPackageListResponse>('/work-packages', {
              filters: JSON.stringify([{ field: 'author_id', operator: '=', values: [String(userId)] }]),
              limit: 10,
            })
            .pipe(catchError(() => of<WorkPackageListResponse>({ items: [], total: 0, has_more: false, next_cursor: null }))),
        ).then((r) => this.reportedWps.set(r.items)),
      );
    }

    if (idents.has('watched_work_packages')) {
      tasks.push(
        firstValueFrom(
          this.api
            .get<WorkPackageListResponse>('/work-packages', {
              filters: JSON.stringify([{ field: 'watcher_id', operator: '=', values: ['me'] }]),
              limit: 10,
            })
            .pipe(catchError(() => of<WorkPackageListResponse>({ items: [], total: 0, has_more: false, next_cursor: null }))),
        ).then((r) => this.watchedWps.set(r.items)),
      );
    }

    if (idents.has('time_entries_summary') || idents.has('time_entries_current_user')) {
      tasks.push(
        firstValueFrom(
          this.tcApi
            .listTimeEntries(userId ? { user_id: userId, page_size: 10 } : { page_size: 10 })
            .pipe(catchError(() => of({ items: [], total: 0, page: 1, page_size: 10 }))),
        ).then((r) => {
          this.myTimeEntries.set(r.items);
          this.myTotalHours.set(r.items.reduce((acc, i) => acc + i.hours, 0));
        }),
      );
    }

    await Promise.all(tasks);
  }

  private async loadAll(): Promise<void> {
    this.loadingWps.set(true);
    try {
      const filters = JSON.stringify([
        { field: 'assigned_to_id', operator: '=', values: ['me'] },
        { field: 'status_id', operator: 'o', values: [] },
      ]);
      const [, dash, wpRes] = await Promise.all([
        this.notifications.loadInitial(),
        firstValueFrom(this.projectApi.getMyPageDashboard().pipe(catchError(() => of(null)))),
        firstValueFrom(
          this.api
            .get<WorkPackageListResponse>('/work-packages', { filters, limit: 20 })
            .pipe(catchError(() => of<WorkPackageListResponse>({ items: [], total: 0, has_more: false, next_cursor: null }))),
        ),
      ]);
      if (dash && Array.isArray(dash.widgets) && dash.widgets.length > 0) {
        const list = dash.widgets as DashboardWidgetDto[];
        this.widgets.set(list);
        this.columnCount.set(dash.column_count || 4);
        void this.loadSecondaryWidgets(list);
      }
      this.myWorkPackages.set(wpRes.items);
    } finally {
      this.loadingWps.set(false);
    }
  }
}
