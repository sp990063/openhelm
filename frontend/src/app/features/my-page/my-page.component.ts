import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { TagModule } from 'primeng/tag';
import { catchError, firstValueFrom, of } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import {
  DashboardWidgetDto,
  NotificationDto,
  WorkPackageDto,
  WorkPackageListResponse,
} from '../../core/models/shell.models';
import { ApiClientService } from '../../core/services/api-client.service';
import { NotificationService } from '../../core/services/notification.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { ProjectApiService } from '../projects/services/project-api.service';

@Component({
  selector: 'oh-my-page',
  standalone: true,
  imports: [CommonModule, RouterLink, TranslocoPipe, TagModule],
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

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        @for (w of widgets(); track w.id) {
          @if (w.identifier === 'pending_my_approval') {
            <section
              data-widget-identifier="pending_my_approval"
              class="rounded-lg border border-amber-200 bg-white p-5 shadow-xs"
            >
              <div class="mb-3 flex items-center justify-between">
                <h2 class="text-base font-semibold text-slate-800">{{ 'MY_PAGE.PENDING_APPROVALS' | transloco }}</h2>
                <p-tag [value]="'' + notifications.pendingApprovals().length" severity="warn" />
              </div>
              @if (notifications.pendingApprovals().length === 0) {
                <p class="text-sm text-slate-500">{{ 'MY_PAGE.NO_PENDING_APPROVALS' | transloco }}</p>
              } @else {
                <div class="space-y-2">
                  @for (item of notifications.pendingApprovals(); track item.request_id) {
                    <a
                      [routerLink]="['/projects', item.project_identifier, 'work-packages', 'details', item.work_package_id, 'approvals']"
                      class="block rounded border border-amber-200 bg-amber-50/40 p-3 text-sm no-underline hover:bg-amber-50"
                    >
                      <div class="flex items-center justify-between gap-2">
                        <span class="font-semibold text-slate-900">
                          #{{ item.work_package_id }} {{ item.work_package_subject }}
                        </span>
                        <span class="text-xs font-medium text-[#1A67A3]">
                          {{ 'MY_PAGE.QUICK_APPROVE' | transloco }} →
                        </span>
                      </div>
                      <div class="mt-0.5 text-xs text-slate-600">
                        {{ item.project_name }} · {{ item.gate_name }} ({{ item.from_status_name }} → {{ item.target_status_name }})
                      </div>
                      @if (item.delegated_for_login) {
                        <div class="mt-1 text-xs font-medium text-amber-800">
                          {{ 'APPROVALS.DELEGATED_FOR' | transloco }}: {{ item.delegated_for_login }}
                        </div>
                      }
                    </a>
                  }
                </div>
              }
            </section>
          } @else if (w.identifier === 'my_work_packages') {
            <section
              data-widget-identifier="my_work_packages"
              class="rounded-lg border border-slate-200 bg-white p-5 shadow-xs"
            >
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
            </section>
          } @else {
            <section
              [attr.data-widget-identifier]="w.identifier"
              class="rounded-lg border border-slate-200 bg-white p-5 shadow-xs"
            >
              <h2 class="text-base font-semibold text-slate-800">{{ w.title || w.identifier }}</h2>
            </section>
          }
        }
      </div>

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
  private readonly api = inject(ApiClientService);
  private readonly router = inject(Router);

  readonly widgets = signal<DashboardWidgetDto[]>([
    { id: 'pending_my_approval', identifier: 'pending_my_approval' },
    { id: 'my_work_packages', identifier: 'my_work_packages' },
  ]);
  readonly myWorkPackages = signal<WorkPackageDto[]>([]);
  readonly loadingWps = signal(false);

  ngOnInit(): void {
    void this.loadAll();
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
        this.widgets.set(dash.widgets as DashboardWidgetDto[]);
      }
      this.myWorkPackages.set(wpRes.items);
    } finally {
      this.loadingWps.set(false);
    }
  }
}
