import { CommonModule } from '@angular/common';
import {
  Component,
  computed,
  effect,
  ElementRef,
  HostListener,
  inject,
  OnInit,
  signal,
  ViewChild,
} from '@angular/core';
import { NavigationEnd, Router, RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { DrawerModule } from '@openng/optimus-ui/drawer';
import { TagModule } from '@openng/optimus-ui/tag';
import { catchError, filter, firstValueFrom, of } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import {
  EnabledModule,
  NotificationDto,
  ProjectDto,
  WorkPackageDto,
  WorkPackageListResponse,
} from '../../core/models/shell.models';
import { ApiClientService } from '../../core/services/api-client.service';
import { MetadataService } from '../../core/services/metadata.service';
import { NotificationService } from '../../core/services/notification.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { QuickCreateWpService } from '../../core/services/quick-create-wp.service';
import { WorkingDaysService } from '../../core/services/working-days.service';
import { WpCreateDialogComponent } from '../../features/work-packages/components/wp-create-dialog/wp-create-dialog.component';
import { LangToggleComponent } from '../../shared/lang-toggle/lang-toggle.component';

interface SidebarLink {
  labelKey: string;
  route: string;
  icon: string;
  exact?: boolean;
}

interface AdminSidebarGroup {
  titleKey: string;
  items: SidebarLink[];
}

const MODULE_NAV_MAP: Record<EnabledModule, { labelKey: string; path: string; icon: string }> = {
  work_package_tracking: { labelKey: 'NAV.WORK_PACKAGES', path: 'work-packages', icon: 'pi pi-list-check' },
  gantt: { labelKey: 'NAV.GANTT', path: 'gantt', icon: 'pi pi-sliders-h' },
  boards: { labelKey: 'NAV.BOARDS', path: 'boards', icon: 'pi pi-th-large' },
  backlogs: { labelKey: 'NAV.BACKLOGS', path: 'backlogs', icon: 'pi pi-align-justify' },
  calendar: { labelKey: 'NAV.CALENDAR', path: 'calendar', icon: 'pi pi-calendar' },
  team_planner: { labelKey: 'NAV.TEAM_PLANNER', path: 'team-planner', icon: 'pi pi-users' },
  wiki: { labelKey: 'NAV.WIKI', path: 'wiki', icon: 'pi pi-book' },
  time_and_costs: { labelKey: 'NAV.TIME_COSTS', path: 'time-costs', icon: 'pi pi-clock' },
};

@Component({
  selector: 'oh-app-shell',
  standalone: true,
  imports: [
    CommonModule,
    RouterOutlet,
    RouterLink,
    RouterLinkActive,
    TranslocoPipe,
    LangToggleComponent,
    WpCreateDialogComponent,
    ButtonModule,
    DrawerModule,
    TagModule,
  ],
  templateUrl: './app-shell.component.html',
})
export class AppShellComponent implements OnInit {
  readonly auth = inject(AuthStore);
  readonly notifications = inject(NotificationService);
  readonly projectCtx = inject(ProjectContextService);
  readonly quickCreateWp = inject(QuickCreateWpService);
  private readonly workingDays = inject(WorkingDaysService);
  private readonly metadata = inject(MetadataService);
  private readonly api = inject(ApiClientService);
  private readonly router = inject(Router);
  private readonly host = inject(ElementRef<HTMLElement>);

  @ViewChild('searchContainer') searchContainer?: ElementRef<HTMLElement>;

  readonly currentUrl = signal(this.router.url);
  readonly sidebarCollapsed = signal(false);
  readonly mobileSidebarOpen = signal(false);

  readonly projectMenuOpen = signal(false);
  readonly quickAddOpen = signal(false);
  readonly userMenuOpen = signal(false);
  readonly notifDrawerOpen = signal(false);

  readonly projects = this.projectCtx.activeProjects;
  readonly searchQuery = signal('');
  readonly searchResults = signal<WorkPackageDto[]>([]);
  readonly searchDropdownOpen = signal(false);
  readonly searching = signal(false);
  private searchTimer: ReturnType<typeof setTimeout> | null = null;

  readonly isAdminContext = computed(() => this.currentUrl().startsWith('/admin'));

  readonly projectIdentifier = computed(() => {
    const match = /^\/projects\/([^/?#]+)/.exec(this.currentUrl());
    return match ? decodeURIComponent(match[1]) : null;
  });

  readonly currentProject = computed(() => {
    const ident = this.projectIdentifier();
    if (!ident) {
      return null;
    }
    const ctxProj = this.projectCtx.currentProject();
    if (ctxProj && (ctxProj.identifier === ident || String(ctxProj.id) === ident)) {
      return ctxProj;
    }
    return this.projectCtx.projects().find((p) => p.identifier === ident || String(p.id) === ident) ?? null;
  });

  readonly projectNavLinks = computed<SidebarLink[]>(() => {
    const ident = this.projectIdentifier();
    if (!ident) {
      return [];
    }
    const base = `/projects/${encodeURIComponent(ident)}`;
    const links: SidebarLink[] = [
      { labelKey: 'NAV.OVERVIEW', route: `${base}/overview`, icon: 'pi pi-home', exact: true },
    ];
    const proj = this.currentProject();
    const modules: EnabledModule[] = proj?.enabled_modules ?? ['work_package_tracking'];
    for (const mod of modules) {
      const def = MODULE_NAV_MAP[mod];
      if (def) {
        links.push({ labelKey: def.labelKey, route: `${base}/${def.path}`, icon: def.icon });
      }
    }
    if (this.auth.isAdmin() || this.projectCtx.hasAnySettingsPermission(proj?.id)) {
      links.push({ labelKey: 'NAV.PROJECT_SETTINGS', route: `${base}/settings`, icon: 'pi pi-cog' });
    }
    return links;
  });

  readonly globalNavLinks = computed<SidebarLink[]>(() => {
    const items: SidebarLink[] = [
      { labelKey: 'NAV.MY_PAGE', route: '/my/page', icon: 'pi pi-home' },
      { labelKey: 'NAV.PROJECTS', route: '/projects', icon: 'pi pi-folder' },
      { labelKey: 'NAV.WORK_PACKAGES', route: '/work-packages', icon: 'pi pi-list-check' },
      { labelKey: 'NAV.GANTT', route: '/gantt', icon: 'pi pi-sliders-h' },
      { labelKey: 'NAV.BOARDS', route: '/boards', icon: 'pi pi-th-large' },
      { labelKey: 'NAV.CALENDAR', route: '/calendar', icon: 'pi pi-calendar' },
      { labelKey: 'NAV.TEAM_PLANNER', route: '/team-planner', icon: 'pi pi-users' },
      { labelKey: 'NAV.TIME_COSTS', route: '/time-costs', icon: 'pi pi-clock' },
      { labelKey: 'NAV.NOTIFICATIONS', route: '/notifications', icon: 'pi pi-bell' },
    ];
    if (this.auth.isAdmin()) {
      items.push({ labelKey: 'NAV.ADMINISTRATION', route: '/admin/users', icon: 'pi pi-shield' });
    }
    return items;
  });

  readonly adminNavGroups: AdminSidebarGroup[] = [
    {
      titleKey: 'NAV.ADMIN_USERS_PERMISSIONS',
      items: [
        { labelKey: 'NAV.ADMIN_USERS', route: '/admin/users', icon: 'pi pi-user' },
        { labelKey: 'NAV.ADMIN_GROUPS', route: '/admin/groups', icon: 'pi pi-users' },
        { labelKey: 'NAV.ADMIN_ROLES', route: '/admin/roles', icon: 'pi pi-key' },
      ],
    },
    {
      titleKey: 'NAV.ADMIN_ORG_APPROVALS',
      items: [
        { labelKey: 'NAV.ADMIN_ORG_MEMBERSHIPS', route: '/admin/org-memberships', icon: 'pi pi-sitemap' },
        { labelKey: 'NAV.ADMIN_APPROVAL_DELEGATIONS', route: '/admin/approval-delegations', icon: 'pi pi-user-edit' },
      ],
    },
    {
      titleKey: 'NAV.ADMIN_WORK_PACKAGES',
      items: [
        { labelKey: 'NAV.ADMIN_TYPES', route: '/admin/types', icon: 'pi pi-tag' },
        { labelKey: 'NAV.ADMIN_STATUSES', route: '/admin/statuses', icon: 'pi pi-flag' },
        { labelKey: 'NAV.ADMIN_PRIORITIES', route: '/admin/priorities', icon: 'pi pi-bolt' },
        { labelKey: 'NAV.ADMIN_CUSTOM_FIELDS', route: '/admin/custom-fields', icon: 'pi pi-sliders-v' },
        { labelKey: 'NAV.ADMIN_CUSTOM_ACTIONS', route: '/admin/custom-actions', icon: 'pi pi-bolt' },
        { labelKey: 'NAV.ADMIN_WORKFLOWS', route: '/admin/workflows', icon: 'pi pi-directions' },
        { labelKey: 'NAV.ADMIN_WORKING_DAYS', route: '/admin/working-days', icon: 'pi pi-calendar' },
      ],
    },
    {
      titleKey: 'NAV.ADMIN_AUTHENTICATION',
      items: [
        { labelKey: 'NAV.ADMIN_AUTH_PROVIDERS', route: '/admin/auth-providers', icon: 'pi pi-lock' },
      ],
    },
  ];

  constructor() {
    this.router.events
      .pipe(filter((e): e is NavigationEnd => e instanceof NavigationEnd))
      .subscribe((ev) => {
        this.currentUrl.set(ev.urlAfterRedirects);
        this.mobileSidebarOpen.set(false);
        this.closeAllPopovers();
      });

    effect(() => {
      const tok = this.auth.token();
      if (tok && this.auth.isAuthenticated()) {
        void this.notifications.loadInitial();
        this.notifications.connectWs(tok);
        void this.projectCtx.loadProjects();
        void this.metadata.ensureLoaded();
        void this.workingDays.ensureLoaded();
      } else {
        this.notifications.clear();
        this.projectCtx.clear();
        this.metadata.clear();
        this.workingDays.clear();
      }
    });

    effect(() => {
      const ident = this.projectIdentifier();
      if (ident && this.auth.isAuthenticated()) {
        void this.projectCtx.loadProject(ident);
      } else if (!ident) {
        this.projectCtx.clearCurrentProject();
      }
    });
  }

  ngOnInit(): void {
    if (this.auth.isAuthenticated()) {
      void this.projectCtx.loadProjects();
    }
  }

  async loadProjects(): Promise<void> {
    await this.projectCtx.loadProjects();
  }

  projectDepth(p: ProjectDto): number {
    if (!p.path) {
      return 0;
    }
    return Math.max(0, p.path.split('.').length - 1);
  }

  toggleSidebar(): void {
    if (window.innerWidth < 768) {
      this.mobileSidebarOpen.update((v) => !v);
    } else {
      this.sidebarCollapsed.update((v) => !v);
    }
  }

  toggleProjectMenu(): void {
    const next = !this.projectMenuOpen();
    this.closeAllPopovers();
    this.projectMenuOpen.set(next);
    if (next && this.projectCtx.projects().length === 0) {
      void this.projectCtx.loadProjects();
    }
  }

  selectProject(p: ProjectDto): void {
    this.projectMenuOpen.set(false);
    void this.router.navigate(['/projects', p.identifier, 'overview']);
  }

  toggleQuickAdd(): void {
    const next = !this.quickAddOpen();
    this.closeAllPopovers();
    this.quickAddOpen.set(next);
  }

  openQuickCreateWp(): void {
    this.quickAddOpen.set(false);
    this.quickCreateWp.open({ projectId: this.currentProject()?.id ?? null });
  }

  openQuickCreateProject(): void {
    this.quickAddOpen.set(false);
    void this.router.navigate(['/projects'], { queryParams: { create: '1' } });
  }

  toggleUserMenu(): void {
    const next = !this.userMenuOpen();
    this.closeAllPopovers();
    this.userMenuOpen.set(next);
  }

  openNotifications(): void {
    this.closeAllPopovers();
    this.notifDrawerOpen.set(true);
    void this.notifications.loadInitial();
  }

  async openNotificationItem(n: NotificationDto): Promise<void> {
    if (!n.read_at) {
      void this.notifications.markRead(n.id);
    }
    const route = await this.notifications.resolveNotificationRouteAsync(n, this.projectCtx.projects());
    this.notifDrawerOpen.set(false);
    if (route) {
      void this.router.navigate(route);
    }
  }

  onSearchInput(value: string): void {
    this.searchQuery.set(value);
    if (this.searchTimer) {
      clearTimeout(this.searchTimer);
    }
    const trimmed = value.trim();
    if (!trimmed) {
      this.searchResults.set([]);
      this.searchDropdownOpen.set(false);
      return;
    }
    this.searchTimer = setTimeout(() => {
      void this.executeSearch(trimmed);
    }, 220);
  }

  async onSearchEnter(): Promise<void> {
    if (this.searchTimer) {
      clearTimeout(this.searchTimer);
      this.searchTimer = null;
    }
    const trimmed = this.searchQuery().trim();
    if (!trimmed) {
      return;
    }
    const idMatch = /^#?(\d+)$/.exec(trimmed);
    if (idMatch) {
      const id = Number(idMatch[1]);
      try {
        const wp = await firstValueFrom(this.api.get<WorkPackageDto>(`/work-packages/${id}`));
        this.openWorkPackage(wp);
        return;
      } catch {
        // Fallback to search dropdown
      }
    }
    await this.executeSearch(trimmed);
    const items = this.searchResults();
    if (items.length === 1) {
      this.openWorkPackage(items[0]);
    }
  }

  async executeSearch(term: string): Promise<void> {
    this.searching.set(true);
    this.searchDropdownOpen.set(true);
    try {
      const filters = JSON.stringify([{ field: 'search', operator: '~', values: [term] }]);
      const res = await firstValueFrom(
        this.api
          .get<WorkPackageListResponse>('/work-packages', { filters, limit: 10 })
          .pipe(catchError(() => of<WorkPackageListResponse>({ items: [], total: 0, has_more: false, next_cursor: null }))),
      );
      this.searchResults.set(res.items);
    } finally {
      this.searching.set(false);
    }
  }

  openWorkPackage(wp: WorkPackageDto): void {
    this.searchDropdownOpen.set(false);
    void this.router.navigate(['/projects', wp.project_identifier, 'work-packages', 'details', wp.id, 'overview']);
  }

  async logout(): Promise<void> {
    this.closeAllPopovers();
    this.notifications.disconnect();
    await this.auth.logout();
  }

  closeAllPopovers(): void {
    this.projectMenuOpen.set(false);
    this.quickAddOpen.set(false);
    this.userMenuOpen.set(false);
    this.searchDropdownOpen.set(false);
  }

  @HostListener('document:keydown.escape')
  onEscape(): void {
    this.closeAllPopovers();
  }

  @HostListener('document:click', ['$event'])
  onDocClick(event: MouseEvent): void {
    const target = event.target as HTMLElement | null;
    if (!target) {
      return;
    }
    if (!this.host.nativeElement.contains(target)) {
      this.closeAllPopovers();
      return;
    }
    if (!target.closest('[data-oh-popover]')) {
      this.projectMenuOpen.set(false);
      this.quickAddOpen.set(false);
      this.userMenuOpen.set(false);
    }
    if (this.searchContainer && !this.searchContainer.nativeElement.contains(target)) {
      this.searchDropdownOpen.set(false);
    }
  }
}
