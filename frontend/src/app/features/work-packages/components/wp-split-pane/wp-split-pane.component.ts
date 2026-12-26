import { CommonModule } from '@angular/common';
import {
  Component,
  computed,
  effect,
  ElementRef,
  EventEmitter,
  inject,
  Output,
  signal,
  ViewChild,
} from '@angular/core';
import { FormsModule, NgModel } from '@angular/forms';
import { TranslocoPipe } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TabsModule } from '@openng/optimus-ui/tabs';
import { TagModule } from '@openng/optimus-ui/tag';
import { AuthStore } from '../../../../core/auth/auth.store';
import { WP_DETAIL_TABS, WpDetailTab } from '../../../../core/models/work-package.models';
import { MetadataService } from '../../../../core/services/metadata.service';
import { ProjectContextService } from '../../../../core/services/project-context.service';
import { NotFoundComponent } from '../../../errors/not-found.component';
import { WpWorkspaceStore } from '../../state/wp-workspace.store';
import { WpActivityTabComponent } from './tabs/wp-activity-tab.component';
import { WpApprovalsTabComponent } from './tabs/wp-approvals-tab.component';
import { WpFilesTabComponent } from './tabs/wp-files-tab.component';
import { WpOverviewTabComponent } from './tabs/wp-overview-tab.component';
import { WpRelationsTabComponent } from './tabs/wp-relations-tab.component';
import { WpWatchersTabComponent } from './tabs/wp-watchers-tab.component';

@Component({
  selector: 'oh-wp-split-pane',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    TabsModule,
    ButtonModule,
    InputTextModule,
    SelectModule,
    TagModule,
    NotFoundComponent,
    WpOverviewTabComponent,
    WpActivityTabComponent,
    WpRelationsTabComponent,
    WpWatchersTabComponent,
    WpFilesTabComponent,
    WpApprovalsTabComponent,
  ],
  template: `
    <aside
      data-testid="wp-split-pane"
      class="flex flex-col rounded-lg border border-slate-200 bg-white shadow-sm overflow-hidden"
    >
      @if (store.detailNotFound()) {
        <div class="p-4">
          <oh-not-found />
        </div>
      } @else if (store.detailLoading() && !store.detail()) {
        <div class="p-6 text-sm text-slate-500">{{ 'COMMON.LOADING' | transloco }}</div>
      } @else if (store.detail(); as wp) {
        <!-- Detail Header -->
        <div class="border-b border-slate-200 bg-slate-50 p-4 space-y-3">
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2 text-xs">
              <span class="rounded bg-[#1A67A3] px-2 py-0.5 font-mono font-semibold text-white">
                #{{ wp.id }}
              </span>
              <span class="font-medium text-slate-700">{{ wp.type_name }}</span>
              <span class="text-slate-400">·</span>
              <span class="text-slate-600 truncate">{{ wp.project_name }}</span>
            </div>
            <p-button
              icon="pi pi-times"
              [text]="true"
              size="small"
              [attr.aria-label]="'COMMON.CLOSE' | transloco"
              (onClick)="closePane.emit()"
            />
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <input
              type="text"
              pInputText
              #subjectInput
              #subjectModel="ngModel"
              data-testid="wp-subject-input"
              [ngModel]="subjectDraft() ?? wp.subject"
              (ngModelChange)="subjectDraft.set($event)"
              (keydown.enter)="$event.preventDefault(); commitSubject(subjectModel, subjectInput)"
              (blur)="commitSubject(subjectModel, subjectInput)"
              [disabled]="!canEdit()"
              [readOnly]="!canEdit()"
              class="flex-1 min-w-[180px] text-base font-bold text-slate-900"
            />

            <p-select
              #statusModel="ngModel"
              data-testid="wp-status-select"
              [options]="statusOptions()"
              optionLabel="label"
              optionValue="value"
              [ngModel]="wp.status_id"
              (ngModelChange)="onStatusChange($event, statusModel)"
              [disabled]="!canEdit()"
              styleClass="w-44 text-sm"
              appendTo="body"
            />
          </div>

          @if (store.availableCustomActions().length > 0 && canEdit()) {
            <div class="flex flex-wrap items-center gap-1.5 pt-1" data-testid="wp-custom-actions-bar">
              @for (ca of store.availableCustomActions(); track ca.id) {
                <button
                  type="button"
                  pButton
                  size="small"
                  [outlined]="true"
                  icon="pi pi-bolt"
                  [attr.data-testid]="'custom-action-' + ca.id"
                  [disabled]="store.executingCustomActionId() === ca.id"
                  (click)="store.executeCustomAction(wp.id, ca.id)"
                  class="text-xs"
                >
                  <span>{{ ca.name }}</span>
                </button>
              }
            </div>
          }
        </div>

        <!-- 6 URL-synced Tabs -->
        <p-tabs [value]="store.selectedTab()" (valueChange)="onTabSelect($event)">
          <p-tablist>
            <p-tab value="overview">{{ 'WP.TAB_OVERVIEW' | transloco }}</p-tab>
            <p-tab value="activity">{{ 'WP.TAB_ACTIVITY' | transloco }}</p-tab>
            <p-tab value="relations">{{ 'WP.TAB_RELATIONS' | transloco }}</p-tab>
            <p-tab value="watchers">{{ 'WP.TAB_WATCHERS' | transloco }}</p-tab>
            <p-tab value="files">{{ 'WP.TAB_FILES' | transloco }}</p-tab>
            <p-tab value="approvals">
              <span>{{ 'WP.TAB_APPROVALS' | transloco }}</span>
              @if (wp.pending_approval) {
                <p-tag value="1" severity="warn" styleClass="ml-1.5" />
              }
            </p-tab>
          </p-tablist>

          <p-tabpanels>
            <p-tabpanel value="overview">
              <oh-wp-overview-tab [wp]="wp" (goApprovals)="onTabSelect('approvals')" />
            </p-tabpanel>
            <p-tabpanel value="activity">
              <oh-wp-activity-tab [wp]="wp" />
            </p-tabpanel>
            <p-tabpanel value="relations">
              <oh-wp-relations-tab [wp]="wp" />
            </p-tabpanel>
            <p-tabpanel value="watchers">
              <oh-wp-watchers-tab [wp]="wp" />
            </p-tabpanel>
            <p-tabpanel value="files">
              <oh-wp-files-tab [wp]="wp" />
            </p-tabpanel>
            <p-tabpanel value="approvals">
              <oh-wp-approvals-tab [wp]="wp" />
            </p-tabpanel>
          </p-tabpanels>
        </p-tabs>
      }
    </aside>
  `,
})
export class WpSplitPaneComponent {
  readonly store = inject(WpWorkspaceStore);
  private readonly metadata = inject(MetadataService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);

