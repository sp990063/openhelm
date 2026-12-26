import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ConfirmationService, MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { TagModule } from '@openng/optimus-ui/tag';
import { AuthStore } from '../../core/auth/auth.store';
import { BoardMode, BoardSummaryDto } from '../../core/models/board.models';
import { ProjectDto } from '../../core/models/shell.models';
import { ProjectContextService } from '../../core/services/project-context.service';
import { ModuleDisabledStateComponent } from '../../shared/components/module-disabled-state.component';
import { NotFoundComponent } from '../errors/not-found.component';
import { CreateBoardDialogComponent } from './components/create-board-dialog.component';
import { BoardsStore } from './state/boards.store';

@Component({
  selector: 'oh-boards-list-page',
  standalone: true,
  imports: [
    CommonModule,
    RouterLink,
    TranslocoPipe,
    ButtonModule,
    TagModule,
    NotFoundComponent,
    ModuleDisabledStateComponent,
    CreateBoardDialogComponent,
  ],
  providers: [BoardsStore],
  template: `
    @if (projectNotFound()) {
      <oh-not-found />
    } @else if (moduleDisabled() && store.project(); as proj) {
      <oh-module-disabled-state [project]="proj" moduleKey="boards" />
    } @else {
      <div class="space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 class="text-xl font-semibold text-slate-900">
              {{ 'BOARDS.TITLE' | transloco }}
            </h1>
            @if (store.project(); as proj) {
              <p class="text-xs text-slate-500">{{ proj.name }}</p>
            }
          </div>
          @if (canCreateBoard()) {
            <button
              type="button"
              data-testid="new-board-btn"
              (click)="createDialogVisible.set(true)"
              class="inline-flex items-center gap-1.5 rounded bg-[#1A67A3] px-3 py-2 text-sm font-medium text-white hover:bg-[#155689] cursor-pointer"
            >
              <i class="pi pi-plus text-xs" aria-hidden="true"></i>
              <span>{{ 'BOARDS.NEW_BOARD' | transloco }}</span>
            </button>
          }
        </div>

        @if (store.errorBanner(); as err) {
          <div
            class="flex items-center justify-between rounded border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-700"
            role="alert"
            data-testid="board-error-banner"
          >
            <span>{{ err.message }}</span>
            <button type="button" class="text-xs underline cursor-pointer" (click)="store.clearError()">
              {{ 'COMMON.DISMISS' | transloco }}
            </button>
          </div>
        }

        @if (store.loading()) {
          <div class="rounded border border-slate-200 bg-white p-8 text-center text-sm text-slate-500">
            <i class="pi pi-spin pi-spinner mr-2" aria-hidden="true"></i>
            {{ 'COMMON.LOADING' | transloco }}
          </div>
        } @else if (store.boards().length === 0) {
          <div class="rounded border border-dashed border-slate-300 bg-white p-10 text-center">
            <i class="pi pi-th-large mb-2 text-3xl text-slate-300" aria-hidden="true"></i>
            <p class="text-sm text-slate-500">{{ 'BOARDS.EMPTY' | transloco }}</p>
          </div>
        } @else {
          <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
            @for (board of store.boards(); track board.id) {
              <div class="flex flex-col justify-between rounded-lg border border-slate-200 bg-white p-4 shadow-sm hover:border-[#1A67A3]/50 transition-colors">
                <div>
                  <div class="flex items-start justify-between gap-2">
                    <a
                      [routerLink]="['/projects', board.project_identifier, 'boards', board.id]"
                      class="text-base font-semibold text-[#1A67A3] hover:underline"
                    >
                      {{ board.name }}
                    </a>
                    <p-tag [value]="modeTranslationKey(board.board_mode) | transloco" severity="info" />
                  </div>
                  @if (!store.project()) {
                    <div class="mt-1 text-xs text-slate-500">{{ board.project_name }}</div>
                  }
                  @if (board.custom_field_name) {
                    <div class="mt-1 text-xs text-slate-500">
                      {{ 'BOARDS.CUSTOM_FIELD' | transloco }}: {{ board.custom_field_name }}
                    </div>
                  }
                </div>

                <div class="mt-4 flex items-center justify-between border-t border-slate-100 pt-3 text-xs text-slate-500">
                  <span>{{ board.column_count }} {{ 'BOARDS.COLUMNS_LABEL' | transloco }}</span>
                  @if (canDeleteBoard(board)) {
                    <button
                      type="button"
                      class="text-red-600 hover:text-red-700 cursor-pointer"
                      (click)="confirmDelete(board)"
                    >
                      <i class="pi pi-trash text-xs mr-1" aria-hidden="true"></i>
                      {{ 'COMMON.DELETE' | transloco }}
                    </button>
                  }
                </div>
              </div>
            }
          </div>
        }
      </div>

      <oh-create-board-dialog
        [visible]="createDialogVisible()"
        (visibleChange)="createDialogVisible.set($event)"
        [fixedProjectId]="store.project()?.id ?? null"
        (created)="onBoardCreated($event)"
      />
    }
  `,
})
export class BoardsListPageComponent implements OnInit {
  readonly store = inject(BoardsStore);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly confirmation = inject(ConfirmationService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly projectNotFound = signal(false);
  readonly moduleDisabled = signal(false);
  readonly createDialogVisible = signal(false);

  readonly canCreateBoard = computed(() => {
    const proj = this.store.project();
    if (this.auth.isAdmin()) {
      return proj ? proj.enabled_modules.includes('boards') : true;
    }
    if (proj) {
      return (
        proj.enabled_modules.includes('boards') &&
        this.projectCtx.hasPermissionForProject(proj.id, 'manage_boards')
      );
    }
    return this.projectCtx
      .activeProjects()
      .some(
        (p) =>
          p.enabled_modules.includes('boards') &&
          this.projectCtx.hasPermissionForProject(p.id, 'manage_boards'),
      );
  });

  ngOnInit(): void {
    this.route.paramMap.subscribe((params) => {
      const ident = params.get('identifier');
      void this.initForIdentifier(ident);
    });
  }

  private async initForIdentifier(ident: string | null): Promise<void> {
    this.projectNotFound.set(false);
    this.moduleDisabled.set(false);

    if (!ident) {
      await this.projectCtx.loadProjects();
      if (!this.auth.isAdmin()) {
        await this.projectCtx.ensurePermissionsLoaded(
          this.projectCtx.activeProjects().map((p) => p.id),
        );
      }
      await this.store.loadList(null);
      return;
    }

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
    await this.store.loadList(proj);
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

  canDeleteBoard(board: BoardSummaryDto): boolean {
    return (
      this.auth.isAdmin() ||
      this.projectCtx.hasPermissionForProject(board.project_id, 'manage_boards')
    );
  }

  confirmDelete(board: BoardSummaryDto): void {
    this.confirmation.confirm({
      message: this.transloco.translate('BOARDS.DELETE_CONFIRM', { name: board.name }),
      accept: () => {
        void (async () => {
          const ok = await this.store.deleteBoard(board.id);
          if (ok) {
            this.messageService.add({
              severity: 'success',
              summary: this.transloco.translate('COMMON.DELETED_SUCCESS'),
            });
          }
        })();
      },
    });
  }

  onBoardCreated(board: BoardSummaryDto): void {
    void this.router.navigate(['/projects', board.project_identifier, 'boards', board.id]);
  }
}
