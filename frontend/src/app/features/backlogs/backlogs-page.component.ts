import { CdkDrag, CdkDragDrop, CdkDropList, CdkDropListGroup } from '@angular/cdk/drag-drop';
import { CommonModule } from '@angular/common';
import { Component, computed, DestroyRef, inject, OnInit, signal } from '@angular/core';
import { takeUntilDestroyed, toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ConfirmationService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TagModule } from '@openng/optimus-ui/tag';
import { AuthStore } from '../../core/auth/auth.store';
import { CompleteSprintRequest, SprintDto } from '../../core/models/backlog.models';
import { ProjectDto, WorkPackageDto } from '../../core/models/shell.models';
import { ProjectContextService } from '../../core/services/project-context.service';
import { QuickCreateWpService } from '../../core/services/quick-create-wp.service';
import { ModuleDisabledStateComponent } from '../../shared/components/module-disabled-state.component';
import { WpDetailDrawerComponent } from '../../shared/components/wp-detail-drawer.component';
import { NotFoundComponent } from '../errors/not-found.component';
import {
  BacklogWpRowComponent,
  StoryPointsCommitEvent,
} from './components/backlog-wp-row.component';
import { SprintBurndownChartComponent } from './components/sprint-burndown-chart.component';
import { CompleteSprintDialogComponent, SprintDialogComponent } from './components/sprint-dialog.component';
import { BacklogsStore } from './state/backlogs.store';