  @Output() tabChange = new EventEmitter<WpDetailTab>();
  @Output() closePane = new EventEmitter<void>();

  @ViewChild('subjectInput') subjectInputRef?: ElementRef<HTMLInputElement>;
  @ViewChild('subjectModel') subjectModelRef?: NgModel;
  @ViewChild('statusModel') statusModelRef?: NgModel;

  readonly subjectDraft = signal<string | null>(null);

  readonly statusOptions = computed(() =>
    this.metadata.statuses().map((s) => ({ label: s.name, value: s.id })),
  );

  constructor() {
    effect(() => {
      const wp = this.store.detail();
      if (!wp) {
        return;
      }
      if (this.subjectDraft() === null) {
        this.syncNgModel(this.subjectModelRef, wp.subject, this.subjectInputRef?.nativeElement);
      }
      this.syncNgModel(this.statusModelRef, wp.status_id);
    });
  }

  canEdit(): boolean {
    const wp = this.store.detail();
    if (!wp) {
      return false;
    }
    if (this.auth.isAdmin()) {
      return true;
    }
    if (wp.status_is_readonly) {
      return false;
    }
    return this.projectCtx.hasPermissionForProject(wp.project_id, 'edit_work_packages');
  }

  onTabSelect(value: string | number | undefined): void {
    const tab = String(value ?? 'overview') as WpDetailTab;
    if (WP_DETAIL_TABS.includes(tab)) {
      this.tabChange.emit(tab);
    }
  }

  async commitSubject(model?: NgModel, inputEl?: HTMLInputElement): Promise<void> {
    const wp = this.store.detail();
    const draft = this.subjectDraft();
    this.subjectDraft.set(null);
    const subjModel = model ?? this.subjectModelRef;
    const subjEl = inputEl ?? this.subjectInputRef?.nativeElement;
    if (!wp || draft === null) {
      return;
    }
    const trimmed = draft.trim();
    if (!trimmed || trimmed === wp.subject) {
      this.syncNgModel(subjModel, wp.subject, subjEl);
      return;
    }
    const res = await this.store.patchWorkPackage(wp.id, {
      subject: trimmed,
      lock_version: wp.lock_version,
    });
    const latestSubject = res?.subject ?? this.store.detail()?.subject ?? wp.subject;
    this.syncNgModel(subjModel, latestSubject, subjEl);
  }

  async onStatusChange(statusId: number, model?: NgModel): Promise<void> {
    const wp = this.store.detail();
    const statusCtrl = model ?? this.statusModelRef;
    if (!wp || statusId === wp.status_id) {
      return;
    }
    const res = await this.store.patchWorkPackage(wp.id, {
      status_id: statusId,
      lock_version: wp.lock_version,
    });
    const latestStatusId =
      res && !res.approval_locked_initiated
        ? res.status_id
        : (this.store.detail()?.status_id ?? wp.status_id);
    if (latestStatusId !== statusId) {
      this.syncNgModel(statusCtrl, latestStatusId);
    }
  }

  private syncNgModel(
    model: NgModel | undefined,
    value: unknown,
    inputEl?: HTMLInputElement,
  ): void {
    if (model) {
      model.control.setValue(value, { emitEvent: false, emitViewToModelChange: false });
      model.viewModel = value;
    }
    if (inputEl) {
      inputEl.value = value == null ? '' : String(value);
    }
  }
}
