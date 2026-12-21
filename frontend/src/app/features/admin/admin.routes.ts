import { Routes } from '@angular/router';

export const ADMIN_ROUTES: Routes = [
  { path: '', pathMatch: 'full', redirectTo: 'users' },
  {
    path: 'users',
    loadComponent: () => import('./users/admin-users.component').then((m) => m.AdminUsersComponent),
  },
  {
    path: 'groups',
    loadComponent: () => import('./groups/admin-groups.component').then((m) => m.AdminGroupsComponent),
  },
  {
    path: 'org-memberships',
    loadComponent: () =>
      import('./org-memberships/admin-org-memberships.component').then((m) => m.AdminOrgMembershipsComponent),
  },
  {
    path: 'approval-delegations',
    loadComponent: () =>
      import('./approval-delegations/admin-approval-delegations.component').then(
        (m) => m.AdminApprovalDelegationsComponent,
      ),
  },
  {
    path: 'roles',
    loadComponent: () => import('./roles/admin-roles.component').then((m) => m.AdminRolesComponent),
  },
  {
    path: 'types',
    loadComponent: () => import('./types/admin-types.component').then((m) => m.AdminTypesComponent),
  },
  {
    path: 'statuses',
    loadComponent: () => import('./statuses/admin-statuses.component').then((m) => m.AdminStatusesComponent),
  },
  {
    path: 'priorities',
    loadComponent: () => import('./priorities/admin-priorities.component').then((m) => m.AdminPrioritiesComponent),
  },
  {
    path: 'custom-fields',
    loadComponent: () =>
      import('./custom-fields/admin-custom-fields.component').then((m) => m.AdminCustomFieldsComponent),
  },
  {
    path: 'custom-actions',
    loadComponent: () =>
      import('./custom-actions/admin-custom-actions.component').then((m) => m.AdminCustomActionsComponent),
  },
  {
    path: 'workflows',
    loadComponent: () => import('./workflows/admin-workflows.component').then((m) => m.AdminWorkflowsComponent),
  },
  {
    path: 'working-days',
    loadComponent: () =>
      import('./working-days/admin-working-days.component').then((m) => m.AdminWorkingDaysComponent),
  },
  {
    path: 'auth-providers',
    loadComponent: () =>
      import('./auth-providers/admin-auth-providers.component').then((m) => m.AdminAuthProvidersComponent),
  },
];
