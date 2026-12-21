export interface DashboardWidgetDefinition {
  identifier: string;
  labelKey: string;
  defaultTitle: string;
  defaultColSpan: number;
  defaultRowSpan: number;
  configurable?: 'markdown' | 'wiki_slug';
  defaultOptions?: Record<string, unknown>;
}

export const MY_PAGE_WIDGET_CATALOG: readonly DashboardWidgetDefinition[] = [
  {
    identifier: 'pending_my_approval',
    labelKey: 'MY_PAGE.PENDING_APPROVALS',
    defaultTitle: 'Pending My Approval',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'my_work_packages',
    labelKey: 'MY_PAGE.MY_WORK_PACKAGES',
    defaultTitle: 'My Work Packages',
    defaultColSpan: 2,
    defaultRowSpan: 3,
    defaultOptions: { filter: 'assigned_to_me' },
  },
  {
    identifier: 'reported_work_packages',
    labelKey: 'DASHBOARD.WIDGET_REPORTED_WPS',
    defaultTitle: 'Reported Work Packages',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'watched_work_packages',
    labelKey: 'DASHBOARD.WIDGET_WATCHED_WPS',
    defaultTitle: 'Watched Work Packages',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'time_entries_summary',
    labelKey: 'DASHBOARD.WIDGET_MY_TIME',
    defaultTitle: 'My Spent Time',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'recent_notifications',
    labelKey: 'MY_PAGE.RECENT_NOTIFICATIONS',
    defaultTitle: 'Recent Notifications',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'work_packages_table',
    labelKey: 'NAV.WORK_PACKAGES',
    defaultTitle: 'Work Packages',
    defaultColSpan: 4,
    defaultRowSpan: 3,
  },
  {
    identifier: 'calendar',
    labelKey: 'NAV.CALENDAR',
    defaultTitle: 'Calendar',
    defaultColSpan: 4,
    defaultRowSpan: 3,
  },
  {
    identifier: 'custom_text',
    labelKey: 'DASHBOARD.WIDGET_CUSTOM_TEXT',
    defaultTitle: 'Custom Text',
    defaultColSpan: 2,
    defaultRowSpan: 2,
    configurable: 'markdown',
    defaultOptions: { markdown: '' },
  },
];

export const PROJECT_OVERVIEW_WIDGET_CATALOG: readonly DashboardWidgetDefinition[] = [
  {
    identifier: 'project_description',
    labelKey: 'COMMON.DESCRIPTION',
    defaultTitle: 'Project Description',
    defaultColSpan: 2,
    defaultRowSpan: 1,
  },
  {
    identifier: 'project_status',
    labelKey: 'PROJECTS.STATUS_CODE',
    defaultTitle: 'Project Status',
    defaultColSpan: 2,
    defaultRowSpan: 1,
  },
  {
    identifier: 'work_packages_overview',
    labelKey: 'PROJECTS.WORK_PACKAGES_SUMMARY',
    defaultTitle: 'Work Packages Overview',
    defaultColSpan: 4,
    defaultRowSpan: 2,
  },
  {
    identifier: 'subprojects',
    labelKey: 'PROJECTS.SUBPROJECTS',
    defaultTitle: 'Subprojects',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'project_members',
    labelKey: 'PROJECTS.TAB_MEMBERS',
    defaultTitle: 'Members',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'time_costs_summary',
    labelKey: 'DASHBOARD.WIDGET_TIME_COSTS',
    defaultTitle: 'Time & Costs Summary',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'wiki_page',
    labelKey: 'DASHBOARD.WIDGET_WIKI_PAGE',
    defaultTitle: 'Wiki Page',
    defaultColSpan: 2,
    defaultRowSpan: 2,
    configurable: 'wiki_slug',
    defaultOptions: {},
  },
  {
    identifier: 'pending_my_approval',
    labelKey: 'MY_PAGE.PENDING_APPROVALS',
    defaultTitle: 'Pending My Approval',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'my_work_packages',
    labelKey: 'MY_PAGE.MY_WORK_PACKAGES',
    defaultTitle: 'My Work Packages',
    defaultColSpan: 2,
    defaultRowSpan: 2,
  },
  {
    identifier: 'custom_text',
    labelKey: 'DASHBOARD.WIDGET_CUSTOM_TEXT',
    defaultTitle: 'Custom Text',
    defaultColSpan: 2,
    defaultRowSpan: 2,
    configurable: 'markdown',
    defaultOptions: { markdown: '' },
  },
];
