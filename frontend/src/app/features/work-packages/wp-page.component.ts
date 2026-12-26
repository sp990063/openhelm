import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnDestroy, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { combineLatest, Subscription } from 'rxjs';
import { WorkPackageDto } from '../../core/models/shell.models';
import { BulkWorkPackageAction, WP_DETAIL_TABS, WpDetailTab } from '../../core/models/work-package.models';
import { MetadataService } from '../../core/services/metadata.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { QuickCreateWpService } from '../../core/services/quick-create-wp.service';
import { NotFoundComponent } from '../errors/not-found.component';
import { WpSplitPaneComponent } from './components/wp-split-pane/wp-split-pane.component';
import { WpTreeTableComponent } from './components/wp-table/wp-tree-table.component';
import { WpToolbarComponent } from './components/wp-toolbar/wp-toolbar.component';
import { WpWorkspaceStore } from './state/wp-workspace.store';

@Component({
  selector: 'oh-wp-page',
  standalone: true,
  providers: [WpWorkspaceStore],
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    DialogModule,
    InputTextModule,
    WpToolbarComponent,
    WpTreeTableComponent,
    WpSplitPaneComponent,
    NotFoundComponent,
  ],
  template: `
    @if (projectNotFound()) {
      <oh-not-found />
    } @else {
      <div class="space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h1 class="text-2xl font-bold text-slate-900">
            @if (projectCtx.currentProject(); as proj) {
              {{ proj.name }} — {{ 'WP.TITLE' | transloco }}
            } @else {
              {{ 'WP.TITLE' | transloco }}
            }
          </h1>
          @if (store.total() !== null) {
            <span class="text-xs text-slate-500">
              {{ store.items().length }} / {{ store.total() }}
            </span>
          }
        </div>

        <oh-wp-toolbar (querySelected)="onQuerySelected($event)" />

        @if (store.selectedWpIds().size > 0) {
          <div
            data-testid="wp-bulk-toolbar"
            class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-200 bg-sky-50 px-4 py-2.5 text-sm"
          >
            <div class="font-medium text-sky-900">
              {{ store.selectedWpIds().size }} {{ 'WP.BULK_SELECTED' | transloco }}
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <p-button
                [label]="'WP.BULK_EDIT' | transloco"
                icon="pi pi-pencil"
                size="small"
                data-testid="bulk-edit-btn"
                (onClick)="openBulkDialog('edit')"
              />
              <p-button
                [label]="'WP.BULK_MOVE' | transloco"
                icon="pi pi-folder-open"
                size="small"
                severity="secondary"
                data-testid="bulk-move-btn"
                (onClick)="openBulkDialog('move')"
              />
              <p-button
                [label]="'WP.BULK_DELETE' | transloco"
                icon="pi pi-trash"
                size="small"
                severity="danger"
                data-testid="bulk-delete-btn"
                (onClick)="openBulkDialog('delete')"
              />
              <p-button
                [label]="'COMMON.CLEAR' | transloco"
                [text]="true"
                size="small"
                (onClick)="store.clearSelection()"
              />
            </div>
          </div>
        }

        <div class="grid grid-cols-1 gap-4" [class.lg:grid-cols-12]="hasSelectedWp()">
          <div [class.lg:col-span-6]="hasSelectedWp()" [class.xl:col-span-7]="hasSelectedWp()">
            <oh-wp-tree-table (selectWp)="onSelectWp($event)" />
          </div>

          @if (hasSelectedWp()) {
            <div class="lg:col-span-6 xl:col-span-5">
              <oh-wp-split-pane
                (tabChange)="onTabChange($event)"
                (closePane)="onCloseSplitPane()"
              />
            </div>
          }
        </div>
      </div>

      <p-dialog
        [(visible)]="bulkDialogOpen"
        [modal]="true"
        [header]="bulkDialogHeader()"
        [style]="{ width: '480px', maxWidth: '95vw' }"
      >
        <form (ngSubmit)="submitBulk()" class="space-y-4">
          @if (store.bulkError(); as bulkErr) {
            <div
              data-testid="bulk-error-banner"
              role="alert"
              class="rounded border border-red-300 bg-red-50 px-3 py-2 text-xs text-red-800"
            >
              {{ bulkErr }}
            </div>
          }
          @if (bulkMode() === 'edit') {
            <div>
              <label class="mb-1 block text-xs font-medium text-slate-700">{{ 'COMMON.STATUS' | transloco }}</label>
              <select
                data-testid="bulk-status-select"
                [ngModel]="bulkStatusId()"
                (ngModelChange)="bulkStatusId.set($event ? +$event : null)"
                name="bulk_status_id"
                class="w-full rounded border border-slate-300 bg-white px-3 py-2 text-sm text-slate-800"
              >
                <option [ngValue]="null">— {{ 'WP.BULK_KEEP_EXISTING' | transloco }} —</option>
                @for (s of metadata.statuses(); track s.id) {
                  <option [ngValue]="s.id">{{ s.name }}</option>
                }
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium text-slate-700">{{ 'WP.PRIORITY' | transloco }}</label>
              <select
                data-testid="bulk-priority-select"
                [ngModel]="bulkPriorityId()"
                (ngModelChange)="bulkPriorityId.set($event ? +$event : null)"
                name="bulk_priority_id"
                class="w-full rounded border border-slate-300 bg-white px-3 py-2 text-sm text-slate-800"
              >
                <option [ngValue]="null">— {{ 'WP.BULK_KEEP_EXISTING' | transloco }} —</option>
                @for (p of metadata.priorities(); track p.id) {
                  <option [ngValue]="p.id">{{ p.name }}</option>
                }
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium text-slate-700">{{ 'WP.ASSIGNEE' | transloco }}</label>
              <select
                data-testid="bulk-assignee-select"
                [ngModel]="bulkAssigneeId()"
                (ngModelChange)="bulkAssigneeId.set($event ? +$event : null)"
                name="bulk_assignee_id"
                class="w-full rounded border border-slate-300 bg-white px-3 py-2 text-sm text-slate-800"
              >
                <option [ngValue]="null">— {{ 'WP.BULK_KEEP_EXISTING' | transloco }} —</option>
                @for (u of metadata.activeUsers(); track u.id) {
                  <option [ngValue]="u.id">{{ u.login }}</option>
                }
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs font-medium text-slate-700">{{ 'WP.BULK_COMMENT' | transloco }}</label>
              <input
                pInputText
                data-testid="bulk-comment-input"
                [ngModel]="bulkComment()"
                (ngModelChange)="bulkComment.set($event)"
                name="bulk_comment"
                class="w-full"
              />
            </div>
          } @else if (bulkMode() === 'move') {
            <div>
              <label class="mb-1 block text-xs font-medium text-slate-700">{{ 'WP.BULK_TARGET_PROJECT' | transloco }}</label>
              <select
                data-testid="bulk-target-project-select"
                [ngModel]="bulkTargetProjectId()"
                (ngModelChange)="bulkTargetProjectId.set($event ? +$event : null)"
                name="bulk_target_project_id"
                class="w-full rounded border border-slate-300 bg-white px-3 py-2 text-sm text-slate-800"
                required
              >
                <option [ngValue]="null">{{ 'COMMON.SELECT_PROJECT' | transloco }}</option>
                @for (proj of projectCtx.projects(); track proj.id) {
                  <option [ngValue]="proj.id">{{ proj.name }}</option>
                }
              </select>
            </div>
          } @else {
            <p class="text-sm text-red-700">
              {{ 'WP.BULK_DELETE_CONFIRM' | transloco }} ({{ store.selectedWpIds().size }})
            </p>
          }

          <div class="flex justify-end gap-2 pt-2">
            <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="bulkDialogOpen.set(false)" />
            <button
              pButton
              type="submit"
              data-testid="bulk-apply-btn"
              [disabled]="store.bulkMutating()"
              [severity]="bulkMode() === 'delete' ? 'danger' : 'primary'"
            >{{ 'COMMON.APPLY' | transloco }}</button>
          </div>
        </form>
      </p-dialog>
    }
  `,
})
export class WpPageComponent implements OnInit, OnDestroy {
  readonly store = inject(WpWorkspaceStore);
  readonly projectCtx = inject(ProjectContextService);
  readonly metadata = inject(MetadataService);
  private readonly transloco = inject(TranslocoService);
  private readonly quickCreate = inject(QuickCreateWpService);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);

  readonly projectNotFound = signal(false);
  readonly hasSelectedWp = computed(() => this.store.selectedWpId() !== null);

  readonly bulkDialogOpen = signal(false);
  readonly bulkMode = signal<BulkWorkPackageAction>('edit');
  readonly bulkStatusId = signal<number | null>(null);
  readonly bulkPriorityId = signal<number | null>(null);
  readonly bulkAssigneeId = signal<number | null>(null);
  readonly bulkComment = signal('');
  readonly bulkTargetProjectId = signal<number | null>(null);

  bulkDialogHeader(): string {
    switch (this.bulkMode()) {
      case 'move':
        return this.transloco.translate('WP.BULK_MOVE');
      case 'delete':
        return this.transloco.translate('WP.BULK_DELETE');
      default:
        return this.transloco.translate('WP.BULK_EDIT');
    }
  }

  openBulkDialog(mode: BulkWorkPackageAction): void {
    this.store.bulkError.set(null);
    this.bulkMode.set(mode);
    this.bulkStatusId.set(null);
    this.bulkPriorityId.set(null);
    this.bulkAssigneeId.set(null);
    this.bulkComment.set('');
    this.bulkTargetProjectId.set(null);
    this.bulkDialogOpen.set(true);
  }

  async submitBulk(): Promise<void> {
    const ids = Array.from(this.store.selectedWpIds());
    if (ids.length === 0) {
      return;
    }
    const mode = this.bulkMode();
    if (mode === 'move') {
      const targetPid = this.bulkTargetProjectId();
      if (!targetPid) {
        return;
      }
      const res = await this.store.executeBulk({
        action: 'move',
        work_package_ids: ids,
        target_project_id: targetPid,
      });
      if (res) {
        this.bulkDialogOpen.set(false);
      }
      return;
    }

    if (mode === 'delete') {
      const res = await this.store.executeBulk({
        action: 'delete',
        work_package_ids: ids,
      });
      if (res) {
        this.bulkDialogOpen.set(false);
      }
      return;
    }

    const updates: Record<string, unknown> = {};
    if (this.bulkStatusId() !== null) updates['status_id'] = this.bulkStatusId();
    if (this.bulkPriorityId() !== null) updates['priority_id'] = this.bulkPriorityId();
    if (this.bulkAssigneeId() !== null) updates['assigned_to_id'] = this.bulkAssigneeId();
    if (this.bulkComment().trim()) updates['comment'] = this.bulkComment().trim();

    const res = await this.store.executeBulk({
      action: 'edit',
      work_package_ids: ids,
      updates,
    });
    if (res) {
      this.bulkDialogOpen.set(false);
    }
  }

  private routeSub?: Subscription;
  private createdSub?: Subscription;
  private lastScopeKey = '';
  private lastDetailId: number | null = null;

  ngOnInit(): void {
    this.routeSub = combineLatest([this.route.paramMap, this.route.queryParamMap]).subscribe(
      ([pm, qm]) => {
        void this.handleRouteChange(pm.get('identifier'), pm.get('wpId'), pm.get('tab'), qm.get('query_id'));
      },
    );

    this.createdSub = this.quickCreate.created$.subscribe((created) => {
      void this.store.loadWorkPackages();
      if (this.store.selectedWpId() === created.id) {
        void this.store.loadDetail(created.id);
      }
    });
  }

  ngOnDestroy(): void {
    this.routeSub?.unsubscribe();
    this.createdSub?.unsubscribe();
  }

  private async handleRouteChange(
    identifier: string | null,
    wpIdStr: string | null,
    tabStr: string | null,
    queryIdStr: string | null,
  ): Promise<void> {
    this.projectNotFound.set(false);
    const queryId = queryIdStr ? Number(queryIdStr) : null;
    const validQueryId = queryId !== null && Number.isFinite(queryId) && queryId > 0 ? queryId : null;

    let projectId: number | null = null;
    if (identifier) {
      const proj = await this.projectCtx.loadProject(identifier);
      if (!proj) {
        this.projectNotFound.set(true);
        return;
      }
      projectId = proj.id;
    }

    const scopeKey = `${identifier ?? '__global__'}::${validQueryId ?? 'none'}`;
    if (scopeKey !== this.lastScopeKey) {
      this.lastScopeKey = scopeKey;
      await this.store.initScope(projectId, identifier, validQueryId);
    }

    const wpId = wpIdStr ? Number(wpIdStr) : null;
    if (wpId !== null && Number.isFinite(wpId) && wpId > 0) {
      const tab: WpDetailTab =
        tabStr && WP_DETAIL_TABS.includes(tabStr as WpDetailTab) ? (tabStr as WpDetailTab) : 'overview';
      this.store.selectedTab.set(tab);
      if (wpId !== this.lastDetailId) {
        this.lastDetailId = wpId;
        await this.store.loadDetail(wpId);
      }
    } else {
      this.lastDetailId = null;
      this.store.clearDetail();
    }
  }

  onSelectWp(wp: WorkPackageDto): void {
    const queryId = this.store.activeQueryId();
    void this.router.navigate(
      ['/projects', wp.project_identifier, 'work-packages', 'details', wp.id, 'overview'],
      { queryParams: queryId ? { query_id: queryId } : {} },
    );
  }

  onTabChange(tab: WpDetailTab): void {
    const wp = this.store.detail();
    const wpId = this.store.selectedWpId();
    if (!wpId) {
      return;
    }
    const ident = wp?.project_identifier ?? this.store.projectIdentifier();
    const queryId = this.store.activeQueryId();
    this.store.selectedTab.set(tab);
    if (ident) {
      void this.router.navigate(
        ['/projects', ident, 'work-packages', 'details', wpId, tab],
        { queryParams: queryId ? { query_id: queryId } : {} },
      );
    } else {
      void this.router.navigate(
        ['/work-packages', 'details', wpId, tab],
        { queryParams: queryId ? { query_id: queryId } : {} },
      );
    }
  }

  onCloseSplitPane(): void {
    const ident = this.store.projectIdentifier();
    const queryId = this.store.activeQueryId();
    if (ident) {
      void this.router.navigate(['/projects', ident, 'work-packages'], {
        queryParams: queryId ? { query_id: queryId } : {},
      });
    } else {
      void this.router.navigate(['/work-packages'], {
        queryParams: queryId ? { query_id: queryId } : {},
      });
    }
  }

  onQuerySelected(queryId: number | null): void {
    void this.router.navigate([], {
      relativeTo: this.route,
      queryParams: { query_id: queryId ?? null },
      queryParamsHandling: 'merge',
    });
  }
}
