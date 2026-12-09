import { CommonModule } from '@angular/common';
import { Component, inject, OnInit } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { TagModule } from 'primeng/tag';
import { AuthStore } from '../../core/auth/auth.store';
import { NotificationService } from '../../core/services/notification.service';

@Component({
  selector: 'oh-my-page',
  standalone: true,
  imports: [CommonModule, RouterLink, TranslocoPipe, TagModule],
  template: `
    <div class="space-y-6">
      <div>
        <h1 class="text-2xl font-bold text-slate-900">{{ 'MY_PAGE.TITLE' | transloco }}</h1>
        <p class="mt-1 text-sm text-slate-600">
          {{ 'MY_PAGE.WELCOME' | transloco }}, <span class="font-semibold">{{ auth.displayName() }}</span>
        </p>
      </div>

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <!-- Pending My Approval -->
        <section class="rounded-lg border border-slate-200 bg-white p-5 shadow-xs">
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
                  class="block rounded border border-slate-200 p-3 text-sm no-underline hover:bg-slate-50"
                >
                  <div class="font-semibold text-slate-900">#{{ item.work_package_id }} {{ item.work_package_subject }}</div>
                  <div class="text-xs text-slate-600">{{ item.project_name }} · {{ item.gate_name }}</div>
                </a>
              }
            </div>
          }
        </section>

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
                <div class="rounded border border-slate-100 bg-slate-50 p-2.5 text-xs">
                  <span class="font-semibold text-slate-800">{{ n.reason }}</span>
                  <span class="ml-2 text-slate-500">{{ n.resource_type }} #{{ n.resource_id }}</span>
                </div>
              }
            </div>
          }
        </section>
      </div>

      <div class="rounded-lg border border-sky-200 bg-sky-50 px-4 py-3 text-xs text-sky-900">
        {{ 'MY_PAGE.M2_2_NOTICE' | transloco }}
      </div>
    </div>
  `,
})
export class MyPageComponent implements OnInit {
  readonly auth = inject(AuthStore);
  readonly notifications = inject(NotificationService);

  ngOnInit(): void {
    void this.notifications.loadInitial();
  }
}
