import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnDestroy, OnInit, signal } from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { TagModule } from '@openng/optimus-ui/tag';
import { catchError, firstValueFrom, of, Subscription } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import { ProjectMembershipDto } from '../../core/models/project.models';
import {
  DashboardWidgetDto,
  EnabledModule,
  ProjectDto,
  WorkPackageDto,
  WorkPackageListResponse,
} from '../../core/models/shell.models';
import { TimeCostReportResponseDto } from '../../core/models/time-costs.models';
import { WikiPageDetailDto } from '../../core/models/wiki.models';
import { ApiClientService } from '../../core/services/api-client.service';
import { NotificationService } from '../../core/services/notification.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import {
  DashboardGridComponent,
  DashboardGridSaveEvent,
} from '../../shared/components/dashboard-grid/dashboard-grid.component';
import { PROJECT_OVERVIEW_WIDGET_CATALOG } from '../../shared/components/dashboard-grid/dashboard-grid.models';
import { GfmMarkdownComponent } from '../../shared/components/gfm-markdown.component';
import { NotFoundComponent } from '../errors/not-found.component';
import { TimeCostsApiService } from '../time-costs/services/time-costs-api.service';
import { WikiApiService } from '../wiki/services/wiki-api.service';
import { ProjectApiService } from './services/project-api.service';

const MODULE_ROUTE_META: Record<EnabledModule, { labelKey: string; segment: string; icon: string }> = {
  work_package_tracking: { labelKey: 'NAV.WORK_PACKAGES', segment: 'work-packages', icon: 'pi pi-list-check' },
  gantt: { labelKey: 'NAV.GANTT', segment: 'gantt', icon: 'pi pi-sliders-h' },
  boards: { labelKey: 'NAV.BOARDS', segment: 'boards', icon: 'pi pi-th-large' },
  backlogs: { labelKey: 'NAV.BACKLOGS', segment: 'backlogs', icon: 'pi pi-align-justify' },
  calendar: { labelKey: 'NAV.CALENDAR', segment: 'calendar', icon: 'pi pi-calendar' },
  team_planner: { labelKey: 'NAV.TEAM_PLANNER', segment: 'team-planner', icon: 'pi pi-users' },
  wiki: { labelKey: 'NAV.WIKI', segment: 'wiki', icon: 'pi pi-book' },
  time_and_costs: { labelKey: 'NAV.TIME_COSTS', segment: 'time-costs', icon: 'pi pi-clock' },
};

const DEFAULT_OVERVIEW_WIDGETS: DashboardWidgetDto[] = [
  {
    id: 'project_description',
    identifier: 'project_description',
    title: 'Project Description',
    start_row: 1,
    end_row: 2,
    start_column: 1,
    end_column: 3,
    options: {},
  },
  {
    id: 'project_status',
    identifier: 'project_status',
    title: 'Project Status',
    start_row: 1,
    end_row: 2,
    start_column: 3,
    end_column: 5,
    options: {},
  },
  {
    id: 'work_packages_overview',
    identifier: 'work_packages_overview',
    title: 'Work Packages Overview',
    start_row: 2,
    end_row: 4,
    start_column: 1,
    end_column: 5,
    options: {},
  },
];