@Component({
  selector: 'oh-backlogs-page',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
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
    BacklogWpRowComponent,
    SprintBurndownChartComponent,
    SprintDialogComponent,
    CompleteSprintDialogComponent,
  ],
  providers: [BacklogsStore],
  template: `
    @if (projectNotFound()) {
      <oh-not-found />
    } @else if (moduleDisabled() && store.project(); as proj) {
      <oh-module-disabled-state [project]="proj" moduleKey="backlogs" />
    } @else {
      <div class="space-y-5">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 class="text-xl font-semibold text-slate-900">
              {{ 'BACKLOGS.TITLE' | transloco }}
            </h1>
            @if (store.project(); as proj) {
              <p class="text-xs text-slate-500">{{ proj.name }}</p>
            }
          </div>
          <div class="flex flex-wrap items-center gap-2">
            @if (store.canManageSprints()) {
              <button
                type="button"
                data-testid="new-sprint-btn"
                (click)="openCreateSprint()"
                class="inline-flex items-center gap-1.5 rounded border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 cursor-pointer"
              >
                <i class="pi pi-plus text-[11px]" aria-hidden="true"></i>
                <span>{{ 'SPRINTS.NEW_SPRINT' | transloco }}</span>
              </button>
            }
            @if (store.canEditWps()) {
              <button
                type="button"
                (click)="openNewWp(null)"
                class="inline-flex items-center gap-1.5 rounded bg-[#1A67A3] px-3 py-2 text-xs font-medium text-white hover:bg-[#155689] cursor-pointer"
              >
                <i class="pi pi-plus text-[11px]" aria-hidden="true"></i>
                <span>{{ 'WP.NEW_WP' | transloco }}</span>
              </button>
            }
          </div>
        </div>

        @if (store.errorBanner(); as err) {
          <div
            class="flex items-center justify-between rounded border border-red-300 bg-red-50 px-4 py-2.5 text-sm text-red-800"
            role="alert"
            data-testid="backlog-error-banner"
          >
            <span>{{ err }}</span>
            <button type="button" class="text-xs underline cursor-pointer" (click)="store.clearError()">
              {{ 'COMMON.DISMISS' | transloco }}
            </button>
          </div>
        }

        <!-- Burndown Section -->
        @if (store.sprints().length > 0) {
          <div class="space-y-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <h2 class="text-sm font-semibold text-slate-800">
                  {{ 'BURNDOWN.TITLE' | transloco }}
                </h2>
                @if (store.activeSprints().length > 1) {
                  <span class="rounded bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700">
                    {{ store.activeSprints().length }} {{ 'SPRINTS.CONCURRENT_ACTIVE_HINT' | transloco }}
                  </span>
                }
              </div>
              <div class="flex items-center gap-2">
                <p-select
                  data-testid="burndown-sprint-select"
                  [options]="burndownSprintOptions()"
                  [ngModel]="store.selectedBurndownSprintId()"
                  (ngModelChange)="onSelectBurndownSprint($event)"
                  optionLabel="label"
                  optionValue="value"
                  styleClass="min-w-[14rem]"
                />
              </div>
            </div>
            <oh-sprint-burndown-chart [data]="store.burndownData()" />
          </div>
        }

        @if (store.loading()) {
          <div class="rounded border border-slate-200 bg-white p-8 text-center text-sm text-slate-500">
            <i class="pi pi-spin pi-spinner mr-2" aria-hidden="true"></i>
            {{ 'COMMON.LOADING' | transloco }}
          </div>
        } @else {
          <div class="space-y-6" cdkDropListGroup>
            <!-- Active Sprints (multi-active concurrently supported) -->
            <section class="space-y-3">
              <h2 class="text-sm font-semibold uppercase tracking-wide text-slate-500">
                {{ 'SPRINTS.ACTIVE_SPRINTS' | transloco }} ({{ store.activeSprints().length }})
              </h2>
              @for (sprint of store.activeSprints(); track sprint.id) {
                <div class="rounded-lg border border-emerald-200 bg-white shadow-xs">
                  <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-100 px-4 py-3">
                    <div class="space-y-0.5">
                      <div class="flex items-center gap-2">
                        <span class="font-semibold text-slate-900">{{ sprint.name }}</span>
                        <p-tag [value]="'SPRINTS.STATUS_ACTIVE' | transloco" severity="success" />
                        <span class="text-xs text-slate-500">
                          {{ sprint.start_date }} — {{ sprint.finish_date }}
                        </span>
                      </div>
                      @if (sprint.goal) {
                        <p class="text-xs text-slate-600">{{ sprint.goal }}</p>
                      }
                    </div>
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="rounded bg-blue-50 px-2 py-1 text-xs font-semibold text-[#1A67A3]">
                        {{ store.sprintTotalPoints(sprint.id) }} {{ 'BACKLOGS.PTS' | transloco }}
                      </span>
                      <button
                        type="button"
                        (click)="store.selectBurndownSprint(sprint.id)"
                        class="rounded border border-slate-200 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 cursor-pointer"
                      >
                        {{ 'BURNDOWN.TITLE' | transloco }}
                      </button>
                      @if (store.canManageSprints()) {
                        <button
                          type="button"
                          (click)="openEditSprint(sprint)"
                          class="rounded border border-slate-200 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 cursor-pointer"
                        >
                          {{ 'COMMON.EDIT' | transloco }}
                        </button>
                        <button
                          type="button"
                          [attr.data-testid]="'complete-sprint-btn-' + sprint.id"
                          (click)="openCompleteSprint(sprint)"
                          class="rounded bg-emerald-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-emerald-700 cursor-pointer"
                        >
                          {{ 'SPRINTS.COMPLETE_SPRINT' | transloco }}
                        </button>
                      }
                    </div>
                  </div>

                  <div
                    cdkDropList
                    [id]="'sprint-' + sprint.id"
                    [cdkDropListData]="store.sprintItems(sprint.id)"
                    (cdkDropListDropped)="onDrop($event, sprint.id)"
                    class="divide-y divide-slate-100 min-h-[48px]"
                  >
                    @for (wp of store.sprintItems(sprint.id); track wp.id) {
                      <oh-backlog-wp-row
                        cdkDrag
                        [cdkDragData]="wp"
                        [cdkDragDisabled]="!store.canEditWps()"
                        [attr.data-testid]="'backlog-item-' + wp.id"
                        [wp]="wp"
                        [canEdit]="store.canEditWps()"
                        (openDetail)="selectedWpId.set($event)"
                        (storyPointsCommit)="onStoryPointsCommit($event)"
                      />
                    } @empty {
                      <div class="px-4 py-4 text-center text-xs text-slate-400">
                        {{ 'SPRINTS.EMPTY_SPRINT' | transloco }}
                      </div>
                    }
                  </div>
                </div>
              }
            </section>

            <!-- Planned Sprints -->
            <section class="space-y-3">
              <h2 class="text-sm font-semibold uppercase tracking-wide text-slate-500">
                {{ 'SPRINTS.PLANNED_SPRINTS' | transloco }} ({{ store.plannedSprints().length }})
              </h2>
              @for (sprint of store.plannedSprints(); track sprint.id) {
                <div class="rounded-lg border border-slate-200 bg-white shadow-xs">
                  <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-100 px-4 py-3">
                    <div class="space-y-0.5">
                      <div class="flex items-center gap-2">
                        <span class="font-semibold text-slate-900">{{ sprint.name }}</span>
                        <p-tag [value]="'SPRINTS.STATUS_PLANNED' | transloco" severity="secondary" />
                        @if (sprint.start_date || sprint.finish_date) {
                          <span class="text-xs text-slate-500">
                            {{ sprint.start_date || '—' }} — {{ sprint.finish_date || '—' }}
                          </span>
                        }
                      </div>
                      @if (sprint.goal) {
                        <p class="text-xs text-slate-600">{{ sprint.goal }}</p>
                      }
                    </div>
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="rounded bg-blue-50 px-2 py-1 text-xs font-semibold text-[#1A67A3]">
                        {{ store.sprintTotalPoints(sprint.id) }} {{ 'BACKLOGS.PTS' | transloco }}
                      </span>
                      @if (store.canManageSprints()) {
                        <button
                          type="button"
                          [attr.data-testid]="'start-sprint-btn-' + sprint.id"
                          (click)="onStartSprint(sprint)"
                          class="rounded bg-[#1A67A3] px-2.5 py-1 text-xs font-medium text-white hover:bg-[#155689] cursor-pointer"
                        >
                          {{ 'SPRINTS.START_SPRINT' | transloco }}
                        </button>
                        <button
                          type="button"
                          (click)="openEditSprint(sprint)"
                          class="rounded border border-slate-200 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 cursor-pointer"
                        >
                          {{ 'COMMON.EDIT' | transloco }}
                        </button>
                        <button
                          type="button"
                          (click)="confirmDeleteSprint(sprint)"
                          class="rounded border border-red-200 px-2.5 py-1 text-xs font-medium text-red-600 hover:bg-red-50 cursor-pointer"
                        >
                          {{ 'COMMON.DELETE' | transloco }}
                        </button>
                      }
                    </div>
                  </div>

                  <div
                    cdkDropList
                    [id]="'sprint-' + sprint.id"
                    [cdkDropListData]="store.sprintItems(sprint.id)"
                    (cdkDropListDropped)="onDrop($event, sprint.id)"
                    class="divide-y divide-slate-100 min-h-[48px]"
                  >
                    @for (wp of store.sprintItems(sprint.id); track wp.id) {
                      <oh-backlog-wp-row
                        cdkDrag
                        [cdkDragData]="wp"
                        [cdkDragDisabled]="!store.canEditWps()"
                        [attr.data-testid]="'backlog-item-' + wp.id"
                        [wp]="wp"
                        [canEdit]="store.canEditWps()"
                        (openDetail)="selectedWpId.set($event)"
                        (storyPointsCommit)="onStoryPointsCommit($event)"
                      />
                    } @empty {
                      <div class="px-4 py-4 text-center text-xs text-slate-400">
                        {{ 'SPRINTS.EMPTY_SPRINT' | transloco }}
                      </div>
                    }
                  </div>
                </div>
              }
            </section>

            <!-- Product Backlog -->
            <section class="space-y-3">
              <div class="flex items-center justify-between">
                <h2 class="text-sm font-semibold uppercase tracking-wide text-slate-500">
                  {{ 'BACKLOGS.PRODUCT_BACKLOG' | transloco }} ({{ store.backlogItems().length }})
                </h2>
                <span class="rounded bg-slate-100 px-2 py-1 text-xs font-semibold text-slate-700">
                  {{ store.backlogTotalPoints() }} {{ 'BACKLOGS.PTS' | transloco }}
                </span>
              </div>

              <div
                cdkDropList
                id="backlog"
                data-testid="product-backlog-list"
                [cdkDropListData]="store.backlogItems()"
                (cdkDropListDropped)="onDrop($event, null)"
                class="rounded-lg border border-slate-200 bg-white divide-y divide-slate-100 min-h-[72px]"
              >
                @for (wp of store.backlogItems(); track wp.id) {
                  <oh-backlog-wp-row
                    cdkDrag
                    [cdkDragData]="wp"
                    [cdkDragDisabled]="!store.canEditWps()"
                    [attr.data-testid]="'backlog-item-' + wp.id"
                    [wp]="wp"
                    [canEdit]="store.canEditWps()"
                    (openDetail)="selectedWpId.set($event)"
                    (storyPointsCommit)="onStoryPointsCommit($event)"
                  />
                } @empty {
                  <div class="px-4 py-6 text-center text-xs text-slate-400">
                    {{ 'BACKLOGS.EMPTY_BACKLOG' | transloco }}
                  </div>
                }
              </div>
            </section>

            <!-- Completed Sprints -->
            @if (store.completedSprints().length > 0) {
              <section class="space-y-2">
                <button
                  type="button"
                  (click)="showCompleted.set(!showCompleted())"
                  class="flex items-center gap-2 text-sm font-semibold uppercase tracking-wide text-slate-500 cursor-pointer"
                >
                  <i
                    class="pi text-xs"
                    [class.pi-chevron-down]="showCompleted()"
                    [class.pi-chevron-right]="!showCompleted()"
                    aria-hidden="true"
                  ></i>
                  <span>{{ 'SPRINTS.COMPLETED_SPRINTS' | transloco }} ({{ store.completedSprints().length }})</span>
                </button>
                @if (showCompleted()) {
                  <div class="space-y-3">
                    @for (sprint of store.completedSprints(); track sprint.id) {
                      <div class="rounded-lg border border-slate-200 bg-slate-50 p-3">
                        <div class="flex flex-wrap items-center justify-between gap-2">
                          <div class="flex items-center gap-2">
                            <span class="font-medium text-slate-800">{{ sprint.name }}</span>
                            <p-tag [value]="'SPRINTS.STATUS_COMPLETED' | transloco" severity="info" />
                            <span class="text-xs text-slate-500">
                              {{ sprint.completed_points }} / {{ sprint.total_points }} {{ 'BACKLOGS.PTS' | transloco }}
                            </span>
                          </div>
                          <button
                            type="button"
                            (click)="store.selectBurndownSprint(sprint.id)"
                            class="rounded border border-slate-200 bg-white px-2.5 py-1 text-xs text-slate-700 hover:bg-slate-100 cursor-pointer"
                          >
                            {{ 'BURNDOWN.TITLE' | transloco }}
                          </button>
                        </div>
                      </div>
                    }
                  </div>
                }
              </section>
            }
          </div>
        }
      </div>

      <oh-sprint-dialog
        [visible]="sprintDialogVisible()"
        (visibleChange)="sprintDialogVisible.set($event)"
        [sprint]="editingSprint()"
        [saving]="store.saving()"
        (saved)="onSaveSprint($event)"
      />

      <oh-complete-sprint-dialog
        [visible]="completeDialogVisible()"
        (visibleChange)="completeDialogVisible.set($event)"
        [completingSprint]="completingSprint()"
        [availableTargets]="store.sprints()"
        [saving]="store.saving()"
        (confirmed)="onConfirmComplete($event)"
      />

      <oh-wp-detail-drawer
        [wpId]="selectedWpId()"
        (closed)="selectedWpId.set(null)"
        (wpUpdated)="store.reload()"
      />
    }
  `,
})
export class BacklogsPageComponent implements OnInit {
  readonly store = inject(BacklogsStore);
  private readonly route = inject(ActivatedRoute);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly quickCreate = inject(QuickCreateWpService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly transloco = inject(TranslocoService);
  private readonly destroyRef = inject(DestroyRef);

  readonly projectNotFound = signal(false);
  readonly moduleDisabled = signal(false);
  readonly selectedWpId = signal<number | null>(null);
  readonly sprintDialogVisible = signal(false);
  readonly editingSprint = signal<SprintDto | null>(null);
  readonly completeDialogVisible = signal(false);
  readonly completingSprint = signal<SprintDto | null>(null);
  readonly showCompleted = signal(false);

  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly burndownSprintOptions = computed(() => {
    this.activeTranslations();
    return this.store.burndownCandidates().map((s) => ({
      label: `${s.name} (${this.sprintStatusLabel(s.status)})`,
      value: s.id,
    }));
  });

  private sprintStatusLabel(status: SprintDto['status']): string {
    switch (status) {
      case 'active':
        return this.transloco.translate('SPRINTS.STATUS_ACTIVE');
      case 'completed':
        return this.transloco.translate('SPRINTS.STATUS_COMPLETED');
      case 'planned':
        return this.transloco.translate('SPRINTS.STATUS_PLANNED');
    }
  }

  constructor() {
    this.quickCreate.created$
      .pipe(takeUntilDestroyed(this.destroyRef))
      .subscribe((wp) => {
        if (this.store.project()?.id === wp.project_id) {
          void this.store.reload();
        }
      });
  }

  ngOnInit(): void {
    this.route.paramMap.subscribe((params) => {
      const ident = params.get('identifier');
      if (ident) {
        void this.initProject(ident);
      }
    });
  }

  private async initProject(ident: string): Promise<void> {
    this.projectNotFound.set(false);
    this.moduleDisabled.set(false);
    const proj: ProjectDto | null = await this.projectCtx.loadProject(ident);
    if (!proj) {
      this.projectNotFound.set(true);
      return;
    }
    if (!proj.enabled_modules.includes('backlogs')) {
      this.store.project.set(proj);
      this.moduleDisabled.set(true);
      return;
    }
    if (!this.auth.isAdmin()) {
      await this.projectCtx.loadPermissions(proj.id);
    }
    await this.store.load(proj);
  }

  onSelectBurndownSprint(sprintId: number): void {
    if (sprintId) {
      void this.store.selectBurndownSprint(sprintId);
    }
  }

  onDrop(event: CdkDragDrop<WorkPackageDto[]>, targetSprintId: number | null): void {
    void this.store.moveItem(event, targetSprintId);
  }

  async onStoryPointsCommit(ev: StoryPointsCommitEvent): Promise<void> {
    const ok = await this.store.updateStoryPoints(ev.wp, ev.rawValue);
    if (!ok) {
      ev.resetDom();
    }
  }

  openCreateSprint(): void {
    this.editingSprint.set(null);
    this.sprintDialogVisible.set(true);
  }

  openEditSprint(sprint: SprintDto): void {
    this.editingSprint.set(sprint);
    this.sprintDialogVisible.set(true);
  }

  async onSaveSprint(payload: {
    name: string;
    goal: string | null;
    start_date: string | null;
    finish_date: string | null;
  }): Promise<void> {
    const existing = this.editingSprint();
    const ok = existing
      ? await this.store.updateSprint(existing.id, payload)
      : await this.store.createSprint(payload);
    if (ok) {
      this.sprintDialogVisible.set(false);
    }
  }

  onStartSprint(sprint: SprintDto): void {
    if (!sprint.start_date || !sprint.finish_date) {
      this.openEditSprint(sprint);
      return;
    }
    void this.store.startSprint(sprint.id);
  }

  openCompleteSprint(sprint: SprintDto): void {
    this.completingSprint.set(sprint);
    this.completeDialogVisible.set(true);
  }

  async onConfirmComplete(payload: CompleteSprintRequest): Promise<void> {
    const s = this.completingSprint();
    if (!s) {
      return;
    }
    const ok = await this.store.completeSprint(s.id, payload);
    if (ok) {
      this.completeDialogVisible.set(false);
      this.completingSprint.set(null);
    }
  }

  confirmDeleteSprint(sprint: SprintDto): void {
    this.confirmation.confirm({
      message: this.transloco.translate('SPRINTS.DELETE_CONFIRM', { name: sprint.name }),
      accept: () => {
        void this.store.deleteSprint(sprint.id);
      },
    });
  }

  openNewWp(sprintId: number | null): void {
    const proj = this.store.project();
    if (!proj) {
      return;
    }
    this.quickCreate.open({
      projectId: proj.id,
      sprintId,
      skipNavigate: true,
    });
  }
}
