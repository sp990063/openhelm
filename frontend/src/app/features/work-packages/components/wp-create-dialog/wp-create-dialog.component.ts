import { CommonModule } from '@angular/common';
import { Component, computed, effect, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../../core/interceptors/error.interceptor';
import { WorkPackageDto } from '../../../../core/models/shell.models';
import { CreateWorkPackageRequest } from '../../../../core/models/work-package.models';
import { ApiClientService } from '../../../../core/services/api-client.service';
import { MetadataService } from '../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../core/services/project-context.service';
import { QuickCreateWpService } from '../../../../core/services/quick-create-wp.service';

@Component({
  selector: 'oh-wp-create-dialog',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    DialogModule,
    ButtonModule,
    InputTextModule,
    TextareaModule,
    SelectModule,
  ],
  template: `
    <p-dialog
      [visible]="quickCreate.dialogVisible()"
      (visibleChange)="onVisibleChange($event)"
      [modal]="true"
      [draggable]="false"
      [header]="'WP.NEW_WP' | transloco"
      styleClass="w-full max-w-xl"
    >
      <form (ngSubmit)="submit()" class="space-y-4">
        @if (errorMsg()) {
          <div class="rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
            {{ errorMsg() }}
          </div>
        }

        <div>
          <label class="mb-1 block text-xs font-semibold text-slate-700" for="quick-wp-subject">
            {{ 'WP.SUBJECT' | transloco }} *
          </label>
          <input
            id="quick-wp-subject"
            name="subject"
            type="text"
            pInputText
            data-testid="wp-subject-input"
            [ngModel]="subject()"
            (ngModelChange)="subject.set($event)"
            class="w-full"
            required
            autofocus
          />
        </div>

        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">
              {{ 'PROJECTS.TITLE' | transloco }} *
            </label>
            <p-select
              [options]="projectOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="projectId()"
              (ngModelChange)="projectId.set($event)"
              name="project_id"
              [filter]="true"
              styleClass="w-full"
              appendTo="body"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">
              {{ 'WP.TYPE' | transloco }}
            </label>
            <p-select
              [options]="typeOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="typeId()"
              (ngModelChange)="typeId.set($event)"
              name="type_id"
              styleClass="w-full"
              appendTo="body"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">
              {{ 'COMMON.STATUS' | transloco }}
            </label>
            <p-select
              [options]="statusOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="statusId()"
              (ngModelChange)="statusId.set($event)"
              name="status_id"
              styleClass="w-full"
              appendTo="body"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">
              {{ 'WP.PRIORITY' | transloco }}
            </label>
            <p-select
              [options]="priorityOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="priorityId()"
              (ngModelChange)="priorityId.set($event)"
              name="priority_id"
              [showClear]="true"
              styleClass="w-full"
              appendTo="body"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">
              {{ 'WP.ASSIGNEE' | transloco }}
            </label>
            <p-select
              [options]="userOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="assignedToId()"
              (ngModelChange)="assignedToId.set($event)"
              name="assigned_to_id"
              [filter]="true"
              [showClear]="true"
              styleClass="w-full"
              appendTo="body"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700">
              {{ 'WP.ESTIMATED_HOURS' | transloco }}
            </label>
            <input
              type="number"
              step="0.5"
              min="0"
              pInputText
              name="estimated_hours"
              [ngModel]="estimatedHours()"
              (ngModelChange)="estimatedHours.set($event === '' || $event === null ? null : +$event)"
              class="w-full"
            />
          </div>
        </div>

        <div>
          <label class="mb-1 block text-xs font-semibold text-slate-700">
            {{ 'COMMON.DESCRIPTION' | transloco }}
          </label>
          <textarea
            pTextarea
            rows="3"
            name="description"
            [ngModel]="description()"
            (ngModelChange)="description.set($event)"
            class="w-full"
          ></textarea>
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <p-button
            type="button"
            [label]="'COMMON.CANCEL' | transloco"
            severity="secondary"
            [text]="true"
            (onClick)="quickCreate.close()"
          />
          <button
            type="submit"
            data-testid="wp-save-btn"
            [disabled]="saving() || !subject().trim() || !projectId()"
            class="inline-flex items-center gap-1.5 rounded bg-[#1A67A3] px-4 py-2 text-sm font-medium text-white hover:bg-[#155689] disabled:opacity-50 cursor-pointer"
          >
            @if (saving()) {
              <i class="pi pi-spin pi-spinner text-xs" aria-hidden="true"></i>
            }
            <span>{{ 'COMMON.CREATE' | transloco }}</span>
          </button>
        </div>
      </form>
    </p-dialog>
  `,
})
export class WpCreateDialogComponent {
  readonly quickCreate = inject(QuickCreateWpService);
  private readonly api = inject(ApiClientService);
  private readonly auth = inject(AuthStore);
  private readonly metadata = inject(MetadataService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);
  private readonly router = inject(Router);

