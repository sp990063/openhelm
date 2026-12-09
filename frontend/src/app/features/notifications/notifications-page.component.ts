import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from 'primeng/button';
import { CheckboxModule } from 'primeng/checkbox';
import { FormsModule } from '@angular/forms';
import { NotificationService } from '../../core/services/notification.service';

@Component({
  selector: 'oh-notifications-page',
  standalone: true,
  imports: [CommonModule, FormsModule, TranslocoPipe, ButtonModule, CheckboxModule],
  template: `
    <div class="mx-auto max-w-4xl space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'NOTIFICATIONS.TITLE' | transloco }}</h1>
        <div class="flex items-center gap-3">
          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="unreadOnly()" (ngModelChange)="unreadOnly.set($event)" />
            <span>{{ 'NOTIFICATIONS.UNREAD_ONLY' | transloco }}</span>
          </label>
          <p-button [label]="'NOTIFICATIONS.MARK_ALL_READ' | transloco" size="small" (onClick)="notifications.markAllRead()" />
        </div>
      </div>

      <div class="rounded-lg border border-slate-200 bg-white divide-y divide-slate-100">
        @for (n of filtered(); track n.id) {
          <div class="flex items-center justify-between gap-3 p-4" [class.bg-sky-50]="!n.read_at">
            <div>
              <div class="text-sm font-semibold text-slate-900">{{ n.reason }}</div>
              <div class="text-xs text-slate-500">{{ n.resource_type }} #{{ n.resource_id }} · {{ n.created_at | date: 'short' }}</div>
            </div>
            @if (!n.read_at) {
              <p-button [label]="'NOTIFICATIONS.MARK_READ' | transloco" [text]="true" size="small" (onClick)="notifications.markRead(n.id)" />
            }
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
  readonly unreadOnly = signal(false);

  filtered() {
    const all = this.notifications.notifications();
    return this.unreadOnly() ? all.filter((n) => !n.read_at) : all;
  }

  ngOnInit(): void {
    void this.notifications.loadInitial();
  }
}
