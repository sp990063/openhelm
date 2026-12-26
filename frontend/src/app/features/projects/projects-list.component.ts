import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { catchError, firstValueFrom, of } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import { PROJECT_STATUS_CODES, ProjectStatusCode } from '../../core/models/project.models';
import { ALLOWED_MODULES, ProjectDto } from '../../core/models/shell.models';
import { ProjectContextService } from '../../core/services/project-context.service';
import { ProjectApiService } from './services/project-api.service';

@Component({
  selector: 'oh-projects-list',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    RouterLink,
    TranslocoPipe,
    TableModule,
    TagModule,
    ButtonModule,
    DialogModule,
    InputTextModule,
    TextareaModule,
    SelectModule,
    CheckboxModule,
  ],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 class="text-2xl font-bold text-slate-900">{{ 'PROJECTS.TITLE' | transloco }}</h1>
          <p class="mt-0.5 text-xs text-slate-500">{{ 'PROJECTS.LIST_SUBTITLE' | transloco }}</p>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <input
            type="search"
            pInputText
            [ngModel]="searchQ()"
            (ngModelChange)="onSearchChange($event)"
            [placeholder]="'COMMON.SEARCH' | transloco"
            class="w-52 text-sm"
          />
          <p-select
            [options]="activeFilterOptions()"
            optionLabel="label"
            optionValue="value"
            [ngModel]="activeFilter()"
            (ngModelChange)="onActiveFilterChange($event)"
            styleClass="w-36"
          />
          @if (canCreateTopLevel()) {
            <p-button
              [label]="'PROJECTS.NEW_PROJECT' | transloco"
              icon="pi pi-plus"
              size="small"
              data-testid="new-project-btn"
              (onClick)="openCreateDialog(null)"
            />
          }
        </div>
      </div>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="projects()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'PROJECTS.IDENTIFIER' | transloco }}</th>
              <th>{{ 'PROJECTS.STATUS_CODE' | transloco }}</th>
              <th>{{ 'PROJECTS.PUBLIC' | transloco }}</th>
              <th>{{ 'COMMON.STATUS' | transloco }}</th>
              <th class="text-right">{{ 'COMMON.ACTIONS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-p>
            <tr>
              <td>
                <div [style.padding-left.px]="depth(p) * 20" class="flex items-center gap-1.5">
                  @if (depth(p) > 0) {
                    <span class="text-slate-400 text-xs">↳</span>
                  }
                  <a
                    [routerLink]="['/projects', p.identifier, 'overview']"
                    class="font-medium text-[#1A67A3] hover:underline"
                  >
                    {{ p.name }}
                  </a>
                </div>
              </td>
              <td class="font-mono text-xs text-slate-600">{{ p.identifier }}</td>
              <td>
                @if (p.status_code) {
                  <p-tag [value]="'PROJECTS.STATUS_' + p.status_code.toUpperCase() | transloco" [severity]="statusSeverity(p.status_code)" />
                } @else {
                  <span class="text-xs text-slate-400">—</span>
                }
              </td>
              <td>
                <span class="text-xs text-slate-600">{{ p.public ? ('COMMON.YES' | transloco) : ('COMMON.NO' | transloco) }}</span>
              </td>
              <td>
                <p-tag
                  [value]="p.active ? ('COMMON.ACTIVE' | transloco) : ('COMMON.INACTIVE' | transloco)"
                  [severity]="p.active ? 'success' : 'secondary'"
                />
              </td>
              <td class="text-right">
                <div class="inline-flex items-center gap-1">
                  <a
                    [routerLink]="['/projects', p.identifier, 'work-packages']"
                    class="rounded px-2 py-1 text-xs text-[#1A67A3] no-underline hover:bg-sky-50"
                  >
                    {{ 'NAV.WORK_PACKAGES' | transloco }}
                  </a>
                  @if (canCreateSubproject(p.id)) {
                    <button
                      type="button"
                      (click)="openCreateDialog(p.id)"
                      class="rounded px-2 py-1 text-xs text-slate-700 hover:bg-slate-100 cursor-pointer"
                    >
                      + {{ 'PROJECTS.SUBPROJECT' | transloco }}
                    </button>
                  }
                  @if (canOpenSettings(p.id)) {
                    <a
                      [routerLink]="['/projects', p.identifier, 'settings', 'general']"
                      class="rounded px-2 py-1 text-xs text-slate-600 no-underline hover:bg-slate-100"
                    >
                      {{ 'NAV.PROJECT_SETTINGS' | transloco }}
                    </a>
                  }
                </div>
              </td>
            </tr>
          </ng-template>
          <ng-template #emptymessage>
            <tr>
              <td colspan="6" class="py-6 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
            </tr>
          </ng-template>
        </p-table>
      </div>

      <p-dialog
        [visible]="createOpen()"
        (visibleChange)="createOpen.set($event)"
        [modal]="true"
        [draggable]="false"
        [header]="formParentId() ? ('PROJECTS.NEW_SUBPROJECT' | transloco) : ('PROJECTS.NEW_PROJECT' | transloco)"
        styleClass="w-full max-w-lg"
      >
        <form (ngSubmit)="submitCreate()" class="space-y-4">
          @if (formError()) {
            <div class="rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
              {{ formError() }}
            </div>
          }

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.NAME' | transloco }} *</label>
            <input
              type="text"
              pInputText
              name="name"
              [ngModel]="formName()"
              (ngModelChange)="onNameChange($event)"
              class="w-full"
              required
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.IDENTIFIER' | transloco }} *</label>
            <input
              type="text"
              pInputText
              name="identifier"
              [ngModel]="formIdentifier()"
              (ngModelChange)="onIdentifierChange($event)"
              class="w-full font-mono text-sm"
              required
            />
            <p class="mt-1 text-[11px] text-slate-500">{{ 'PROJECTS.IDENTIFIER_HINT' | transloco }}</p>
          </div>

          <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.PARENT_PROJECT' | transloco }}</label>
              <p-select
                [options]="parentOptions()"
                optionLabel="label"
                optionValue="value"
                [ngModel]="formParentId()"
                (ngModelChange)="formParentId.set($event)"
                name="parent_id"
                [showClear]="true"
                styleClass="w-full"
                appendTo="body"
              />
            </div>

            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.STATUS_CODE' | transloco }}</label>
              <p-select
                [options]="statusCodeOptions()"
                optionLabel="label"
                optionValue="value"
                [ngModel]="formStatusCode()"
                (ngModelChange)="formStatusCode.set($event)"
                name="status_code"
                [showClear]="true"
                styleClass="w-full"
                appendTo="body"
              />
            </div>
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.DESCRIPTION' | transloco }}</label>
            <textarea
              pTextarea
              rows="3"
              name="description"
              [ngModel]="formDescription()"
              (ngModelChange)="formDescription.set($event)"
              class="w-full"
            ></textarea>
          </div>

          <label class="flex items-center gap-2 text-sm">
            <p-checkbox [binary]="true" [ngModel]="formPublic()" (ngModelChange)="formPublic.set($event)" name="public" />
            <span>{{ 'PROJECTS.PUBLIC' | transloco }}</span>
          </label>

          <div class="flex justify-end gap-2 pt-2">
            <p-button type="button" [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="createOpen.set(false)" />
            <p-button type="submit" [label]="'COMMON.CREATE' | transloco" [loading]="saving()" [disabled]="!formName().trim() || !formIdentifier().trim()" />
          </div>
        </form>
      </p-dialog>
    </div>
  `,
})
export class ProjectsListComponent implements OnInit {
  private readonly projectApi = inject(ProjectApiService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly projects = signal<ProjectDto[]>([]);
  readonly loading = signal(false);
  readonly searchQ = signal('');
  readonly activeFilter = signal<'all' | 'active' | 'inactive'>('all');

  readonly createOpen = signal(false);
  readonly saving = signal(false);
  readonly formError = signal<string | null>(null);
  readonly formName = signal('');
  readonly formIdentifier = signal('');
  readonly formIdentifierTouched = signal(false);
  readonly formDescription = signal('');
  readonly formParentId = signal<number | null>(null);
  readonly formPublic = signal(false);
  readonly formStatusCode = signal<ProjectStatusCode | null>('on_track');

  readonly canCreateTopLevel = computed(() => this.auth.isAdmin());

  readonly activeFilterOptions = computed(() => {
    this.activeTranslations();
    return [
      { label: this.transloco.translate('COMMON.ALL'), value: 'all' as const },
      { label: this.transloco.translate('COMMON.ACTIVE'), value: 'active' as const },
      { label: this.transloco.translate('COMMON.INACTIVE'), value: 'inactive' as const },
    ];
  });

  readonly parentOptions = computed(() => {
    const list = this.auth.isAdmin()
      ? this.projects()
      : this.projects().filter((p) =>
          this.projectCtx.hasPermissionForProject(p.id, 'edit_project'),
        );
    return list.map((p) => ({ label: p.name, value: p.id }));
  });

  readonly statusCodeOptions = computed(() => {
    this.activeTranslations();
    return PROJECT_STATUS_CODES.map((code) => ({
      label: this.transloco.translate(`PROJECTS.STATUS_${code.toUpperCase()}`),
      value: code,
    }));
  });

  private searchTimer: ReturnType<typeof setTimeout> | null = null;

  ngOnInit(): void {
    void this.load();
    this.route.queryParamMap.subscribe((qp) => {
      if (qp.get('create') === '1' && this.canCreateTopLevel()) {
        this.openCreateDialog(null);
      }
    });
  }

  canCreateSubproject(projectId: number): boolean {
    return (
      this.auth.isAdmin() ||
      this.projectCtx.hasPermissionForProject(projectId, 'edit_project')
    );
  }

  canOpenSettings(projectId: number): boolean {
    return this.auth.isAdmin() || this.projectCtx.hasAnySettingsPermission(projectId);
  }

  depth(p: ProjectDto): number {
    return p.path ? Math.max(0, p.path.split('.').length - 1) : 0;
  }

  statusSeverity(code: string): 'success' | 'warn' | 'danger' | 'secondary' | 'info' {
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

  onSearchChange(q: string): void {
    this.searchQ.set(q);
    if (this.searchTimer) {
      clearTimeout(this.searchTimer);
    }
    this.searchTimer = setTimeout(() => void this.load(), 200);
  }

  onActiveFilterChange(val: 'all' | 'active' | 'inactive'): void {
    this.activeFilter.set(val);
    void this.load();
  }

  openCreateDialog(parentId: number | null): void {
    this.formError.set(null);
    this.formName.set('');
    this.formIdentifier.set('');
    this.formIdentifierTouched.set(false);
    this.formDescription.set('');
    this.formParentId.set(parentId);
    this.formPublic.set(false);
    this.formStatusCode.set('on_track');
    this.createOpen.set(true);
  }

  onNameChange(val: string): void {
    this.formName.set(val);
    if (!this.formIdentifierTouched()) {
      const slug = val
        .toLowerCase()
        .trim()
        .replace(/[^a-z0-9_-]+/g, '-')
        .replace(/^-+|-+$/g, '')
        .slice(0, 60);
      this.formIdentifier.set(slug && !/^\d+$/.test(slug) ? slug : slug ? `proj-${slug}` : '');
    }
  }

  onIdentifierChange(val: string): void {
    this.formIdentifierTouched.set(true);
    this.formIdentifier.set(val.toLowerCase().replace(/[^a-z0-9_-]/g, ''));
  }

  async submitCreate(): Promise<void> {
    if (!this.formName().trim() || !this.formIdentifier().trim() || this.saving()) {
      return;
    }
    this.saving.set(true);
    this.formError.set(null);
    try {
      const created = await firstValueFrom(
        this.projectApi.createProject({
          name: this.formName().trim(),
          identifier: this.formIdentifier().trim(),
          description: this.formDescription().trim() || null,
          parent_id: this.formParentId(),
          public: this.formPublic(),
          status_code: this.formStatusCode(),
          enabled_modules: [...ALLOWED_MODULES],
        }),
      );
      this.createOpen.set(false);
      await Promise.all([this.load(), this.projectCtx.loadProjects()]);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.CREATED_SUCCESS'),
        detail: created.name,
      });
      void this.router.navigate(['/projects', created.identifier, 'overview']);
    } catch (err) {
      this.formError.set(extractApiErrorMessage(err));
    } finally {
      this.saving.set(false);
    }
  }

  private async load(): Promise<void> {
    this.loading.set(true);
    try {
      const active =
        this.activeFilter() === 'active' ? true : this.activeFilter() === 'inactive' ? false : undefined;
      const list = await firstValueFrom(
        this.projectApi
          .listProjects({ q: this.searchQ().trim() || undefined, active })
          .pipe(catchError(() => of<ProjectDto[]>([]))),
      );
      this.projects.set(list);
      if (!this.auth.isAdmin() && list.length > 0) {
        await this.projectCtx.ensurePermissionsLoaded(list.map((p) => p.id));
      }
    } finally {
      this.loading.set(false);
    }
  }
}
