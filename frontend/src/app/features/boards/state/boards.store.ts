import { CdkDragDrop, moveItemInArray, transferArrayItem } from '@angular/cdk/drag-drop';
import { computed, inject, Injectable, signal } from '@angular/core';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import {
  BoardCardDto,
  BoardColumnDto,
  BoardDetailDto,
  BoardSummaryDto,
} from '../../../core/models/board.models';
import { ProjectDto, WorkPackageDto } from '../../../core/models/shell.models';
import { ProjectContextService } from '../../../core/services/project-context.service';
import { BoardsApiService } from '../services/boards-api.service';

export interface BoardErrorBanner {
  code: string;
  message: string;
  severity: 'error' | 'warn';
}

interface HttpErrorLike {
  status?: number;
  error?: {
    code?: string;
    message?: string;
    details?: Record<string, unknown>;
  };
}

@Injectable()
export class BoardsStore {
  private readonly boardsApi = inject(BoardsApiService);
  private readonly auth = inject(AuthStore);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly project = signal<ProjectDto | null>(null);
  readonly boards = signal<BoardSummaryDto[]>([]);
  readonly activeBoard = signal<BoardDetailDto | null>(null);
  readonly columns = signal<BoardColumnDto[]>([]);
  readonly quickSearch = signal('');
  readonly loading = signal(false);
  readonly saving = signal(false);
  readonly errorBanner = signal<BoardErrorBanner | null>(null);
  readonly pendingGateMove = signal<{
    event: CdkDragDrop<BoardCardDto[]>;
    targetColumnId: number;
    gateName: string | null;
  } | null>(null);

  readonly canManageBoards = computed(() => {
    const pid = this.activeBoard()?.project_id ?? this.project()?.id ?? null;
    if (this.auth.isAdmin()) {
      return true;
    }
    return pid !== null && this.projectCtx.hasPermissionForProject(pid, 'manage_boards');
  });

  readonly filteredColumns = computed<BoardColumnDto[]>(() => {
    const q = this.quickSearch().trim().toLowerCase();
    const cols = this.columns();
    if (!q) {
      return cols;
    }
    const idQuery = q.startsWith('#') ? q.slice(1) : q;
    return cols.map((col) => ({
      ...col,
      cards: col.cards.filter(
        (c) =>
          c.work_package.subject.toLowerCase().includes(q) ||
          String(c.work_package_id).includes(idQuery),
      ),
    }));
  });

  canMoveCard(wp: WorkPackageDto): boolean {
    const board = this.activeBoard();
    if (!board) {
      return false;
    }
    if (this.auth.isAdmin()) {
      return true;
    }
    if (board.board_mode === 'free') {
      return (
        this.projectCtx.hasPermissionForProject(board.project_id, 'manage_boards') ||
        this.projectCtx.hasPermissionForProject(wp.project_id, 'edit_work_packages')
      );
    }
    return (
      !wp.status_is_readonly &&
      this.projectCtx.hasPermissionForProject(wp.project_id, 'edit_work_packages')
    );
  }

  clearError(): void {
    this.errorBanner.set(null);
    this.pendingGateMove.set(null);
  }

  async loadList(project: ProjectDto | null): Promise<void> {
    this.project.set(project);
    this.loading.set(true);
    this.errorBanner.set(null);
    try {
      const list = project
        ? await firstValueFrom(this.boardsApi.listProjectBoards(project.id))
        : await firstValueFrom(this.boardsApi.listGlobalBoards());
      this.boards.set(list);
      if (!this.auth.isAdmin() && list.length > 0) {
        const pids = Array.from(new Set(list.map((b) => b.project_id)));
        await this.projectCtx.ensurePermissionsLoaded(pids);
      }
    } catch (err) {
      this.errorBanner.set({
        code: 'LOAD_ERROR',
        message: extractApiErrorMessage(err),
        severity: 'error',
      });
    } finally {
      this.loading.set(false);
    }
  }

  async loadBoard(boardId: number, project: ProjectDto | null): Promise<void> {
    this.project.set(project);
    this.loading.set(true);
    this.errorBanner.set(null);
    try {
      const detail = await firstValueFrom(this.boardsApi.getBoard(boardId));
      this.activeBoard.set(detail);
      this.columns.set(detail.columns.map((c) => ({ ...c, cards: [...c.cards] })));
      if (!this.auth.isAdmin()) {
        await this.projectCtx.ensurePermissionsLoaded([detail.project_id]);
      }
    } catch (err) {
      this.errorBanner.set({
        code: 'LOAD_ERROR',
        message: extractApiErrorMessage(err),
        severity: 'error',
      });
    } finally {
      this.loading.set(false);
    }
  }

