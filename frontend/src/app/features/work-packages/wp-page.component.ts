import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnDestroy, OnInit, signal } from '@angular/core';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { combineLatest, Subscription } from 'rxjs';
import { WorkPackageDto } from '../../core/models/shell.models';
import { WP_DETAIL_TABS, WpDetailTab } from '../../core/models/work-package.models';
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
    TranslocoPipe,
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
    }
  `,
})
export class WpPageComponent implements OnInit, OnDestroy {
  readonly store = inject(WpWorkspaceStore);
  readonly projectCtx = inject(ProjectContextService);
  private readonly quickCreate = inject(QuickCreateWpService);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);

  readonly projectNotFound = signal(false);
  readonly hasSelectedWp = computed(() => this.store.selectedWpId() !== null);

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
