import { computed, inject, Injectable, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { catchError, firstValueFrom, of } from 'rxjs';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { CustomActionDto } from '../../../core/models/admin.models';
import { CategoryDto, VersionDto } from '../../../core/models/project.models';
import {
  WorkPackageDto,
  WpGroupSumDto,
  WpSumsDto,
} from '../../../core/models/shell.models';
import {
  ApprovalRequestDetailDto,
  BulkWorkPackagesRequest,
  BulkWorkPackagesResponse,
  SavedQueryDto,
  UpdateWorkPackageRequest,
  WorkPackageDetailResponse,
  WorkPackageMutationResponse,
  WpDetailTab,
  WpFilterSpec,
  WpSortTuple,
} from '../../../core/models/work-package.models';
import { MetadataService } from '../../../core/services/metadata.service';
import { NotificationService } from '../../../core/services/notification.service';
import { ProjectContextService } from '../../../core/services/project-context.service';
import { ProjectApiService } from '../../projects/services/project-api.service';
import { WpApiService } from '../services/wp-api.service';

export type WpVirtualRow =
  | {
      kind: 'group';
      trackKey: string;
      groupKey: string | null;
      label: string;
      sum?: WpGroupSumDto;
    }
  | {
      kind: 'wp';
      trackKey: string;
      wp: WorkPackageDto;
      indentLevel: number;
      hasChildren: boolean;
      isCollapsed: boolean;
    };

@Injectable()
export class WpWorkspaceStore {
  private readonly wpApi = inject(WpApiService);
  private readonly projectApi = inject(ProjectApiService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly metadata = inject(MetadataService);
  private readonly notifications = inject(NotificationService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  private readonly wpPatchQueues = new Map<number, Promise<void>>();
  private readonly latestKnownLocks = new Map<number, number>();

  // Scope
  readonly projectId = signal<number | null>(null);
  readonly projectIdentifier = signal<string | null>(null);

  // Query state
  readonly quickSearch = signal<string>('');
  readonly filters = signal<WpFilterSpec[]>([]);
  readonly sortBy = signal<WpSortTuple[]>([['id', 'desc']]);
  readonly groupBy = signal<string | null>(null);
  readonly showHierarchies = signal<boolean>(true);
  readonly showSums = signal<boolean>(false);
  readonly includeSubprojects = signal<boolean>(true);
  readonly limit = signal<number>(100);

  // List state
  readonly items = signal<WorkPackageDto[]>([]);
  readonly total = signal<number | null>(null);
  readonly hasMore = signal<boolean>(false);
  readonly nextCursor = signal<string | null>(null);
  readonly sums = signal<WpSumsDto | null>(null);
  readonly groupSums = signal<WpGroupSumDto[]>([]);
  readonly loadingList = signal<boolean>(false);
  readonly collapsedParentIds = signal<Set<number>>(new Set());

  // Saved Queries
  readonly savedQueries = signal<SavedQueryDto[]>([]);
  readonly activeQueryId = signal<number | null>(null);
  readonly activeQuery = computed(
    () => this.savedQueries().find((q) => q.id === this.activeQueryId()) ?? null,
  );

  // Detail split pane
  readonly selectedWpId = signal<number | null>(null);
  readonly selectedTab = signal<WpDetailTab>('overview');
  readonly detail = signal<WorkPackageDetailResponse | null>(null);
  readonly approvals = signal<ApprovalRequestDetailDto[]>([]);
  readonly detailLoading = signal<boolean>(false);
  readonly detailNotFound = signal<boolean>(false);
  readonly approvalLockInitiated = signal<boolean>(false);
  readonly mutationSeq = signal<number>(0);

  // Selection, Bulk & Custom Actions
  readonly selectedWpIds = signal<Set<number>>(new Set());
  readonly bulkMutating = signal<boolean>(false);
  readonly bulkError = signal<string | null>(null);
  readonly availableCustomActions = signal<CustomActionDto[]>([]);
  readonly executingCustomActionId = signal<number | null>(null);

  notifyMutation(): void {
    this.mutationSeq.update((n) => n + 1);
  }

  // Project-scoped dropdowns for detail/create
  readonly versions = signal<VersionDto[]>([]);
  readonly categories = signal<CategoryDto[]>([]);

  readonly effectiveFilters = computed<WpFilterSpec[]>(() => {
    const list = [...this.filters()];
    const q = this.quickSearch().trim();
    if (q) {
      list.push({ field: 'search', operator: '~', values: [q] });
    }
    return list;
  });

  readonly flattenedRows = computed<WpVirtualRow[]>(() => {
    this.activeTranslations();
    const all = this.items();
    if (all.length === 0) {
      return [];
    }

    const byId = new Map<number, WorkPackageDto>();
    const childrenSet = new Set<number>();
    for (const wp of all) {
      byId.set(wp.id, wp);
      if (wp.parent_id != null) {
        childrenSet.add(wp.parent_id);
      }
    }

    const collapsed = this.collapsedParentIds();
    const isHier = this.showHierarchies();
    const grp = this.groupBy();

    const visibleItems = all.filter((wp) => {
      if (!isHier) {
        return true;
      }
      let curParent = wp.parent_id;
      while (curParent != null) {
        if (collapsed.has(curParent)) {
          return false;
        }
        curParent = byId.get(curParent)?.parent_id ?? null;
      }
      return true;
    });

    const computeIndent = (wp: WorkPackageDto): number => {
      if (!isHier) {
        return 0;
      }
      let level = 0;
      let curParent = wp.parent_id;
      while (curParent != null) {
        const parentRow = byId.get(curParent);
        if (!parentRow) {
          break;
        }
        level++;
        curParent = parentRow.parent_id;
      }
      return level;
    };

    if (!grp) {
      return visibleItems.map((wp) => ({
        kind: 'wp',
        trackKey: `wp-${wp.id}`,
        wp,
        indentLevel: computeIndent(wp),
        hasChildren: isHier && childrenSet.has(wp.id),
        isCollapsed: collapsed.has(wp.id),
      }));
    }

    const sumMap = new Map<string, WpGroupSumDto>();
    for (const gs of this.groupSums()) {
      sumMap.set(gs.group_key ?? '__null__', gs);
    }

    const buckets = new Map<string, { groupKey: string | null; label: string; rows: WorkPackageDto[] }>();
    for (const wp of visibleItems) {
      const { key, label } = this.resolveGroupBucket(wp, grp);
      const mapKey = key ?? '__null__';
      let bucket = buckets.get(mapKey);
      if (!bucket) {
        bucket = { groupKey: key, label, rows: [] };
        buckets.set(mapKey, bucket);
      }
      bucket.rows.push(wp);
    }

    const out: WpVirtualRow[] = [];
    for (const [mapKey, bucket] of buckets.entries()) {
      out.push({
        kind: 'group',
        trackKey: `grp-${mapKey}`,
        groupKey: bucket.groupKey,
        label: bucket.label,
        sum: sumMap.get(mapKey),
      });
      for (const wp of bucket.rows) {
        out.push({
          kind: 'wp',
          trackKey: `wp-${wp.id}`,
          wp,
          indentLevel: computeIndent(wp),
          hasChildren: isHier && childrenSet.has(wp.id),
          isCollapsed: collapsed.has(wp.id),
        });
      }
    }
    return out;
  });

  async initScope(projectId: number | null, projectIdentifier: string | null, queryId: number | null): Promise<void> {
    this.projectId.set(projectId);
    this.projectIdentifier.set(projectIdentifier);
    await this.metadata.ensureLoaded();
    if (!this.auth.isAdmin()) {
      if (projectId !== null) {
        await this.projectCtx.ensurePermissionsLoaded([projectId]);
      } else {
        if (this.projectCtx.projects().length === 0) {
          await this.projectCtx.loadProjects();
        }
        await this.projectCtx.ensurePermissionsLoaded(this.projectCtx.projects().map((p) => p.id));
      }
    }
    await Promise.all([
      this.loadSavedQueries(),
      this.loadProjectLookups(projectId),
    ]);
    if (queryId != null) {
      await this.applyQueryById(queryId);
    } else {
      this.activeQueryId.set(null);
      await this.loadWorkPackages();
    }
  }

  async loadProjectLookups(projectId: number | null): Promise<void> {
    if (!projectId) {
      this.versions.set([]);
      this.categories.set([]);
      return;
    }
    const [vers, cats] = await Promise.all([
      firstValueFrom(this.projectApi.listVersions(projectId).pipe(catchError(() => of<VersionDto[]>([])))),
      firstValueFrom(this.projectApi.listCategories(projectId).pipe(catchError(() => of<CategoryDto[]>([])))),
    ]);
    this.versions.set(vers);
    this.categories.set(cats);
  }

  async loadSavedQueries(): Promise<void> {
    const pid = this.projectId();
    if (!this.auth.isAdmin() && pid !== null) {
      await this.projectCtx.ensurePermissionsLoaded([pid]);
      if (!this.projectCtx.hasPermissionForProject(pid, 'view_queries')) {
        this.savedQueries.set([]);
        return;
      }
    }
    const list = await firstValueFrom(
      this.wpApi.listQueries(pid).pipe(catchError(() => of<SavedQueryDto[]>([]))),
    );
    this.savedQueries.set(list);
  }

  async applyQueryById(queryId: number): Promise<void> {
    const pid = this.projectId();
    if (!this.auth.isAdmin() && pid !== null) {
      await this.projectCtx.ensurePermissionsLoaded([pid]);
      if (!this.projectCtx.hasPermissionForProject(pid, 'view_queries')) {
        await this.loadWorkPackages();
        return;
      }
    }
    let q = this.savedQueries().find((x) => x.id === queryId);
    if (!q) {
      q = await firstValueFrom(this.wpApi.getQuery(queryId).pipe(catchError(() => of(undefined))));
    }
    if (q) {
      this.applyQuery(q);
    }
    await this.loadWorkPackages();
  }

  applyQuery(q: SavedQueryDto): void {
    this.activeQueryId.set(q.id);
    this.filters.set(Array.isArray(q.filters) ? (q.filters as WpFilterSpec[]) : []);
    this.sortBy.set(
      Array.isArray(q.sort_by) && q.sort_by.length > 0 ? (q.sort_by as WpSortTuple[]) : [['id', 'desc']],
    );
    this.groupBy.set(q.group_by ?? null);
    this.showHierarchies.set(q.show_hierarchies);
    this.showSums.set(q.display_sums);
    this.includeSubprojects.set(q.include_subprojects);
  }

  resetQuery(): void {
    this.activeQueryId.set(null);
    this.quickSearch.set('');
    this.filters.set([]);
    this.sortBy.set([['id', 'desc']]);
    this.groupBy.set(null);
    this.showHierarchies.set(true);
    this.showSums.set(false);
  }

  async loadWorkPackages(appendCursor?: string): Promise<void> {
    this.loadingList.set(true);
    try {
      const effFilters = this.effectiveFilters();
      const res = await firstValueFrom(
        this.wpApi.list({
          project_id: this.projectId() ?? undefined,
          include_subprojects: this.includeSubprojects(),
          filters: effFilters.length > 0 ? JSON.stringify(effFilters) : undefined,
          sort_by: JSON.stringify(this.sortBy()),
          group_by: this.groupBy() ?? undefined,
          show_hierarchies: this.showHierarchies(),
          show_sums: this.showSums(),
          cursor: appendCursor,
          limit: this.limit(),
        }),
      );
      if (!this.auth.isAdmin()) {
        const pids = res.items.map((wp) => wp.project_id);
        const scopedPid = this.projectId();
        if (scopedPid !== null) {
          pids.push(scopedPid);
        }
        await this.projectCtx.ensurePermissionsLoaded(pids);
      }
      if (appendCursor) {
        this.items.update((curr) => [...curr, ...res.items]);
      } else {
        this.items.set(res.items);
      }
      this.total.set(res.total);
      this.hasMore.set(res.has_more);
      this.nextCursor.set(res.next_cursor);
      this.sums.set(res.sums ?? null);
      this.groupSums.set(res.group_sums ?? []);
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail: extractApiErrorMessage(err),
      });
    } finally {
      this.loadingList.set(false);
    }
  }

  toggleCollapse(wpId: number): void {
    this.collapsedParentIds.update((curr) => {
      const next = new Set(curr);
      if (next.has(wpId)) {
        next.delete(wpId);
      } else {
        next.add(wpId);
      }
      return next;
    });
  }

  async loadDetail(wpId: number): Promise<void> {
    this.selectedWpId.set(wpId);
    this.detailLoading.set(true);
    this.detailNotFound.set(false);
    this.approvalLockInitiated.set(false);
    try {
      const [det, apprs] = await Promise.all([
        firstValueFrom(this.wpApi.getDetail(wpId)),
        firstValueFrom(this.wpApi.listApprovals(wpId).pipe(catchError(() => of<ApprovalRequestDetailDto[]>([])))),
      ]);
      this.detail.set(det);
      this.latestKnownLocks.set(wpId, det.lock_version);
      this.items.update((curr) =>
        curr.map((item) => (item.id === wpId ? { ...item, ...det } : item)),
      );
      this.approvals.set(apprs);
      this.availableCustomActions.set(det.available_custom_actions ?? []);
      if (det.project_id !== this.projectId()) {
        await this.loadProjectLookups(det.project_id);
        await this.projectCtx.loadProject(det.project_identifier);
      }
    } catch {
      this.detail.set(null);
      this.approvals.set([]);
      this.availableCustomActions.set([]);
      this.detailNotFound.set(true);
    } finally {
      this.detailLoading.set(false);
    }
  }

  clearDetail(): void {
    this.selectedWpId.set(null);
    this.detail.set(null);
    this.approvals.set([]);
    this.availableCustomActions.set([]);
    this.detailNotFound.set(false);
    this.approvalLockInitiated.set(false);
  }

  toggleRowSelection(wpId: number): void {
    this.selectedWpIds.update((curr) => {
      const next = new Set(curr);
      if (next.has(wpId)) {
        next.delete(wpId);
      } else {
        next.add(wpId);
      }
      return next;
    });
  }

  toggleSelectAllVisible(checked: boolean): void {
    if (!checked) {
      this.selectedWpIds.set(new Set());
      return;
    }
    const next = new Set<number>(this.items().map((wp) => wp.id));
    this.selectedWpIds.set(next);
  }

  clearSelection(): void {
    this.selectedWpIds.set(new Set());
  }

  async executeCustomAction(wpId: number, actionId: number): Promise<boolean> {
    this.executingCustomActionId.set(actionId);
    try {
      const lockVersion = this.getKnownLockVersion(wpId);
      const res = await firstValueFrom(
        this.wpApi.executeCustomAction(wpId, actionId, {
          lock_version: lockVersion,
        }),
      );
      this.latestKnownLocks.set(wpId, res.lock_version);
      this.items.update((curr) => curr.map((item) => (item.id === wpId ? { ...item, ...res } : item)));
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
      });
      await this.loadDetail(wpId);
      return true;
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail: extractApiErrorMessage(err),
      });
      return false;
    } finally {
      this.executingCustomActionId.set(null);
    }
  }

  async executeBulk(payload: BulkWorkPackagesRequest): Promise<BulkWorkPackagesResponse | null> {
    this.bulkMutating.set(true);
    this.bulkError.set(null);
    try {
      const res = await firstValueFrom(this.wpApi.bulkWorkPackages(payload));
      const failedItems = (res.results ?? []).filter((r) => !r.ok);
      const explicitFailed = res.failed_count ?? failedItems.length;
      const expectedCount = payload.work_package_ids.length;
      const succeededCount =
        payload.action === 'delete' ? res.deleted_count : res.updated_count;
      const inferredFailed =
        explicitFailed > 0
          ? explicitFailed
          : Math.max(0, expectedCount - succeededCount);

      if (inferredFailed > 0) {
        const reasons = failedItems
          .map((item) => `#${item.work_package_id}: ${item.error ?? item.code ?? 'Failed'}`)
          .join('; ');
        const summary = this.transloco.translate('WP.BULK_PARTIAL_FAILURE', {
          count: inferredFailed,
        });
        const detail = reasons || summary;
        this.bulkError.set(detail);
        this.messageService.add({
          severity: 'warn',
          summary,
          detail,
        });
        await this.loadWorkPackages();
        return null;
      }

      this.clearSelection();
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
      });
      await this.loadWorkPackages();
      const selId = this.selectedWpId();
      if (selId !== null) {
        if (payload.action === 'delete' && payload.work_package_ids.includes(selId)) {
          this.clearDetail();
        } else if (payload.work_package_ids.includes(selId)) {
          await this.loadDetail(selId);
        }
      }
      return res;
    } catch (err) {
      const detail = extractApiErrorMessage(err);
      this.bulkError.set(detail);
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail,
      });
      return null;
    } finally {
      this.bulkMutating.set(false);
    }
  }

  async patchWorkPackage(wpId: number, patch: UpdateWorkPackageRequest): Promise<WorkPackageMutationResponse | null> {
    const prevQueue = this.wpPatchQueues.get(wpId);
    const initialKnownLock = this.getKnownLockVersion(wpId);

    const resultPromise = !prevQueue
      ? this.executePatchWorkPackage(wpId, patch)
      : (async (): Promise<WorkPackageMutationResponse | null> => {
          await prevQueue.catch(() => undefined);
          const currentKnownLock = this.getKnownLockVersion(wpId);
          let effectivePatch: UpdateWorkPackageRequest = { ...patch };
          if (
            currentKnownLock !== undefined &&
            (effectivePatch.lock_version === undefined || currentKnownLock !== initialKnownLock)
          ) {
            effectivePatch = { ...effectivePatch, lock_version: currentKnownLock };
          }
          return this.executePatchWorkPackage(wpId, effectivePatch);
        })();

    const queueMarker = resultPromise.then(() => undefined, () => undefined);
    this.wpPatchQueues.set(wpId, queueMarker);
    try {
      return await resultPromise;
    } finally {
      if (this.wpPatchQueues.get(wpId) === queueMarker) {
        this.wpPatchQueues.delete(wpId);
      }
    }
  }

  private getKnownLockVersion(wpId: number): number | undefined {
    const det = this.detail();
    if (det && det.id === wpId) {
      return det.lock_version;
    }
    const itemLock = this.items().find((item) => item.id === wpId)?.lock_version;
    if (itemLock !== undefined) {
      return itemLock;
    }
    return this.latestKnownLocks.get(wpId);
  }

  private async executePatchWorkPackage(
    wpId: number,
    patch: UpdateWorkPackageRequest,
  ): Promise<WorkPackageMutationResponse | null> {
    try {
      const res = await firstValueFrom(this.wpApi.update(wpId, patch));
      this.latestKnownLocks.set(wpId, res.lock_version);
      this.items.update((curr) => curr.map((item) => (item.id === wpId ? { ...item, ...res } : item)));
      this.detail.update((det) =>
        det && det.id === wpId
          ? { ...det, ...res, pending_approval: res.pending_approval ?? det.pending_approval }
          : det,
      );
      if (res.approval_locked_initiated) {
        this.approvalLockInitiated.set(true);
        this.messageService.add({
          severity: 'warn',
          summary: this.transloco.translate('APPROVALS.GATE'),
          detail: this.transloco.translate('APPROVALS.LOCKED_STATUS_HINT'),
        });
        void this.notifications.refreshPendingApprovals();
      } else {
        this.messageService.add({
          severity: 'success',
          summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
        });
      }
      if (this.selectedWpId() === wpId) {
        await this.loadDetail(wpId);
      }
      if (this.showSums()) {
        void this.loadWorkPackages();
      }
      return res;
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail: extractApiErrorMessage(err),
      });
      if (this.selectedWpId() === wpId) {
        await this.loadDetail(wpId);
      } else {
        this.items.update((curr) => curr.map((item) => (item.id === wpId ? { ...item } : item)));
      }
      return null;
    }
  }

  private resolveGroupBucket(wp: WorkPackageDto, groupBy: string): { key: string | null; label: string } {
    const none = this.transloco.translate('WP.NO_GROUP');
    switch (groupBy) {
      case 'status':
      case 'status_id':
        return { key: String(wp.status_id), label: wp.status_name };
      case 'type':
      case 'type_id':
        return { key: String(wp.type_id), label: wp.type_name };
      case 'priority':
      case 'priority_id':
        return {
          key: wp.priority_id != null ? String(wp.priority_id) : null,
          label: wp.priority_name ?? none,
        };
      case 'assigned_to':
      case 'assigned_to_id':
        return {
          key: wp.assigned_to_id != null ? String(wp.assigned_to_id) : null,
          label: wp.assigned_to_name || wp.assigned_to_login || none,
        };
      case 'author':
      case 'author_id':
        return { key: String(wp.author_id), label: wp.author_name || wp.author_login };
      case 'version':
      case 'version_id':
        return {
          key: wp.version_id != null ? String(wp.version_id) : null,
          label: wp.version_name ?? none,
        };
      case 'category':
      case 'category_id':
        return {
          key: wp.category_id != null ? String(wp.category_id) : null,
          label: wp.category_name ?? none,
        };
      case 'project':
      case 'project_id':
        return { key: String(wp.project_id), label: wp.project_name };
      default:
        return { key: null, label: none };
    }
  }
}
