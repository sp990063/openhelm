import { computed, inject, Injectable, OnDestroy, signal } from '@angular/core';
import { catchError, firstValueFrom, of } from 'rxjs';
import {
  NotificationDto,
  NotificationListResponse,
  PendingApprovalItemDto,
  ProjectDto,
  WorkPackageDto,
} from '../models/shell.models';
import { ApiClientService } from './api-client.service';

const REASON_KEY_MAP: Record<string, string> = {
  assigned: 'NOTIFICATIONS.REASON_ASSIGNED',
  updated: 'NOTIFICATIONS.REASON_UPDATED',
  commented: 'NOTIFICATIONS.REASON_COMMENTED',
  internal_comment: 'NOTIFICATIONS.REASON_INTERNAL_COMMENT',
  approval_requested: 'NOTIFICATIONS.REASON_APPROVAL_REQUESTED',
  approval_step_approved: 'NOTIFICATIONS.REASON_APPROVAL_STEP_APPROVED',
  approval_approved: 'NOTIFICATIONS.REASON_APPROVAL_APPROVED',
  approval_rejected: 'NOTIFICATIONS.REASON_APPROVAL_REJECTED',
};

@Injectable({ providedIn: 'root' })
export class NotificationService implements OnDestroy {
  private readonly api = inject(ApiClientService);

  private socket: WebSocket | null = null;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private reconnectAttempts = 0;
  private activeToken: string | null = null;

  readonly notifications = signal<NotificationDto[]>([]);
  readonly unreadCount = signal<number>(0);
  readonly pendingApprovals = signal<PendingApprovalItemDto[]>([]);
  readonly wsConnected = signal<boolean>(false);

  readonly totalAttentionCount = computed(
    () => this.unreadCount() + this.pendingApprovals().length,
  );

  reasonLabelKey(reason: string): string {
    return REASON_KEY_MAP[reason] ?? reason;
  }

  isKnownReason(reason: string): boolean {
    return reason in REASON_KEY_MAP;
  }

  resolveNotificationRoute(n: NotificationDto, projects: ProjectDto[] = []): string[] | null {
    if (n.resource_type !== 'WorkPackage') {
      return null;
    }
    const tab = n.reason.startsWith('approval_') ? 'approvals' : 'overview';
    const payloadIdent = n.payload?.['project_identifier'];
    if (typeof payloadIdent === 'string' && payloadIdent.length > 0) {
      return ['/projects', payloadIdent, 'work-packages', 'details', String(n.resource_id), tab];
    }
    const payloadProjId = Number(n.payload?.['project_id']);
    if (Number.isFinite(payloadProjId) && payloadProjId > 0) {
      const matched = projects.find((p) => p.id === payloadProjId);
      if (matched) {
        return ['/projects', matched.identifier, 'work-packages', 'details', String(n.resource_id), tab];
      }
    }
    return ['/work-packages/details', String(n.resource_id), tab];
  }

  async resolveNotificationRouteAsync(n: NotificationDto, projects: ProjectDto[] = []): Promise<string[] | null> {
    const syncRoute = this.resolveNotificationRoute(n, projects);
    if (!syncRoute) {
      return null;
    }
    if (syncRoute[1] !== 'work-packages') {
      return syncRoute;
    }
    const tab = n.reason.startsWith('approval_') ? 'approvals' : 'overview';
    try {
      const wp = await firstValueFrom(this.api.get<WorkPackageDto>(`/work-packages/${n.resource_id}`));
      return ['/projects', wp.project_identifier, 'work-packages', 'details', String(n.resource_id), tab];
    } catch {
      return syncRoute;
    }
  }

  async loadInitial(limit = 50): Promise<void> {
    const [notifRes, pendingRes] = await Promise.all([
      firstValueFrom(
        this.api
          .get<NotificationListResponse>('/notifications', { limit })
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

  async refreshPendingApprovals(): Promise<void> {
    const pendingRes = await firstValueFrom(
      this.api
        .get<PendingApprovalItemDto[]>('/approvals/pending')
        .pipe(catchError(() => of<PendingApprovalItemDto[]>([]))),
    );
    this.pendingApprovals.set(pendingRes);
  }

  async markRead(id: number): Promise<void> {
    const existing = this.notifications().find((n) => n.id === id);
    const wasUnread = existing ? !existing.read_at : true;
    try {
      const updated = await firstValueFrom(this.api.post<NotificationDto>(`/notifications/${id}/read`));
      this.notifications.update((list) => list.map((n) => (n.id === id ? updated : n)));
      if (wasUnread && updated.read_at) {
        this.unreadCount.update((c) => Math.max(0, c - 1));
      }
    } catch {
      // Keep UI state consistent if request fails
    }
  }

  async markAllRead(): Promise<void> {
    try {
      await firstValueFrom(this.api.post('/notifications/read-all'));
      const now = new Date().toISOString();
      this.notifications.update((list) => list.map((n) => ({ ...n, read_at: n.read_at ?? now })));
      this.unreadCount.set(0);
    } catch {
      // Keep UI state consistent if request fails
    }
  }

  connectWs(token: string): void {
    if (!token || typeof WebSocket === 'undefined') {
      return;
    }
    if (
      this.activeToken === token &&
      this.socket &&
      (this.socket.readyState === WebSocket.OPEN || this.socket.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    this.closeSocketOnly();
    this.clearReconnectTimer();
    this.activeToken = token;

    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const wsUrl = `${proto}//${window.location.host}/api/v1/ws/notifications?token=${encodeURIComponent(token)}`;
    try {
      const ws = new WebSocket(wsUrl);
      this.socket = ws;
      ws.onopen = () => {
        this.wsConnected.set(true);
        this.reconnectAttempts = 0;
      };
      ws.onmessage = (evt) => {
        try {
          const item = JSON.parse(String(evt.data)) as NotificationDto;
          const prev = this.notifications().find((n) => n.id === item.id);
          this.notifications.update((curr) => [item, ...curr.filter((n) => n.id !== item.id)]);
          if (!item.read_at && (!prev || !!prev.read_at)) {
            this.unreadCount.update((c) => c + 1);
          } else if (item.read_at && prev && !prev.read_at) {
            this.unreadCount.update((c) => Math.max(0, c - 1));
          }
          if (typeof item.reason === 'string' && item.reason.startsWith('approval_')) {
            void this.refreshPendingApprovals();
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
        if (this.activeToken === token) {
          this.scheduleReconnect(token);
        }
      };
    } catch {
      this.wsConnected.set(false);
      if (this.activeToken === token) {
        this.scheduleReconnect(token);
      }
    }
  }

  disconnect(): void {
    this.activeToken = null;
    this.reconnectAttempts = 0;
    this.clearReconnectTimer();
    this.closeSocketOnly();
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

  private scheduleReconnect(token: string): void {
    this.clearReconnectTimer();
    const delayMs = Math.min(30000, 2000 * Math.pow(2, this.reconnectAttempts));
    this.reconnectAttempts = Math.min(this.reconnectAttempts + 1, 10);
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      if (this.activeToken === token) {
        this.connectWs(token);
      }
    }, delayMs);
  }

  private clearReconnectTimer(): void {
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
  }

  private closeSocketOnly(): void {
    if (this.socket) {
      const old = this.socket;
      this.socket = null;
      old.onopen = null;
      old.onmessage = null;
      old.onerror = null;
      old.onclose = null;
      try {
        old.close();
      } catch {
        // Ignore
      }
    }
  }
}