  readonly subject = signal('');
  readonly description = signal('');
  readonly projectId = signal<number | null>(null);
  readonly typeId = signal<number | null>(null);
  readonly statusId = signal<number | null>(null);
  readonly priorityId = signal<number | null>(null);
  readonly assignedToId = signal<number | null>(null);
  readonly estimatedHours = signal<number | null>(null);
  readonly startDate = signal<string | null>(null);
  readonly dueDate = signal<string | null>(null);
  readonly saving = signal(false);
  readonly errorMsg = signal<string | null>(null);

  readonly creatableProjects = computed(() => {
    const active = this.projectCtx.activeProjects();
    if (this.auth.isAdmin()) {
      return active;
    }
    return active.filter((p) =>
      this.projectCtx.hasPermissionForProject(p.id, 'add_work_packages'),
    );
  });

  readonly projectOptions = computed(() =>
    this.creatableProjects().map((p) => ({ label: p.name, value: p.id })),
  );
  readonly typeOptions = computed(() =>
    this.metadata.types().map((t) => ({ label: t.name, value: t.id })),
  );
  readonly statusOptions = computed(() =>
    this.metadata.statuses().map((s) => ({ label: s.name, value: s.id })),
  );
  readonly priorityOptions = computed(() =>
    this.metadata.priorities().map((p) => ({ label: p.name, value: p.id })),
  );
  readonly userOptions = computed(() =>
    this.metadata.activeUsers().map((u) => ({
      label: this.metadata.userDisplayName(u),
      value: u.id,
    })),
  );

  constructor() {
    effect(() => {
      if (this.quickCreate.dialogVisible()) {
        void this.prepareDefaults();
      }
    });
  }

  onVisibleChange(visible: boolean): void {
    if (!visible) {
      this.quickCreate.close();
    }
  }

  private async prepareDefaults(): Promise<void> {
    this.errorMsg.set(null);
    this.subject.set('');
    this.description.set('');
    this.estimatedHours.set(null);
    this.assignedToId.set(this.quickCreate.defaultAssignedToId());
    this.startDate.set(this.quickCreate.defaultStartDate());
    this.dueDate.set(this.quickCreate.defaultDueDate());

    await Promise.all([
      this.metadata.ensureLoaded(),
      this.projectCtx.projects().length === 0 ? this.projectCtx.loadProjects() : Promise.resolve([]),
    ]);

    if (!this.auth.isAdmin()) {
      await this.projectCtx.ensurePermissionsLoaded(
        this.projectCtx.activeProjects().map((p) => p.id),
      );
    }

    const creatable = this.creatableProjects();
    const candidateId =
      this.quickCreate.defaultProjectId() ?? this.projectCtx.currentProject()?.id ?? null;
    const preferredProj =
      (candidateId !== null && creatable.some((p) => p.id === candidateId)
        ? candidateId
        : creatable[0]?.id) ?? null;
    this.projectId.set(preferredProj);

    const types = this.metadata.types();
    this.typeId.set((types.find((t) => t.is_default) ?? types[0])?.id ?? null);

    const statuses = this.metadata.statuses();
    const preferredStatus = this.quickCreate.defaultStatusId();
    this.statusId.set(
      preferredStatus !== null && statuses.some((s) => s.id === preferredStatus)
        ? preferredStatus
        : (statuses.find((s) => s.is_default) ?? statuses[0])?.id ?? null,
    );

    const priorities = this.metadata.priorities();
    this.priorityId.set((priorities.find((p) => p.is_default) ?? priorities[0])?.id ?? null);
  }

  async submit(): Promise<void> {
    const subj = this.subject().trim();
    const pid = this.projectId();
    if (!subj || !pid || this.saving()) {
      return;
    }

    this.saving.set(true);
    this.errorMsg.set(null);
    try {
      const payload: CreateWorkPackageRequest = {
        project_id: pid,
        subject: subj,
        description: this.description().trim() || null,
        type_id: this.typeId(),
        status_id: this.statusId(),
        priority_id: this.priorityId(),
        assigned_to_id: this.assignedToId(),
        parent_id: this.quickCreate.defaultParentId(),
        version_id: this.quickCreate.defaultVersionId(),
        sprint_id: this.quickCreate.defaultSprintId(),
        story_points: this.quickCreate.defaultStoryPoints(),
        start_date: this.startDate(),
        due_date: this.dueDate(),
        estimated_hours: this.estimatedHours(),
      };
      const created = await firstValueFrom(this.api.post<WorkPackageDto>('/work-packages', payload));
      const shouldSkipNav = this.quickCreate.skipNavigate();
      this.quickCreate.close();
      this.quickCreate.notifyCreated(created);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.CREATED_SUCCESS'),
        detail: `#${created.id} ${created.subject}`,
      });
      if (!shouldSkipNav && !this.router.url.includes('/work-packages')) {
        void this.router.navigate([
          '/projects',
          created.project_identifier,
          'work-packages',
          'details',
          created.id,
          'overview',
        ]);
      }
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    } finally {
      this.saving.set(false);
    }
  }
}