@Component({
  selector: 'oh-project-overview',
  standalone: true,
  imports: [
    CommonModule,
    RouterLink,
    TranslocoPipe,
    TagModule,
    NotFoundComponent,
    DashboardGridComponent,
    GfmMarkdownComponent,
  ],
  template: `
    @if (notFound()) {
      <oh-not-found />
    } @else if (loading()) {
      <div class="rounded-lg border border-slate-200 bg-white p-6 text-sm text-slate-500">
        {{ 'COMMON.LOADING' | transloco }}
      </div>
    } @else if (project()) {
      <div class="space-y-6">
        <div class="flex flex-wrap items-start justify-between gap-4 rounded-lg border border-slate-200 bg-white p-5">
          <div>
            <div class="flex flex-wrap items-center gap-2">
              <h1 class="text-2xl font-bold text-slate-900">{{ project()!.name }}</h1>
              <span class="rounded bg-slate-100 px-2 py-0.5 font-mono text-xs text-slate-600">
                {{ project()!.identifier }}
              </span>
              @if (project()!.status_code) {
                <p-tag
                  [value]="'PROJECTS.STATUS_' + project()!.status_code!.toUpperCase() | transloco"
                  [severity]="statusSeverity(project()!.status_code)"
                />
              }
              <p-tag
                [value]="project()!.active ? ('COMMON.ACTIVE' | transloco) : ('COMMON.INACTIVE' | transloco)"
                [severity]="project()!.active ? 'success' : 'secondary'"
              />
            </div>
            @if (project()!.status_explanation) {
              <p class="mt-2 text-sm text-slate-600">{{ project()!.status_explanation }}</p>
            }
          </div>

          <div class="flex flex-wrap items-center gap-2">
            @if (project()!.enabled_modules.includes('work_package_tracking')) {
              <a
                [routerLink]="['/projects', project()!.identifier, 'work-packages']"
                class="inline-flex items-center gap-1.5 rounded bg-[#1A67A3] px-3 py-1.5 text-sm font-medium text-white no-underline hover:bg-[#155689]"
              >
                <i class="pi pi-list-check text-xs" aria-hidden="true"></i>
                <span>{{ 'NAV.WORK_PACKAGES' | transloco }}</span>
              </a>
            }
            @if (canOpenSettings()) {
              <a
                [routerLink]="['/projects', project()!.identifier, 'settings', 'general']"
                class="inline-flex items-center gap-1.5 rounded border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-700 no-underline hover:bg-slate-50"
              >
                <i class="pi pi-cog text-xs" aria-hidden="true"></i>
                <span>{{ 'NAV.PROJECT_SETTINGS' | transloco }}</span>
              </a>
            }
          </div>
        </div>

        <oh-dashboard-grid
          [widgets]="widgets()"
          [catalog]="widgetCatalog"
          [columnCount]="columnCount()"
          [canEdit]="canEditOverview()"
          (gridChange)="saveGrid($event)"
          (resetRequested)="resetGrid()"
        >
          <ng-template #widgetBody let-w>
            @if (w.identifier === 'project_description') {
              <h2 class="mb-2 text-base font-semibold text-slate-800">
                {{ 'COMMON.DESCRIPTION' | transloco }}
              </h2>
              <p class="text-sm text-slate-600 whitespace-pre-line">
                {{ project()!.description || ('PROJECTS.NO_DESCRIPTION' | transloco) }}
              </p>
              @if (subprojects().length > 0) {
                <div class="mt-4 border-t border-slate-100 pt-3">
                  <h3 class="mb-2 text-xs font-semibold uppercase tracking-wider text-slate-500">
                    {{ 'PROJECTS.SUBPROJECTS' | transloco }}
                  </h3>
                  <div class="flex flex-wrap gap-2">
                    @for (sub of subprojects(); track sub.id) {
                      <a
                        [routerLink]="['/projects', sub.identifier, 'overview']"
                        class="rounded border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-[#1A67A3] no-underline hover:bg-sky-50"
                      >
                        {{ sub.name }}
                      </a>
                    }
                  </div>
                </div>
              }
            } @else if (w.identifier === 'project_status') {
              <h2 class="mb-2 text-base font-semibold text-slate-800">
                {{ 'PROJECTS.STATUS_CODE' | transloco }}
              </h2>
              <div class="space-y-2 text-sm text-slate-600">
                <div>
                  <span class="font-medium text-slate-700">{{ 'PROJECTS.PUBLIC' | transloco }}:</span>
                  {{ project()!.public ? ('COMMON.YES' | transloco) : ('COMMON.NO' | transloco) }}
                </div>
                <div>
                  <span class="font-medium text-slate-700">{{ 'PROJECTS.ENABLED_MODULES' | transloco }}:</span>
                  <div class="mt-2 flex flex-wrap gap-1.5">
                    @for (m of enabledModuleLinks(); track m.segment) {
                      <a
                        [routerLink]="['/projects', project()!.identifier, m.segment]"
                        class="inline-flex items-center gap-1 rounded bg-slate-100 px-2 py-1 text-xs text-slate-700 no-underline hover:bg-sky-50 hover:text-[#1A67A3]"
                      >
                        <i [class]="m.icon + ' text-[11px]'" aria-hidden="true"></i>
                        <span>{{ m.labelKey | transloco }}</span>
                      </a>
                    }
                  </div>
                </div>
              </div>
            } @else if (w.identifier === 'work_packages_overview') {
              <h2 class="mb-3 text-base font-semibold text-slate-800">
                {{ 'PROJECTS.WORK_PACKAGES_SUMMARY' | transloco }}
              </h2>
              <div class="grid grid-cols-2 gap-3">
                <div class="rounded border border-sky-100 bg-sky-50 p-3">
                  <div class="text-xs text-sky-700">{{ 'PROJECTS.OPEN_WP_COUNT' | transloco }}</div>
                  <div class="mt-1 text-2xl font-bold text-sky-900">{{ openWpCount() }}</div>
                </div>
                <div class="rounded border border-slate-200 bg-slate-50 p-3">
                  <div class="text-xs text-slate-600">{{ 'PROJECTS.CLOSED_WP_COUNT' | transloco }}</div>
                  <div class="mt-1 text-2xl font-bold text-slate-800">{{ closedWpCount() }}</div>
                </div>
              </div>
            } @else if (w.identifier === 'subprojects') {
              <h2 class="mb-2 text-base font-semibold text-slate-800">{{ 'PROJECTS.SUBPROJECTS' | transloco }}</h2>
              @if (subprojects().length === 0) {
                <p class="text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
              } @else {
                <div class="space-y-1.5">
                  @for (sub of subprojects(); track sub.id) {
                    <a
                      [routerLink]="['/projects', sub.identifier, 'overview']"
                      class="block rounded border border-slate-200 px-3 py-2 text-xs font-medium text-[#1A67A3] no-underline hover:bg-sky-50"
                    >
                      {{ sub.name }}
                    </a>
                  }
                </div>
              }
            } @else if (w.identifier === 'project_members' || w.identifier === 'members') {
              <h2 class="mb-2 text-base font-semibold text-slate-800">{{ 'PROJECTS.TAB_MEMBERS' | transloco }}</h2>
              <p class="mb-2 text-xs text-slate-500">{{ memberships().length }} {{ 'PROJECTS.MEMBERS_COUNT' | transloco }}</p>
              <div class="space-y-1">
                @for (m of memberships().slice(0, 6); track m.id) {
                  <div class="flex items-center justify-between text-xs text-slate-700">
                    <span>{{ m.user_name || m.user_login || m.group_name }}</span>
                    <span class="text-slate-400">{{ m.roles.map(r => r.role_name).join(', ') }}</span>
                  </div>
                }
              </div>
            } @else if (w.identifier === 'time_costs_summary') {
              <div class="mb-2 flex items-center justify-between">
                <h2 class="text-base font-semibold text-slate-800">{{ 'DASHBOARD.WIDGET_TIME_COSTS' | transloco }}</h2>
                <a [routerLink]="['/projects', project()!.identifier, 'time-costs']" class="text-xs font-medium text-[#1A67A3] hover:underline">
                  {{ 'NAV.TIME_COSTS' | transloco }}
                </a>
              </div>
              @if (!project()!.enabled_modules.includes('time_and_costs')) {
                <p class="text-xs text-slate-500">{{ 'PROJECTS.MODULE_DISABLED_NOTICE' | transloco }}</p>
              } @else if (timeCostsSummary(); as rep) {
                <div class="grid grid-cols-2 gap-2 text-xs">
                  <div class="rounded bg-slate-50 p-2">
                    <div class="text-slate-500">{{ 'TIME_COSTS.TOTAL_HOURS' | transloco }}</div>
                    <div class="text-lg font-bold text-slate-900">{{ rep.totals.total_hours | number: '1.2-2' }} h</div>
                  </div>
                  <div class="rounded bg-sky-50 p-2">
                    <div class="text-sky-700">{{ 'TIME_COSTS.GRAND_TOTAL' | transloco }}</div>
                    <div class="text-lg font-bold text-sky-900">
                      {{ rep.totals.total_cost !== null ? (rep.totals.total_cost | number: '1.2-2') : '—' }}
                    </div>
                  </div>
                </div>
              } @else {
                <p class="text-xs text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
              }
            } @else if (w.identifier === 'wiki_page') {
              <div class="mb-2 flex items-center justify-between">
                <h2 class="text-base font-semibold text-slate-800">{{ wikiWidgetPageFor(w)?.title || ('NAV.WIKI' | transloco) }}</h2>
                <a
                  [routerLink]="wikiWidgetPageFor(w) ? ['/projects', project()!.identifier, 'wiki', wikiWidgetPageFor(w)!.slug] : ['/projects', project()!.identifier, 'wiki']"
                  class="text-xs font-medium text-[#1A67A3] hover:underline"
                >
                  {{ 'NAV.WIKI' | transloco }}
                </a>
              </div>
              @if (wikiWidgetPageFor(w); as wp) {
                <oh-gfm-markdown [markdown]="wp.content" [projectIdentifier]="project()!.identifier" [wpRefs]="wp.work_package_refs" />
              } @else {
                <p class="text-xs text-slate-500">{{ 'WIKI.NO_PAGES' | transloco }}</p>
              }
            } @else if (w.identifier === 'pending_my_approval') {
              <h2 class="mb-2 text-base font-semibold text-slate-800">{{ 'MY_PAGE.PENDING_APPROVALS' | transloco }}</h2>
              <p class="text-xs text-slate-600">{{ projectPendingApprovals().length }}</p>
            } @else if (w.identifier === 'my_work_packages') {
              <h2 class="mb-2 text-base font-semibold text-slate-800">{{ 'MY_PAGE.MY_WORK_PACKAGES' | transloco }}</h2>
              @for (wp of myProjectWps().slice(0, 5); track wp.id) {
                <div class="text-xs text-slate-700">#{{ wp.id }} {{ wp.subject }}</div>
              }
            } @else if (w.identifier === 'custom_text') {
              <h2 class="mb-2 text-base font-semibold text-slate-800">{{ w.title || ('DASHBOARD.WIDGET_CUSTOM_TEXT' | transloco) }}</h2>
              <oh-gfm-markdown [markdown]="customTextMarkdown(w)" [projectIdentifier]="project()!.identifier" />
            } @else {
              <h2 class="mb-2 text-base font-semibold text-slate-800">{{ w.title || w.identifier }}</h2>
            }
          </ng-template>
        </oh-dashboard-grid>
      </div>
    }
  `,
})
export class ProjectOverviewComponent implements OnInit, OnDestroy {
  private readonly route = inject(ActivatedRoute);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly projectApi = inject(ProjectApiService);
  private readonly tcApi = inject(TimeCostsApiService);
  private readonly wikiApi = inject(WikiApiService);
  private readonly notifications = inject(NotificationService);
  private readonly api = inject(ApiClientService);
  private readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);

  readonly widgetCatalog = PROJECT_OVERVIEW_WIDGET_CATALOG;
  readonly project = signal<ProjectDto | null>(null);
  readonly loading = signal(true);
  readonly notFound = signal(false);
  readonly openWpCount = signal(0);
  readonly closedWpCount = signal(0);
  readonly widgets = signal<DashboardWidgetDto[]>(DEFAULT_OVERVIEW_WIDGETS);
  readonly columnCount = signal(4);

  readonly memberships = signal<ProjectMembershipDto[]>([]);
  readonly timeCostsSummary = signal<TimeCostReportResponseDto | null>(null);
  readonly wikiWidgetPages = signal<Record<string, WikiPageDetailDto | null>>({});
  readonly myProjectWps = signal<WorkPackageDto[]>([]);

  readonly canOpenSettings = computed(() => {
    const pid = this.project()?.id;
    return this.auth.isAdmin() || this.projectCtx.hasAnySettingsPermission(pid);
  });

  readonly canEditOverview = computed(() => {
    const pid = this.project()?.id;
    return this.auth.isAdmin() || this.projectCtx.hasPermissionForProject(pid, 'edit_project');
  });

  readonly subprojects = computed(() => {
    const pid = this.project()?.id;
    if (!pid) {
      return [];
    }
    return this.projectCtx.projects().filter((p) => p.parent_id === pid);
  });

  readonly projectPendingApprovals = computed(() => {
    const pid = this.project()?.id;
    return this.notifications.pendingApprovals().filter((a) => a.project_id === pid);
  });

  readonly enabledModuleLinks = computed(() => {
    const mods = this.project()?.enabled_modules ?? [];
    return mods.map((m) => MODULE_ROUTE_META[m]).filter((v): v is NonNullable<typeof v> => !!v);
  });

  private routeSub?: Subscription;

  ngOnInit(): void {
    this.routeSub = this.route.paramMap.subscribe((pm) => {
      const ident = pm.get('identifier');
      if (ident) {
        void this.load(ident);
      }
    });
  }

  ngOnDestroy(): void {
    this.routeSub?.unsubscribe();
  }

  wikiWidgetPageFor(w: DashboardWidgetDto): WikiPageDetailDto | null {
    return this.wikiWidgetPages()[w.id] ?? null;
  }

  wikiWidgetSlug(w: DashboardWidgetDto): string {
    const opts = (w.options ?? {}) as Record<string, unknown>;
    return typeof opts['slug'] === 'string' ? opts['slug'].trim() : '';
  }

  customTextMarkdown(w: DashboardWidgetDto): string {
    const opts = (w.options ?? {}) as Record<string, unknown>;
    return String(opts['markdown'] ?? '');
  }

  statusSeverity(code: string | null): 'success' | 'warn' | 'danger' | 'secondary' | 'info' {
    switch (code) {
      case 'on_track':
      case 'finished':
        return 'success';
      case 'at_risk':
        return 'warn';
      case 'off_track':
        return 'danger';
      case 'not_started':
        return 'info';
      default:
        return 'secondary';
    }
  }

  async saveGrid(event: DashboardGridSaveEvent): Promise<void> {
    const proj = this.project();
    if (!proj) {
      return;
    }
    const prev = this.widgets();
    this.widgets.set(event.widgets);
    this.columnCount.set(event.column_count);
    try {
      const saved = await firstValueFrom(
        this.projectApi.updateOverviewDashboard(proj.id, {
          name: 'Overview',
          row_count: event.row_count,
          column_count: event.column_count,
          widgets: event.widgets,
        }),
      );
      if (Array.isArray(saved.widgets)) {
        const list = saved.widgets as DashboardWidgetDto[];
        this.widgets.set(list);
        void this.loadWidgetData(proj, list);
      }
    } catch (err) {
      this.widgets.set(prev);
      this.messageService.add({ severity: 'error', summary: extractApiErrorMessage(err) });
    }
  }

  async resetGrid(): Promise<void> {
    await this.saveGrid({
      widgets: DEFAULT_OVERVIEW_WIDGETS,
      row_count: 6,
      column_count: 4,
    });
  }

  private async loadWidgetData(proj: ProjectDto, widgets: DashboardWidgetDto[]): Promise<void> {
    const idents = new Set(widgets.map((w) => w.identifier));
    const tasks: Promise<void>[] = [];

    if (idents.has('project_members') || idents.has('members')) {
      tasks.push(
        firstValueFrom(this.projectApi.listMemberships(proj.id).pipe(catchError(() => of([]))))
          .then((m) => this.memberships.set(m)),
      );
    }

    if (idents.has('time_costs_summary') && proj.enabled_modules.includes('time_and_costs')) {
      tasks.push(
        firstValueFrom(this.tcApi.getReport({ project_id: proj.id }).pipe(catchError(() => of(null))))
          .then((r) => this.timeCostsSummary.set(r)),
      );
    }

    const wikiWidgets = widgets.filter((w) => w.identifier === 'wiki_page');
    if (wikiWidgets.length > 0 && proj.enabled_modules.includes('wiki')) {
      tasks.push(
        firstValueFrom(this.wikiApi.listPages(proj.id).pipe(catchError(() => of([])))).then(
          async (pages) => {
            if (pages.length === 0) {
              const emptyMap: Record<string, WikiPageDetailDto | null> = {};
              for (const ww of wikiWidgets) {
                emptyMap[ww.id] = null;
              }
              this.wikiWidgetPages.set(emptyMap);
              return;
            }
            const pageSlugs = new Set(pages.map((p) => p.slug));
            const fallbackSlug = pages[0].slug;
            const bySlug = new Map<string, Promise<WikiPageDetailDto | null>>();
            const resolvedEntries = await Promise.all(
              wikiWidgets.map(async (ww) => {
                const configured = this.wikiWidgetSlug(ww);
                const targetSlug =
                  configured && pageSlugs.has(configured)
                    ? configured
                    : !configured || configured === 'wiki'
                      ? fallbackSlug
                      : null;
                if (!targetSlug) {
                  return [ww.id, null] as const;
                }
                let reqPromise = bySlug.get(targetSlug);
                if (!reqPromise) {
                  reqPromise = firstValueFrom(
                    this.wikiApi
                      .getPageBySlug(proj.identifier, targetSlug)
                      .pipe(catchError(() => of(null))),
                  );
                  bySlug.set(targetSlug, reqPromise);
                }
                const detail = await reqPromise;
                return [ww.id, detail] as const;
              }),
            );
            const nextMap: Record<string, WikiPageDetailDto | null> = {};
            for (const [id, detail] of resolvedEntries) {
              nextMap[id] = detail;
            }
            this.wikiWidgetPages.set(nextMap);
          },
        ),
      );
    } else {
      this.wikiWidgetPages.set({});
    }

    if (idents.has('my_work_packages')) {
      tasks.push(
        firstValueFrom(
          this.api
            .get<WorkPackageListResponse>('/work-packages', {
              project_id: proj.id,
              filters: JSON.stringify([{ field: 'assigned_to_id', operator: '=', values: ['me'] }]),
              limit: 10,
            })
            .pipe(catchError(() => of<WorkPackageListResponse>({ items: [], total: 0, has_more: false, next_cursor: null }))),
        ).then((r) => this.myProjectWps.set(r.items)),
      );
    }

    await Promise.all(tasks);
  }

  private async load(identifier: string): Promise<void> {
    this.loading.set(true);
    this.notFound.set(false);
    this.widgets.set(DEFAULT_OVERVIEW_WIDGETS);
    this.columnCount.set(4);
    this.memberships.set([]);
    this.timeCostsSummary.set(null);
    this.wikiWidgetPages.set({});
    this.myProjectWps.set([]);
    try {
      const proj = await this.projectCtx.loadProject(identifier, true);
      if (!proj) {
        this.project.set(null);
        this.notFound.set(true);
        return;
      }
      this.project.set(proj);

      const [dash, openRes, closedRes] = await Promise.all([
        firstValueFrom(this.projectApi.getOverviewDashboard(proj.id).pipe(catchError(() => of(null)))),
        proj.enabled_modules.includes('work_package_tracking')
          ? firstValueFrom(
              this.api
                .get<WorkPackageListResponse>('/work-packages', {
                  project_id: proj.id,
                  filters: JSON.stringify([{ field: 'status', operator: 'o', values: [] }]),
                  limit: 1,
                })
                .pipe(catchError(() => of(null))),
            )
          : Promise.resolve(null),
        proj.enabled_modules.includes('work_package_tracking')
          ? firstValueFrom(
              this.api
                .get<WorkPackageListResponse>('/work-packages', {
                  project_id: proj.id,
                  filters: JSON.stringify([{ field: 'status', operator: 'c', values: [] }]),
                  limit: 1,
                })
                .pipe(catchError(() => of(null))),
            )
          : Promise.resolve(null),
      ]);

      if (dash && Array.isArray(dash.widgets)) {
        const list = dash.widgets as DashboardWidgetDto[];
        this.widgets.set(list);
        this.columnCount.set(dash.column_count || 4);
        void this.loadWidgetData(proj, list);
      } else {
        void this.loadWidgetData(proj, this.widgets());
      }
      this.openWpCount.set(openRes?.total ?? 0);
      this.closedWpCount.set(closedRes?.total ?? 0);
    } finally {
      this.loading.set(false);
    }
  }
}
