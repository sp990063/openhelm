import { computed, inject, Injectable, OnDestroy, signal } from '@angular/core';
import { catchError, firstValueFrom, of } from 'rxjs';
import { NotificationDto, NotificationListResponse, PendingApprovalItemDto } from '../models/shell.models';
import { ApiClientService } from './api-client.service';

@Injectable({ providedIn: 'root' })
export class NotificationService implements OnDestroy {
  private readonly api = inject(ApiClientService);

  private socket: WebSocket | null = null;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private activeToken: string | null = null;

  readonly notifications = signal<NotificationDto[]>([]);
  readonly unreadCount = signal<number>(0);
  readonly pendingApprovals = signal<PendingApprovalItemDto[]>([]);
  readonly wsConnected = signal<boolean>(false);

  readonly totalAttentionCount = computed(
    () => this.unreadCount() + this.pendingApprovals().length,
  );

  async loadInitial(): Promise<void> {
    const [notifRes, pendingRes] = await Promise.all([
      firstValueFrom(
        this.api
          .get<NotificationListResponse>('/notifications', { limit: 20 })
          .pipe(catchError(() => of<NotificationListResponse>({ items: [], unread_count: 0 }))),
      ),
      firstValueFrom(
        this.api
          .get<PendingApprovalItemDto[]>('/approvals/pending')
          .pipe(catchError(() => of<PendingApprovalItemDto[]>([]))),
      ),
    ]);
    this.notifications.set(notifRes.items);
    this.unreadCount.set(notifRes.unread_count);
    this.pendingApprovals.set(pendingRes);
  }

  async markRead(id: number): Promise<void> {
    const updated = await firstValueFrom(this.api.post<NotificationDto>(`/notifications/${id}/read`));
    this.notifications.update((list) => list.map((n) => (n.id === id ? updated : n)));
    this.unreadCount.set(this.notifications().filter((n) => !n.read_at).length);
  }

  async markAllRead(): Promise<void> {
    await firstValueFrom(this.api.post('/notifications/read-all'));
    const now = new Date().toISOString();
    this.notifications.update((list) => list.map((n) => ({ ...n, read_at: n.read_at ?? now })));
    this.unreadCount.set(0);
  }

  connectWs(token: string): void {
    if (!token || typeof WebSocket === 'undefined') {
      return;
    }
    if (this.activeToken === token && this.socket && this.socket.readyState === WebSocket.OPEN) {
      return;
    }
    this.disconnect();
    this.activeToken = token;
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const wsUrl = `${proto}//${window.location.host}/api/v1/ws/notifications?token=${encodeURIComponent(token)}`;
    try {
      const ws = new WebSocket(wsUrl);
      this.socket = ws;
      ws.onopen = () => this.wsConnected.set(true);
      ws.onmessage = (evt) => {
        try {
          const item = JSON.parse(String(evt.data)) as NotificationDto;
          this.notifications.update((curr) => [item, ...curr.filter((n) => n.id !== item.id)]);
          if (!item.read_at) {
            this.unreadCount.update((c) => c + 1);
          }
        } catch {
          // Ignore malformed frame
        }
      };
      ws.onerror = () => {
        this.wsConnected.set(false);
      };
      ws.onclose = () => {
        this.wsConnected.set(false);
        this.socket = null;
      };
    } catch {
      this.wsConnected.set(false);
    }
  }

  disconnect(): void {
    this.activeToken = null;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    if (this.socket) {
      try {
        this.socket.close();
      } catch {
        // Ignore
      }
      this.socket = null;
    }
    this.wsConnected.set(false);
  }

  clear(): void {
    this.disconnect();
    this.notifications.set([]);
    this.unreadCount.set(0);
    this.pendingApprovals.set([]);
  }

  ngOnDestroy(): void {
    this.disconnect();
  }
}
