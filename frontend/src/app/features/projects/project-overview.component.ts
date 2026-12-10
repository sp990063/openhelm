import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnDestroy, OnInit, signal } from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { TagModule } from 'primeng/tag';
import { catchError, firstValueFrom, of, Subscription } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { DashboardWidgetDto, EnabledModule, ProjectDto, WorkPackageListResponse } from '../../core/models/shell.models';
import { ApiClientService } from '../../core/services/api-client.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { NotFoundComponent } from '../errors/not-found.component';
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

@Component({
  selector: 'oh-project-overview',
  standalone: true,
  imports: [CommonModule, RouterLink, TranslocoPipe, TagModule, NotFoundComponent],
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

        <div class="grid grid-cols-1 gap-5 lg:grid-cols-2">
          @for (w of widgets(); track w.id) {
            <section
              [attr.data-widget-identifier]="w.identifier"
              class="rounded-lg border border-slate-200 bg-white p-5 shadow-xs"
            >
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
              } @else {
                <h2 class="mb-2 text-base font-semibold text-slate-800">{{ w.title || w.identifier }}</h2>
              }
            </section>
          }
        </div>
      </div>
    }
  `,
})
export class ProjectOverviewComponent implements OnInit, OnDestroy {
  private readonly route = inject(ActivatedRoute);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly projectApi = inject(ProjectApiService);
  private readonly api = inject(ApiClientService);
  private readonly auth = inject(AuthStore);

  readonly project = signal<ProjectDto | null>(null);
  readonly loading = signal(true);
  readonly notFound = signal(false);
  readonly openWpCount = signal(0);
  readonly closedWpCount = signal(0);
  readonly widgets = signal<DashboardWidgetDto[]>([
    { id: 'project_description', identifier: 'project_description' },
    { id: 'project_status', identifier: 'project_status' },
    { id: 'work_packages_overview', identifier: 'work_packages_overview' },
  ]);

  readonly canOpenSettings = computed(() => {
    const pid = this.project()?.id;
    return this.auth.isAdmin() || this.projectCtx.hasAnySettingsPermission(pid);
  });

  readonly subprojects = computed(() => {
    const pid = this.project()?.id;
    if (!pid) {
      return [];
    }
    return this.projectCtx.projects().filter((p) => p.parent_id === pid);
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

  private async load(identifier: string): Promise<void> {
    this.loading.set(true);
    this.notFound.set(false);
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

      if (dash && Array.isArray(dash.widgets) && dash.widgets.length > 0) {
        this.widgets.set(dash.widgets as DashboardWidgetDto[]);
      }
      this.openWpCount.set(openRes?.total ?? 0);
      this.closedWpCount.set(closedRes?.total ?? 0);
    } finally {
      this.loading.set(false);
    }
  }
}