  async reloadActiveBoard(): Promise<void> {
    const b = this.activeBoard();
    if (!b) {
      return;
    }
    try {
      const detail = await firstValueFrom(this.boardsApi.getBoard(b.id));
      this.activeBoard.set(detail);
      this.columns.set(detail.columns.map((c) => ({ ...c, cards: [...c.cards] })));
    } catch {
      // Keep current view if background reload fails
    }
  }

  async deleteBoard(boardId: number): Promise<boolean> {
    this.saving.set(true);
    try {
      await firstValueFrom(this.boardsApi.deleteBoard(boardId));
      this.boards.update((list) => list.filter((b) => b.id !== boardId));
      return true;
    } catch (err) {
      const msg = this.resolveLocalizedError(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: msg.severity, summary: msg.message });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async addColumn(name: string, matchValue?: unknown): Promise<boolean> {
    const board = this.activeBoard();
    if (!board || !name.trim()) {
      return false;
    }
    this.saving.set(true);
    this.errorBanner.set(null);
    try {
      const col = await firstValueFrom(
        this.boardsApi.createColumn(board.id, {
          name: name.trim(),
          match_value: matchValue,
        }),
      );
      this.columns.update((cols) => [...cols, { ...col, cards: [] }]);
      if (board.board_mode !== 'free') {
        await this.reloadActiveBoard();
      }
      return true;
    } catch (err) {
      const msg = this.resolveLocalizedError(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: msg.severity, summary: msg.message });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async renameColumn(columnId: number, name: string): Promise<boolean> {
    const board = this.activeBoard();
    if (!board || !name.trim()) {
      return false;
    }
    this.saving.set(true);
    try {
      const updated = await firstValueFrom(
        this.boardsApi.updateColumn(board.id, columnId, { name: name.trim() }),
      );
      this.columns.update((cols) =>
        cols.map((c) => (c.id === columnId ? { ...c, name: updated.name } : c)),
      );
      return true;
    } catch (err) {
      const msg = this.resolveLocalizedError(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: msg.severity, summary: msg.message });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async deleteColumn(columnId: number): Promise<boolean> {
    const board = this.activeBoard();
    if (!board) {
      return false;
    }
    this.saving.set(true);
    try {
      await firstValueFrom(this.boardsApi.deleteColumn(board.id, columnId));
      this.columns.update((cols) => cols.filter((c) => c.id !== columnId));
      return true;
    } catch (err) {
      const msg = this.resolveLocalizedError(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: msg.severity, summary: msg.message });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async shiftColumn(columnId: number, delta: -1 | 1): Promise<void> {
    const board = this.activeBoard();
    if (!board) {
      return;
    }
    const cols = [...this.columns()];
    const idx = cols.findIndex((c) => c.id === columnId);
    const nextIdx = idx + delta;
    if (idx < 0 || nextIdx < 0 || nextIdx >= cols.length) {
      return;
    }
    const snapshot = cols.map((c) => ({ ...c, cards: [...c.cards] }));
    moveItemInArray(cols, idx, nextIdx);
    this.columns.set(cols.map((c, pos) => ({ ...c, position: pos })));
    try {
      await firstValueFrom(
        this.boardsApi.reorderColumns(
          board.id,
          cols.map((c) => c.id),
        ),
      );
    } catch (err) {
      this.columns.set(snapshot);
      const msg = this.resolveLocalizedError(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: msg.severity, summary: msg.message });
    }
  }

  async addCardToColumn(columnId: number, workPackageId: number): Promise<boolean> {
    const board = this.activeBoard();
    if (!board) {
      return false;
    }
    this.saving.set(true);
    try {
      await firstValueFrom(
        this.boardsApi.addCard(board.id, { column_id: columnId, work_package_id: workPackageId }),
      );
      await this.reloadActiveBoard();
      return true;
    } catch (err) {
      const msg = this.resolveLocalizedError(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: msg.severity, summary: msg.message });
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  async removeCardFromBoard(workPackageId: number): Promise<void> {
    const board = this.activeBoard();
    if (!board) {
      return;
    }
    try {
      await firstValueFrom(this.boardsApi.removeCard(board.id, workPackageId));
      this.columns.update((cols) =>
        cols.map((c) => ({
          ...c,
          cards: c.cards.filter((card) => card.work_package_id !== workPackageId),
        })),
      );
    } catch (err) {
      const msg = this.resolveLocalizedError(err);
      this.errorBanner.set(msg);
      this.messageService.add({ severity: msg.severity, summary: msg.message });
    }
  }

  async confirmInitiateGateMove(): Promise<void> {
    const pending = this.pendingGateMove();
    if (!pending) {
      return;
    }
    this.pendingGateMove.set(null);
    await this.moveCard(pending.event, pending.targetColumnId, true);
  }

  async moveCard(
    event: CdkDragDrop<BoardCardDto[]>,
    targetColumnId: number,
    initiateApproval = false,
  ): Promise<void> {
    const board = this.activeBoard();
    if (!board) {
      return;
    }
    const card: BoardCardDto | undefined =
      event.item?.data ?? event.previousContainer.data[event.previousIndex];
    if (!card) {
      return;
    }

    const snapshot = this.columns().map((c) => ({
      ...c,
      cards: c.cards.map((item) => ({ ...item })),
    }));

    const nextCols = this.columns().map((c) => ({
      ...c,
      cards: [...c.cards],
    }));

    const srcColId = Number(event.previousContainer.id);
    const srcCol = nextCols.find((c) => c.id === srcColId);
    const dstCol = nextCols.find((c) => c.id === targetColumnId);
    if (!srcCol || !dstCol) {
      return;
    }

    const srcIdx = srcCol.cards.findIndex((c) => c.work_package_id === card.work_package_id);
    if (srcIdx < 0) {
      return;
    }

    if (srcCol.id === dstCol.id) {
      moveItemInArray(dstCol.cards, srcIdx, event.currentIndex);
    } else {
      transferArrayItem(srcCol.cards, dstCol.cards, srcIdx, event.currentIndex);
      dstCol.cards[event.currentIndex] = {
        ...dstCol.cards[event.currentIndex],
        column_id: targetColumnId,
      };
    }

    dstCol.cards = dstCol.cards.map((c, idx) => ({ ...c, position: idx }));
    this.columns.set(nextCols);
    this.errorBanner.set(null);
    this.pendingGateMove.set(null);

    try {
      const res = await firstValueFrom(
        this.boardsApi.moveCard(board.id, {
          work_package_id: card.work_package_id,
          target_column_id: targetColumnId,
          target_position: event.currentIndex,
          lock_version: card.work_package.lock_version,
          initiate_approval: initiateApproval,
        }),
      );

      if (res.approval_locked_initiated) {
        this.columns.set(snapshot);
        const banner: BoardErrorBanner = {
          code: 'APPROVAL_GATE_LOCKED',
          message: this.transloco.translate('APPROVALS.LOCKED_STATUS_HINT'),
          severity: 'warn',
        };
        this.errorBanner.set(banner);
        this.messageService.add({ severity: 'warn', summary: banner.message });
        await this.reloadActiveBoard();
        return;
      }

      this.columns.update((cols) =>
        cols.map((col) => ({
          ...col,
          cards: col.cards.map((item) =>
            item.work_package_id === res.work_package.id
              ? { ...item, work_package: res.work_package, position: res.position }
              : item,
          ),
        })),
      );
    } catch (err) {
      this.columns.set(snapshot);
      const banner = this.resolveLocalizedError(err);
      this.errorBanner.set(banner);
      this.messageService.add({ severity: banner.severity, summary: banner.message });
      const httpErr = err as HttpErrorLike;
      const requestId = Number(httpErr?.error?.details?.['request_id'] ?? 0);
      if (!initiateApproval && banner.code === 'APPROVAL_GATE_LOCKED' && requestId <= 0) {
        const gateName =
          typeof httpErr?.error?.details?.['gate_name'] === 'string'
            ? httpErr.error.details['gate_name']
            : null;
        this.pendingGateMove.set({ event, targetColumnId, gateName });
      }
      if (httpErr?.status === 409) {
        await this.reloadActiveBoard();
      }
    }
  }

  private resolveLocalizedError(err: unknown): BoardErrorBanner {
    const httpErr = err as HttpErrorLike;
    const code = httpErr?.error?.code ?? 'ERROR';
    const details = httpErr?.error?.details;
    switch (code) {
      case 'APPROVAL_GATE_LOCKED': {
        const gateName = typeof details?.['gate_name'] === 'string' ? details['gate_name'] : null;
        const base = this.transloco.translate('BOARDS.ERR_APPROVAL_GATE_LOCKED');
        return {
          code,
          message: gateName ? `${base} (${gateName})` : base,
          severity: 'error',
        };
      }
      case 'INVALID_WORKFLOW_TRANSITION':
        return {
          code,
          message: this.transloco.translate('BOARDS.ERR_WORKFLOW_FORBIDDEN'),
          severity: 'error',
        };
      case 'FORBIDDEN':
        return {
          code,
          message: this.transloco.translate('BOARDS.ERR_RBAC_FORBIDDEN'),
          severity: 'error',
        };
      case 'LOCK_CONFLICT':
        return {
          code,
          message: this.transloco.translate('BOARDS.ERR_LOCK_CONFLICT'),
          severity: 'warn',
        };
      default:
        return {
          code,
          message: extractApiErrorMessage(err),
          severity: 'error',
        };
    }
  }
}
