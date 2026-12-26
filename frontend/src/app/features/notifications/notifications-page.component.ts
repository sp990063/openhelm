import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { NotificationDto } from '../../core/models/shell.models';
import { NotificationService } from '../../core/services/notification.service';
import { ProjectContextService } from '../../core/services/project-context.service';

@Component({
  selector: 'oh-notifications-page',
  standalone: true,
  imports: [CommonModule, FormsModule, TranslocoPipe, ButtonModule, CheckboxModule],
  template: `
    <div class="mx-auto max-w-4xl space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'NOTIFICATIONS.TITLE' | transloco }}</h1>
        <div class="flex items-center gap-3">
          <label class="flex items-center gap-2 text-sm cursor-pointer">
            <p-checkbox [binary]="true" [ngModel]="unreadOnly()" (ngModelChange)="unreadOnly.set($event)" />
            <span>{{ 'NOTIFICATIONS.UNREAD_ONLY' | transloco }}</span>
          </label>
          <p-button
            [label]="'NOTIFICATIONS.MARK_ALL_READ' | transloco"
            size="small"
            (onClick)="notifications.markAllRead()"
          />
        </div>
      </div>

      <div class="rounded-lg border border-slate-200 bg-white divide-y divide-slate-100">
        @for (n of filtered(); track n.id) {
          <div class="flex items-center justify-between gap-3 p-4" [class.bg-sky-50]="!n.read_at">
            <button
              type="button"
              (click)="openNotification(n)"
              class="min-w-0 flex-1 text-left cursor-pointer hover:underline"
            >
              <div class="text-sm font-semibold text-slate-900">
                @if (notifications.isKnownReason(n.reason)) {
                  {{ notifications.reasonLabelKey(n.reason) | transloco }}
                } @else {
                  {{ n.reason }}
                }
              </div>
              <div class="text-xs text-slate-600">
                #{{ n.resource_id }}
                @if (n.payload['subject']) {
                  <span> · {{ n.payload['subject'] }}</span>
                }
                <span> · {{ n.created_at | date: 'short' }}</span>
              </div>
            </button>
            <div class="flex shrink-0 items-center gap-2">
              <p-button
                [label]="'NOTIFICATIONS.OPEN_WP' | transloco"
                [text]="true"
                size="small"
                (onClick)="openNotification(n)"
              />
              @if (!n.read_at) {
                <p-button
                  [label]="'NOTIFICATIONS.MARK_READ' | transloco"
                  [text]="true"
                  size="small"
                  (onClick)="notifications.markRead(n.id)"
                />
              }
            </div>
          </div>
        } @empty {
          <div class="p-6 text-center text-sm text-slate-500">{{ 'NOTIFICATIONS.EMPTY' | transloco }}</div>
        }
      </div>
    </div>
  `,
})
export class NotificationsPageComponent implements OnInit {
  readonly notifications = inject(NotificationService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly router = inject(Router);
  readonly unreadOnly = signal(false);

  filtered() {
    const all = this.notifications.notifications();
    return this.unreadOnly() ? all.filter((n) => !n.read_at) : all;
  }

  ngOnInit(): void {
    void this.notifications.loadInitial();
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
}
