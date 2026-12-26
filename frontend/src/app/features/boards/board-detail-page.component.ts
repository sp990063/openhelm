import { CdkDrag, CdkDragDrop, CdkDropList, CdkDropListGroup } from '@angular/cdk/drag-drop';
import { CommonModule } from '@angular/common';
import { Component, computed, DestroyRef, inject, OnInit, signal } from '@angular/core';
import { takeUntilDestroyed, toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ConfirmationService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TagModule } from '@openng/optimus-ui/tag';
import { catchError, firstValueFrom, of } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { BoardCardDto, BoardColumnDto, BoardMode } from '../../core/models/board.models';
import { VersionDto } from '../../core/models/project.models';
import { ProjectDto } from '../../core/models/shell.models';
import { MetadataService } from '../../core/services/metadata.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { QuickCreateWpService } from '../../core/services/quick-create-wp.service';
import { ModuleDisabledStateComponent } from '../../shared/components/module-disabled-state.component';
import { WpDetailDrawerComponent } from '../../shared/components/wp-detail-drawer.component';
import { NotFoundComponent } from '../errors/not-found.component';
import { ProjectApiService } from '../projects/services/project-api.service';
import { BoardsStore } from './state/boards.store';

@Component({
  selector: 'oh-board-detail-page',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    RouterLink,
    TranslocoPipe,
    CdkDropListGroup,
    CdkDropList,
    CdkDrag,
    ButtonModule,
    InputTextModule,
    SelectModule,
    TagModule,
    NotFoundComponent,
    ModuleDisabledStateComponent,
    WpDetailDrawerComponent,
  ],
  providers: [BoardsStore],
  template: `
    @if (projectNotFound()) {
      <oh-not-found />
    } @else if (moduleDisabled() && store.project(); as proj) {
      <oh-module-disabled-state [project]="proj" moduleKey="boards" />
    } @else {
      <div class="flex h-full flex-col gap-3" data-testid="kanban-board">
        @if (store.activeBoard(); as board) {
          <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-slate-200 bg-white px-4 py-3">
            <div class="flex items-center gap-3">
              <a
                [routerLink]="['/projects', board.project_identifier, 'boards']"
                class="inline-flex items-center gap-1 text-xs font-medium text-slate-500 hover:text-[#1A67A3]"
              >
                <i class="pi pi-arrow-left text-[11px]" aria-hidden="true"></i>
                <span>{{ 'BOARDS.TITLE' | transloco }}</span>
              </a>
              <h1 class="text-lg font-semibold text-slate-900">{{ board.name }}</h1>
              <p-tag [value]="modeTranslationKey(board.board_mode) | transloco" severity="info" />
              @if (board.custom_field_name) {
                <span class="rounded bg-slate-100 px-2 py-0.5 text-xs text-slate-600">
                  {{ board.custom_field_name }}
                </span>
              }
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <input
                pInputText
                type="search"
                [ngModel]="store.quickSearch()"
                (ngModelChange)="store.quickSearch.set($event)"
                [placeholder]="'BOARDS.SEARCH_CARDS' | transloco"
                class="w-48 text-sm"
              />
              @if ((board.board_mode === 'free' || board.board_mode === 'custom_field') && store.canManageBoards()) {
                <button
                  type="button"
                  data-testid="board-add-column-btn"
                  (click)="openAddColumn()"
                  class="inline-flex items-center gap-1 rounded border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 cursor-pointer"
                >
                  <i class="pi pi-plus text-[11px]" aria-hidden="true"></i>
                  <span>{{ 'BOARDS.ADD_COLUMN' | transloco }}</span>
                </button>
              }
              <button
                type="button"
                (click)="openNewWpDialog(null)"
                class="inline-flex items-center gap-1 rounded bg-[#1A67A3] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#155689] cursor-pointer"
              >
                <i class="pi pi-plus text-[11px]" aria-hidden="true"></i>
                <span>{{ 'WP.NEW_WP' | transloco }}</span>
              </button>
            </div>
          </div>

          @if (addingColumn()) {
            <div class="flex flex-wrap items-center gap-2 rounded border border-slate-200 bg-white px-4 py-2">
              <input
                pInputText
                type="text"
                data-testid="board-new-column-input"
                [ngModel]="newColumnName()"
                (ngModelChange)="newColumnName.set($event)"
                (keydown.enter)="submitNewColumn()"
                [placeholder]="'BOARDS.COLUMN_NAME' | transloco"
                class="w-56 text-sm"
              />
              @if (board.board_mode === 'custom_field') {
                @switch (activeCustomField()?.field_format) {
                  @case ('int') {
                    <input
                      pInputText
                      type="number"
                      step="1"
                      data-testid="board-new-column-match-input"
                      [ngModel]="newColumnMatchStr()"
                      (ngModelChange)="newColumnMatchStr.set($event)"
                      (keydown.enter)="submitNewColumn()"
                      [placeholder]="'BOARDS.MATCH_VALUE' | transloco"
                      class="w-48 text-sm"
                    />
                  }
                  @case ('list') {
                    <p-select
                      data-testid="board-new-column-match-input"
                      [options]="cfListOptions()"
                      [ngModel]="newColumnMatchStr()"
                      (ngModelChange)="newColumnMatchStr.set($event)"
                      optionLabel="label"
                      optionValue="value"
                      [placeholder]="'BOARDS.MATCH_VALUE' | transloco"
                      styleClass="w-48 text-sm"
                    />
                  }
                  @case ('bool') {
                    <p-select
                      data-testid="board-new-column-match-input"
                      [options]="cfBoolOptions()"
                      [ngModel]="newColumnMatchBool()"
                      (ngModelChange)="newColumnMatchBool.set($event)"
                      optionLabel="label"
                      optionValue="value"
                      styleClass="w-40 text-sm"
                    />
                  }
                  @case ('user') {
                    <p-select
                      data-testid="board-new-column-match-input"
                      [options]="cfUserOptions()"
                      [ngModel]="newColumnMatchNum()"
                      (ngModelChange)="newColumnMatchNum.set($event)"
                      optionLabel="label"
                      optionValue="value"
                      [placeholder]="'BOARDS.MATCH_VALUE' | transloco"
                      styleClass="w-52 text-sm"
                    />
                  }
                  @case ('version') {
                    <p-select
                      data-testid="board-new-column-match-input"
                      [options]="cfVersionOptions()"
                      [ngModel]="newColumnMatchNum()"
                      (ngModelChange)="newColumnMatchNum.set($event)"
                      optionLabel="label"
                      optionValue="value"
                      [placeholder]="'BOARDS.MATCH_VALUE' | transloco"
                      styleClass="w-52 text-sm"
                    />
                  }
                  @default {
                    <input
                      pInputText
                      type="text"
                      data-testid="board-new-column-match-input"
                      [ngModel]="newColumnMatchStr()"
                      (ngModelChange)="newColumnMatchStr.set($event)"
                      (keydown.enter)="submitNewColumn()"
                      [placeholder]="'BOARDS.MATCH_VALUE' | transloco"
                      class="w-48 text-sm"
                    />
                  }
                }
              }
              <button
                type="button"
                data-testid="board-save-column-btn"
                (click)="submitNewColumn()"
                class="rounded bg-[#1A67A3] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#155689] cursor-pointer"
              >
                {{ 'COMMON.SAVE' | transloco }}
              </button>
              <button
                type="button"
                (click)="cancelAddColumn()"
                class="rounded border border-slate-200 px-3 py-1.5 text-xs text-slate-600 hover:bg-slate-50 cursor-pointer"
              >
                {{ 'COMMON.CANCEL' | transloco }}
              </button>
            </div>
          }

          @if (store.errorBanner(); as err) {
            <div
              class="flex items-center justify-between rounded border px-4 py-2.5 text-sm"
              [class.border-red-300]="err.severity === 'error'"
              [class.bg-red-50]="err.severity === 'error'"
              [class.text-red-800]="err.severity === 'error'"
              [class.border-amber-300]="err.severity === 'warn'"
              [class.bg-amber-50]="err.severity === 'warn'"
              [class.text-amber-800]="err.severity === 'warn'"
              role="alert"
              data-testid="board-error-banner"
            >
              <div class="flex items-center gap-2">
                <i class="pi pi-exclamation-triangle text-sm" aria-hidden="true"></i>
                <span>{{ err.message }}</span>
              </div>
              <div class="flex items-center gap-2">
                @if (store.pendingGateMove()) {
                  <button
                    type="button"
                    data-testid="board-initiate-approval-btn"
                    class="rounded bg-[#1A67A3] px-2.5 py-1 text-xs font-semibold text-white hover:bg-[#155689] cursor-pointer"
                    (click)="store.confirmInitiateGateMove()"
                  >
                    {{ 'BOARDS.INITIATE_APPROVAL' | transloco }}
                  </button>
                }
                <button type="button" class="text-xs font-semibold underline cursor-pointer" (click)="store.clearError()">
                  {{ 'COMMON.DISMISS' | transloco }}
                </button>
              </div>
            </div>
          }

          <div
            class="flex flex-1 gap-4 overflow-x-auto pb-4"
            cdkDropListGroup
          >
            @for (col of store.filteredColumns(); track col.id; let idx = $index) {
              <div
                class="flex w-80 shrink-0 flex-col rounded-lg border border-slate-200 bg-slate-50"
                [attr.data-testid]="'board-column-' + col.id"
              >
                <div class="flex items-center justify-between gap-2 border-b border-slate-200 bg-white px-3 py-2.5 rounded-t-lg">
                  @if (editingColumnId() === col.id) {
                    <div class="flex flex-1 items-center gap-1">
                      <input
                        pInputText
                        type="text"
                        [ngModel]="editingColumnName()"
                        (ngModelChange)="editingColumnName.set($event)"
                        (keydown.enter)="saveRenameColumn(col.id)"
                        class="w-full text-xs"
                      />
                      <button
                        type="button"
                        (click)="saveRenameColumn(col.id)"
                        class="rounded bg-[#1A67A3] px-2 py-1 text-xs text-white cursor-pointer"
                      >
                        <i class="pi pi-check text-[10px]" aria-hidden="true"></i>
                      </button>
                    </div>
                  } @else {
                    <div class="flex min-w-0 items-center gap-2">
                      @if (col.color) {
                        <span class="h-2.5 w-2.5 shrink-0 rounded-full" [style.backgroundColor]="col.color"></span>
                      }
                      <span class="truncate text-sm font-semibold text-slate-800">{{ col.name }}</span>
                      <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600">
                        {{ col.cards.length }}
                      </span>
                    </div>
                  }

                  <div class="flex items-center gap-1">
                    @if ((board.board_mode === 'free' || board.board_mode === 'custom_field') && store.canManageBoards()) {
                      @if (idx > 0) {
                        <button
                          type="button"
                          [attr.title]="'BOARDS.MOVE_LEFT' | transloco"
                          (click)="store.shiftColumn(col.id, -1)"
                          class="rounded p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 cursor-pointer"
                        >
                          <i class="pi pi-chevron-left text-[11px]" aria-hidden="true"></i>
                        </button>
                      }
                      @if (idx < store.filteredColumns().length - 1) {
                        <button
                          type="button"
                          [attr.title]="'BOARDS.MOVE_RIGHT' | transloco"
                          (click)="store.shiftColumn(col.id, 1)"
                          class="rounded p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 cursor-pointer"
                        >
                          <i class="pi pi-chevron-right text-[11px]" aria-hidden="true"></i>
                        </button>
                      }
                      <button
                        type="button"
                        [attr.title]="'BOARDS.RENAME_COLUMN' | transloco"
                        (click)="startRenameColumn(col)"
                        class="rounded p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 cursor-pointer"
                      >
                        <i class="pi pi-pencil text-[11px]" aria-hidden="true"></i>
                      </button>
                      <button
                        type="button"
                        [attr.title]="'BOARDS.DELETE_COLUMN' | transloco"
                        (click)="confirmDeleteColumn(col)"
                        class="rounded p-1 text-slate-400 hover:bg-red-50 hover:text-red-600 cursor-pointer"
                      >
                        <i class="pi pi-trash text-[11px]" aria-hidden="true"></i>
                      </button>
                    }
                    <button
                      type="button"
                      [attr.title]="'BOARDS.ADD_CARD' | transloco"
                      (click)="openNewWpDialog(col)"
                      class="rounded p-1 text-slate-500 hover:bg-slate-100 hover:text-[#1A67A3] cursor-pointer"
                    >
                      <i class="pi pi-plus text-[11px]" aria-hidden="true"></i>
                    </button>
                  </div>
                </div>

                <div
                  cdkDropList
                  [id]="col.id.toString()"
                  [cdkDropListData]="col.cards"
                  (cdkDropListDropped)="onDrop($event, col.id)"
                  class="flex min-h-[240px] flex-1 flex-col gap-2 p-2.5"
                >
                  @for (card of col.cards; track card.work_package_id) {
                    <div
                      cdkDrag
                      [cdkDragData]="card"
                      [cdkDragDisabled]="!store.canMoveCard(card.work_package)"
                      [attr.data-testid]="'board-card-' + card.work_package_id"
                      (click)="selectedWpId.set(card.work_package_id)"
                      class="group cursor-pointer rounded-md border border-slate-200 bg-white p-3 shadow-xs hover:border-[#1A67A3]/60 transition-colors"
                    >
                      <div class="flex items-start justify-between gap-2">
                        <div class="flex items-center gap-1.5 text-xs text-slate-500">
                          <span
                            class="inline-block h-2 w-2 rounded-full"
                            [style.backgroundColor]="card.work_package.type_color || '#1A67A3'"
                          ></span>
                          <span class="font-mono font-medium">#{{ card.work_package_id }}</span>
                          <span>{{ card.work_package.type_name }}</span>
                        </div>
                        <div class="flex items-center gap-1">
                          @if (card.work_package.story_points !== null) {
                            <span class="rounded bg-blue-50 px-1.5 py-0.5 text-[11px] font-semibold text-[#1A67A3]">
                              {{ card.work_package.story_points }}
                            </span>
                          }
                          @if (card.work_package.status_is_readonly) {
                            <i class="pi pi-lock text-[11px] text-slate-400" aria-hidden="true"></i>
                          }
                        </div>
                      </div>

                      <div class="mt-1.5 text-sm font-medium text-slate-900">
                        {{ card.work_package.subject }}
                      </div>

                      <div class="mt-2.5 flex items-center justify-between gap-2 text-xs text-slate-500">
                        <span
                          class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium"
                          [style.backgroundColor]="card.work_package.status_color + '20'"
                          [style.color]="card.work_package.status_color"
                        >
                          {{ card.work_package.status_name }}
                        </span>
                        <div class="flex items-center gap-2">
                          @if (card.work_package.assigned_to_name) {
                            <span class="max-w-[110px] truncate text-[11px] text-slate-600">
                              {{ card.work_package.assigned_to_name }}
                            </span>
                          }
                          @if (board.board_mode === 'free' && store.canManageBoards()) {
                            <button
                              type="button"
                              (click)="$event.stopPropagation(); store.removeCardFromBoard(card.work_package_id)"
                              class="opacity-0 group-hover:opacity-100 text-slate-400 hover:text-red-600 cursor-pointer"
                            >
                              <i class="pi pi-times text-[11px]" aria-hidden="true"></i>
                            </button>
                          }
                        </div>
                      </div>
                    </div>
                  }
                </div>
              </div>
            } @empty {
              <div
                class="w-full rounded-lg border border-dashed border-slate-300 bg-white p-8 text-center text-sm text-slate-500"
                data-testid="board-empty-columns-hint"
              >
                {{ 'BOARDS.NO_COLUMNS_HINT' | transloco }}
              </div>
            }
          </div>
        } @else if (store.loading()) {
          <div class="rounded border border-slate-200 bg-white p-8 text-center text-sm text-slate-500">
            <i class="pi pi-spin pi-spinner mr-2" aria-hidden="true"></i>
            {{ 'COMMON.LOADING' | transloco }}
          </div>
        }
      </div>

      <oh-wp-detail-drawer
        [wpId]="selectedWpId()"
        (closed)="selectedWpId.set(null)"
        (wpUpdated)="store.reloadActiveBoard()"
      />
    }
  `,
})
export class BoardDetailPageComponent implements OnInit {
  readonly store = inject(BoardsStore);
  private readonly route = inject(ActivatedRoute);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly quickCreate = inject(QuickCreateWpService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly transloco = inject(TranslocoService);
  private readonly metadata = inject(MetadataService);
  private readonly projectApi = inject(ProjectApiService);
  private readonly destroyRef = inject(DestroyRef);

  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly projectNotFound = signal(false);
  readonly moduleDisabled = signal(false);
  readonly selectedWpId = signal<number | null>(null);
  readonly addingColumn = signal(false);
  readonly newColumnName = signal('');
  readonly newColumnMatchStr = signal<string | number | null>('');
  readonly newColumnMatchBool = signal<boolean>(true);
  readonly newColumnMatchNum = signal<number | null>(null);
  readonly projectVersions = signal<VersionDto[]>([]);
  readonly editingColumnId = signal<number | null>(null);
  readonly editingColumnName = signal('');
  private pendingFreeColId: number | null = null;

  readonly hasBoard = computed(() => this.store.activeBoard() !== null);

  readonly activeCustomField = computed(() => {
    const b = this.store.activeBoard();
    if (b?.board_mode !== 'custom_field' || !b.custom_field_id) {
      return null;
    }
    return this.metadata.wpCustomFields().find((cf) => cf.id === b.custom_field_id) ?? null;
  });

  readonly cfListOptions = computed(() =>
    (this.activeCustomField()?.options ?? []).map((o) => ({ label: o.value, value: o.value })),
  );

  readonly cfBoolOptions = computed(() => {
    this.activeTranslations();
    return [
      { label: this.transloco.translate('COMMON.YES'), value: true },
      { label: this.transloco.translate('COMMON.NO'), value: false },
    ];
  });

  readonly cfUserOptions = computed(() =>
    this.metadata.activeUsers().map((u) => ({
      label: this.metadata.userDisplayName(u),
      value: u.id,
    })),
  );

  readonly cfVersionOptions = computed(() =>
    this.projectVersions().map((v) => ({ label: v.name, value: v.id })),
  );

  constructor() {
    this.quickCreate.created$
      .pipe(takeUntilDestroyed(this.destroyRef))
      .subscribe((wp) => {
        const board = this.store.activeBoard();
        if (!board || wp.project_id !== board.project_id) {
          return;
        }
        if (board.board_mode === 'free' && this.pendingFreeColId !== null) {
          const cid = this.pendingFreeColId;
          this.pendingFreeColId = null;
          void this.store.addCardToColumn(cid, wp.id);
        } else {
          void this.store.reloadActiveBoard();
        }
      });
  }

  ngOnInit(): void {
    this.route.paramMap.subscribe((params) => {
      const ident = params.get('identifier');
      const boardIdStr = params.get('boardId');
      const boardId = boardIdStr ? Number(boardIdStr) : NaN;
      if (ident && Number.isFinite(boardId)) {
        void this.initBoard(ident, boardId);
      }
    });
  }

  private async initBoard(ident: string, boardId: number): Promise<void> {
    this.projectNotFound.set(false);
    this.moduleDisabled.set(false);
    const proj: ProjectDto | null = await this.projectCtx.loadProject(ident);
    if (!proj) {
      this.projectNotFound.set(true);
      return;
    }
    if (!proj.enabled_modules.includes('boards')) {
      this.store.project.set(proj);
      this.moduleDisabled.set(true);
      return;
    }
    if (!this.auth.isAdmin()) {
      await this.projectCtx.loadPermissions(proj.id);
    }
    await this.store.loadBoard(boardId, proj);
    const loaded = this.store.activeBoard();
    if (loaded?.board_mode === 'custom_field') {
      await this.loadCustomFieldColumnMetadata(loaded.project_id);
    }
  }

  private async loadCustomFieldColumnMetadata(projectId: number): Promise<void> {
    await this.metadata.ensureLoaded();
    if (this.activeCustomField()?.field_format === 'version') {
      const vers = await firstValueFrom(
        this.projectApi.listVersions(projectId).pipe(catchError(() => of<VersionDto[]>([]))),
      );
      this.projectVersions.set(vers.filter((v) => v.status !== 'closed'));
    }
  }

  modeTranslationKey(mode: BoardMode): string {
    switch (mode) {
      case 'free':
        return 'BOARDS.MODE_FREE';
      case 'status':
        return 'BOARDS.MODE_STATUS';
      case 'assignee':
        return 'BOARDS.MODE_ASSIGNEE';
      case 'version':
        return 'BOARDS.MODE_VERSION';
      case 'subproject':
        return 'BOARDS.MODE_SUBPROJECT';
      case 'parent_child':
        return 'BOARDS.MODE_PARENT_CHILD';
      case 'custom_field':
        return 'BOARDS.MODE_CUSTOM_FIELD';
    }
  }

  onDrop(event: CdkDragDrop<BoardCardDto[]>, targetColId: number): void {
    void this.store.moveCard(event, targetColId).then(() => {
      const pending = this.store.pendingGateMove();
      if (pending) {
        const msg = pending.gateName
          ? `${this.transloco.translate('BOARDS.INITIATE_APPROVAL_CONFIRM')} (${pending.gateName})`
          : this.transloco.translate('BOARDS.INITIATE_APPROVAL_CONFIRM');
        this.confirmation.confirm({
          header: this.transloco.translate('BOARDS.INITIATE_APPROVAL'),
          message: msg,
          acceptLabel: this.transloco.translate('BOARDS.INITIATE_APPROVAL'),
          rejectLabel: this.transloco.translate('COMMON.CANCEL'),
          accept: () => {
            void this.store.confirmInitiateGateMove();
          },
          reject: () => {
            this.store.pendingGateMove.set(null);
          },
        });
      }
    });
  }

  openAddColumn(): void {
    this.addingColumn.set(true);
    const board = this.store.activeBoard();
    if (board?.board_mode === 'custom_field') {
      void this.loadCustomFieldColumnMetadata(board.project_id);
    }
  }

  cancelAddColumn(): void {
    this.addingColumn.set(false);
    this.newColumnName.set('');
    this.newColumnMatchStr.set('');
    this.newColumnMatchBool.set(true);
    this.newColumnMatchNum.set(null);
  }

  async submitNewColumn(): Promise<void> {
    const board = this.store.activeBoard();
    if (!board) {
      return;
    }
    if (board.board_mode === 'custom_field') {
      const fmt = this.activeCustomField()?.field_format;
      let colName = this.newColumnName().trim();
      let matchValue: unknown;
      if (fmt === 'int') {
        const raw = String(this.newColumnMatchStr() ?? '').trim();
        if (!/^-?\d+$/.test(raw)) {
          return;
        }
        const parsed = Number.parseInt(raw, 10);
        if (!Number.isSafeInteger(parsed)) {
          return;
        }
        matchValue = parsed;
        if (!colName) {
          colName = String(parsed);
        }
      } else if (fmt === 'bool') {
        const b = this.newColumnMatchBool();
        matchValue = b;
        if (!colName) {
          colName = b
            ? this.transloco.translate('COMMON.YES')
            : this.transloco.translate('COMMON.NO');
        }
      } else if (fmt === 'user') {
        const uid = this.newColumnMatchNum();
        if (uid === null) {
          return;
        }
        matchValue = uid;
        if (!colName) {
          colName =
            this.cfUserOptions().find((o) => o.value === uid)?.label ?? `User #${uid}`;
        }
      } else if (fmt === 'version') {
        const vid = this.newColumnMatchNum();
        if (vid === null) {
          return;
        }
        matchValue = vid;
        if (!colName) {
          colName =
            this.cfVersionOptions().find((o) => o.value === vid)?.label ?? `Version #${vid}`;
        }
      } else {
        const raw = String(this.newColumnMatchStr() ?? '').trim();
        if (!raw) {
          return;
        }
        matchValue = raw;
        if (!colName) {
          colName = raw;
        }
      }
      const ok = await this.store.addColumn(colName, matchValue);
      if (ok) {
        this.cancelAddColumn();
      }
      return;
    }

    const ok = await this.store.addColumn(this.newColumnName());
    if (ok) {
      this.newColumnName.set('');
      this.addingColumn.set(false);
    }
  }

  startRenameColumn(col: BoardColumnDto): void {
    this.editingColumnId.set(col.id);
    this.editingColumnName.set(col.name);
  }

  async saveRenameColumn(columnId: number): Promise<void> {
    const ok = await this.store.renameColumn(columnId, this.editingColumnName());
    if (ok) {
      this.editingColumnId.set(null);
      this.editingColumnName.set('');
    }
  }

  confirmDeleteColumn(col: BoardColumnDto): void {
    this.confirmation.confirm({
      message: this.transloco.translate('BOARDS.DELETE_COLUMN_CONFIRM', { name: col.name }),
      accept: () => {
        void this.store.deleteColumn(col.id);
      },
    });
  }

  openNewWpDialog(col: BoardColumnDto | null): void {
    const board = this.store.activeBoard();
    if (!board) {
      return;
    }
    this.pendingFreeColId = board.board_mode === 'free' && col ? col.id : null;
    let statusId: number | null = null;
    let assignedToId: number | null = null;
    let versionId: number | null = null;
    let parentId: number | null = null;
    let targetProjectId = board.project_id;

    if (col && col.match_value !== undefined) {
      if (board.board_mode === 'status' && typeof col.match_value === 'number') {
        statusId = col.match_value;
      } else if (board.board_mode === 'assignee' && typeof col.match_value === 'number') {
        assignedToId = col.match_value;
      } else if (board.board_mode === 'version' && typeof col.match_value === 'number') {
        versionId = col.match_value;
      } else if (board.board_mode === 'parent_child' && typeof col.match_value === 'number') {
        parentId = col.match_value;
      } else if (board.board_mode === 'subproject' && typeof col.match_value === 'number') {
        targetProjectId = col.match_value;
      }
    }

    this.quickCreate.open({
      projectId: targetProjectId,
      statusId,
      assignedToId,
      versionId,
      parentId,
      sprintId: board.sprint_id,
      skipNavigate: true,
    });
  }
}
