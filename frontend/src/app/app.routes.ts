import { Routes } from '@angular/router';
import { adminGuard } from './core/guards/admin.guard';
import { authGuard } from './core/guards/auth.guard';
import { AppShellComponent } from './layout/app-shell/app-shell.component';

export const routes: Routes = [
  {
    path: 'login',
    loadComponent: () => import('./features/auth/login/login.component').then((m) => m.LoginComponent),
  },
  {
    path: 'reset-password',
    loadComponent: () =>
      import('./features/auth/reset-password/reset-password.component').then(
        (m) => m.ResetPasswordComponent,
      ),
  },
  {
    path: 'auth/oidc/callback',
    loadComponent: () =>
      import('./features/auth/oidc-callback/oidc-callback.component').then((m) => m.OidcCallbackComponent),
  },
  {
    path: 'auth/saml/callback',
    loadComponent: () =>
      import('./features/auth/saml-callback/saml-callback.component').then((m) => m.SamlCallbackComponent),
  },
  {
    path: 'forbidden',
    loadComponent: () => import('./features/errors/forbidden.component').then((m) => m.ForbiddenComponent),
  },
  {
    path: '',
    component: AppShellComponent,
    canActivate: [authGuard],
    children: [
      { path: '', pathMatch: 'full', redirectTo: 'my/page' },
      {
        path: 'my/page',
        loadComponent: () => import('./features/my-page/my-page.component').then((m) => m.MyPageComponent),
      },
      {
        path: 'my/account',
        loadComponent: () =>
          import('./features/auth/my-account/my-account.component').then((m) => m.MyAccountComponent),
      },
      {
        path: 'projects',
        loadComponent: () =>
          import('./features/projects/projects-list.component').then((m) => m.ProjectsListComponent),
      },
      {
        path: 'projects/:identifier/overview',
        loadComponent: () =>
          import('./features/projects/project-overview.component').then((m) => m.ProjectOverviewComponent),
      },
      {
        path: 'projects/:identifier/work-packages',
        loadComponent: () =>
          import('./features/work-packages/wp-page.component').then((m) => m.WpPageComponent),
      },
      {
        path: 'projects/:identifier/work-packages/details/:wpId/:tab',
        loadComponent: () =>
          import('./features/work-packages/wp-page.component').then((m) => m.WpPageComponent),
      },
      {
        path: 'projects/:identifier/gantt',
        loadComponent: () =>
          import('./features/gantt/gantt-page.component').then((m) => m.GanttPageComponent),
      },
      {
        path: 'projects/:identifier/boards',
        loadComponent: () =>
          import('./features/boards/boards-list-page.component').then((m) => m.BoardsListPageComponent),
      },
      {
        path: 'projects/:identifier/boards/:boardId',
        loadComponent: () =>
          import('./features/boards/board-detail-page.component').then((m) => m.BoardDetailPageComponent),
      },
      {
        path: 'projects/:identifier/backlogs',
        loadComponent: () =>
          import('./features/backlogs/backlogs-page.component').then((m) => m.BacklogsPageComponent),
      },
      {
        path: 'projects/:identifier/calendar',
        loadComponent: () =>
          import('./features/calendar/calendar-page.component').then((m) => m.CalendarPageComponent),
      },
      {
        path: 'projects/:identifier/team-planner',
        loadComponent: () =>
          import('./features/team-planner/team-planner-page.component').then(
            (m) => m.TeamPlannerPageComponent,
          ),
      },
      {
        path: 'projects/:identifier/wiki',
        loadComponent: () =>
          import('./features/wiki/wiki-page.component').then((m) => m.WikiPageComponent),
      },
      {
        path: 'projects/:identifier/wiki/:slug',
        loadComponent: () =>
          import('./features/wiki/wiki-page.component').then((m) => m.WikiPageComponent),
      },
      {
        path: 'projects/:identifier/time-costs',
        loadComponent: () =>
          import('./features/time-costs/time-costs-page.component').then(
            (m) => m.TimeCostsPageComponent,
          ),
      },
      {
        path: 'projects/:identifier/settings',
        loadComponent: () =>
          import('./features/projects/settings/project-settings.component').then((m) => m.ProjectSettingsComponent),
      },
      {
        path: 'projects/:identifier/settings/:tab',
        loadComponent: () =>
          import('./features/projects/settings/project-settings.component').then((m) => m.ProjectSettingsComponent),
      },
      {
        path: 'work-packages',
        loadComponent: () =>
          import('./features/work-packages/wp-page.component').then((m) => m.WpPageComponent),
      },
      {
        path: 'work-packages/details/:wpId/:tab',
        loadComponent: () =>
          import('./features/work-packages/wp-page.component').then((m) => m.WpPageComponent),
      },
      {
        path: 'gantt',
        loadComponent: () =>
          import('./features/gantt/gantt-page.component').then((m) => m.GanttPageComponent),
      },
      {
        path: 'boards',
        loadComponent: () =>
          import('./features/boards/boards-list-page.component').then((m) => m.BoardsListPageComponent),
      },
      {
        path: 'calendar',
        loadComponent: () =>
          import('./features/calendar/calendar-page.component').then((m) => m.CalendarPageComponent),
      },
      {
        path: 'team-planner',
        loadComponent: () =>
          import('./features/team-planner/team-planner-page.component').then(
            (m) => m.TeamPlannerPageComponent,
          ),
      },
      {
        path: 'time-costs',
        loadComponent: () =>
          import('./features/time-costs/time-costs-page.component').then(
            (m) => m.TimeCostsPageComponent,
          ),
      },
      {
        path: 'notifications',
        loadComponent: () =>
          import('./features/notifications/notifications-page.component').then(
            (m) => m.NotificationsPageComponent,
          ),
      },
      {
        path: 'admin',
        canActivate: [adminGuard],
        loadChildren: () => import('./features/admin/admin.routes').then((m) => m.ADMIN_ROUTES),
      },
    ],
  },
  {
    path: '**',
    loadComponent: () => import('./features/errors/not-found.component').then((m) => m.NotFoundComponent),
  },
];
