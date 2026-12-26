import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnDestroy, OnInit, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ConfirmationService, MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { ConfirmDialogModule } from '@openng/optimus-ui/confirmdialog';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TabsModule } from '@openng/optimus-ui/tabs';
import { TagModule } from '@openng/optimus-ui/tag';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { catchError, firstValueFrom, of, Subscription } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import {
  CategoryDto,
  PROJECT_STATUS_CODES,
  ProjectMembershipDto,
  ProjectStatusCode,
  ProjectSupervisorOverrideDto,
  VersionDto,
  VersionSharing,
  VersionStatus,
} from '../../../core/models/project.models';
import { ALLOWED_MODULES, EnabledModule, ProjectDto } from '../../../core/models/shell.models';
import { MetadataService } from '../../../core/services/metadata.service';
import { ProjectContextService } from '../../../core/services/project-context.service';
import { NotFoundComponent } from '../../errors/not-found.component';
import { ProjectApiService } from '../services/project-api.service';
import { ProjectActivitiesTabComponent } from './project-activities-tab.component';

export type ProjectSettingsTab =
  | 'general'
  | 'modules'
  | 'members'
  | 'supervisors'
  | 'versions'
  | 'categories'
  | 'activities';

const VALID_TABS: readonly ProjectSettingsTab[] = [
  'general',
  'modules',
  'members',
  'supervisors',
  'versions',
  'categories',
  'activities',
];

const MODULE_LABEL_KEYS: Record<EnabledModule, string> = {
  work_package_tracking: 'NAV.WORK_PACKAGES',
  gantt: 'NAV.GANTT',
  boards: 'NAV.BOARDS',
  backlogs: 'NAV.BACKLOGS',
  calendar: 'NAV.CALENDAR',
  team_planner: 'NAV.TEAM_PLANNER',
  wiki: 'NAV.WIKI',
  time_and_costs: 'NAV.TIME_COSTS',
};

@Component({
  selector: 'oh-project-settings',
  standalone: true,
  providers: [ConfirmationService],
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    TabsModule,
    TableModule,
    ButtonModule,
    CheckboxModule,
    InputTextModule,
    TextareaModule,
    SelectModule,
    DialogModule,
    ConfirmDialogModule,
    TagModule,
    NotFoundComponent,
    ProjectActivitiesTabComponent,
  ],
  template: `
    <p-confirmdialog />
    @if (notFound()) {
      <oh-not-found />
    } @else if (loading()) {
      <div class="rounded-lg border border-slate-200 bg-white p-6 text-sm text-slate-500">
        {{ 'COMMON.LOADING' | transloco }}
      </div>
    } @else if (project()) {
      <div class="space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h1 class="text-2xl font-bold text-slate-900">
              {{ project()!.name }} — {{ 'PROJECTS.SETTINGS_TITLE' | transloco }}
            </h1>
          </div>
        </div>

        <div class="rounded-lg border border-slate-200 bg-white">
          <p-tabs [value]="activeTab()" (valueChange)="onTabChange($event)">
            <p-tablist>
              <p-tab value="general">{{ 'PROJECTS.TAB_GENERAL' | transloco }}</p-tab>
              <p-tab value="modules">{{ 'PROJECTS.TAB_MODULES' | transloco }}</p-tab>
              <p-tab value="members">{{ 'PROJECTS.TAB_MEMBERS' | transloco }}</p-tab>
              <p-tab value="supervisors">{{ 'PROJECTS.TAB_SUPERVISORS' | transloco }}</p-tab>
              <p-tab value="versions">{{ 'PROJECTS.TAB_VERSIONS' | transloco }}</p-tab>
              <p-tab value="categories">{{ 'PROJECTS.TAB_CATEGORIES' | transloco }}</p-tab>
              <p-tab value="activities">{{ 'PROJECTS.TAB_ACTIVITIES' | transloco }}</p-tab>
            </p-tablist>

            <p-tabpanels>
              <!-- GENERAL TAB -->
              <p-tabpanel value="general">
                <form (ngSubmit)="saveGeneral()" class="max-w-2xl space-y-4 p-2">
                  @if (generalError()) {
                    <div class="rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
                      {{ generalError() }}
                    </div>
                  }
                  <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <div>
                      <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.NAME' | transloco }} *</label>
                      <input type="text" pInputText name="genName" [ngModel]="genName()" (ngModelChange)="genName.set($event)" class="w-full" required />
                    </div>
                    <div>
                      <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.IDENTIFIER' | transloco }} *</label>
                      <input type="text" pInputText name="genIdentifier" [ngModel]="genIdentifier()" (ngModelChange)="genIdentifier.set($event)" class="w-full font-mono text-sm" required />
                    </div>
                    <div>
                      <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.PARENT_PROJECT' | transloco }}</label>
                      <p-select
                        [options]="parentOptions()"
                        optionLabel="label"
                        optionValue="value"
                        [ngModel]="genParentId()"
                        (ngModelChange)="genParentId.set($event)"
                        name="genParentId"
                        [showClear]="true"
                        styleClass="w-full"
                      />
                    </div>
                    <div>
                      <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.STATUS_CODE' | transloco }}</label>
                      <p-select
                        [options]="statusCodeOptions()"
                        optionLabel="label"
                        optionValue="value"
                        [ngModel]="genStatusCode()"
                        (ngModelChange)="genStatusCode.set($event)"
                        name="genStatusCode"
                        [showClear]="true"
                        styleClass="w-full"
                      />
                    </div>
                  </div>
                  <div>
                    <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.STATUS_EXPLANATION' | transloco }}</label>
                    <input type="text" pInputText name="genStatusExplanation" [ngModel]="genStatusExplanation()" (ngModelChange)="genStatusExplanation.set($event)" class="w-full" />
                  </div>
                  <div>
                    <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.DESCRIPTION' | transloco }}</label>
                    <textarea pTextarea rows="3" name="genDescription" [ngModel]="genDescription()" (ngModelChange)="genDescription.set($event)" class="w-full"></textarea>
                  </div>
                  <div class="flex flex-wrap gap-6">
                    <label class="flex items-center gap-2 text-sm">
                      <p-checkbox [binary]="true" [ngModel]="genPublic()" (ngModelChange)="genPublic.set($event)" name="genPublic" />
                      <span>{{ 'PROJECTS.PUBLIC' | transloco }}</span>
                    </label>
                    <label class="flex items-center gap-2 text-sm">
                      <p-checkbox [binary]="true" [ngModel]="genActive()" (ngModelChange)="genActive.set($event)" name="genActive" />
                      <span>{{ 'COMMON.ACTIVE' | transloco }}</span>
                    </label>
                  </div>

                  <div class="flex items-center justify-between pt-2">
                    @if (canEditProject()) {
                      <p-button type="submit" [label]="'COMMON.SAVE' | transloco" [loading]="savingGeneral()" />
                      <p-button
                        type="button"
                        [label]="'PROJECTS.DELETE_PROJECT' | transloco"
                        severity="danger"
                        [outlined]="true"
                        (onClick)="confirmDeleteProject()"
                      />
                    }
                  </div>
                </form>
              </p-tabpanel>

              <!-- MODULES TAB -->
              <p-tabpanel value="modules">
                <div class="max-w-xl space-y-4 p-2">
                  <p class="text-sm text-slate-600">{{ 'PROJECTS.MODULES_HINT' | transloco }}</p>
                  <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    @for (mod of allowedModules; track mod) {
                      <label class="flex items-center gap-2.5 rounded border border-slate-200 p-3 hover:bg-slate-50 cursor-pointer">
                        <p-checkbox
                          [binary]="true"
                          [ngModel]="isModuleEnabled(mod)"
                          (ngModelChange)="toggleModule(mod, $event)"
                          [disabled]="!canSelectModules()"
                        />
                        <span class="text-sm font-medium text-slate-800">{{ moduleLabelKey(mod) | transloco }}</span>
                      </label>
                    }
                  </div>
                  @if (canSelectModules()) {
                    <div class="pt-2">
                      <p-button [label]="'COMMON.SAVE' | transloco" [loading]="savingModules()" (onClick)="saveModules()" />
                    </div>
                  }
                </div>
              </p-tabpanel>

              <!-- MEMBERS TAB -->
              <p-tabpanel value="members">
                <div class="space-y-4 p-2">
                  <div class="flex items-center justify-between">
                    <h2 class="text-base font-semibold text-slate-800">{{ 'PROJECTS.TAB_MEMBERS' | transloco }}</h2>
                    @if (canManageMembers()) {
                      <p-button [label]="'PROJECTS.ADD_MEMBER' | transloco" icon="pi pi-plus" size="small" (onClick)="openAddMember()" />
                    }
                  </div>
                  <p-table [value]="memberships()" styleClass="p-datatable-sm">
                    <ng-template #header>
                      <tr>
                        <th>{{ 'COMMON.NAME' | transloco }}</th>
                        <th>{{ 'PROJECTS.PRINCIPAL_TYPE' | transloco }}</th>
                        <th>{{ 'NAV.ADMIN_ROLES' | transloco }}</th>
                        <th class="text-right">{{ 'COMMON.ACTIONS' | transloco }}</th>
                      </tr>
                    </ng-template>
                    <ng-template #body let-m>
                      <tr>
                        <td class="font-medium text-slate-900">
                          {{ m.user_id ? (m.user_name || m.user_login) : m.group_name }}
                        </td>
                        <td>
                          <p-tag
                            [value]="m.user_id ? ('PROJECTS.USER_PRINCIPAL' | transloco) : ('PROJECTS.GROUP_PRINCIPAL' | transloco)"
                            [severity]="m.user_id ? 'info' : 'secondary'"
                          />
                        </td>
                        <td>
                          <div class="flex flex-wrap gap-1">
                            @for (r of m.roles; track r.role_id) {
                              <p-tag [value]="r.role_name" severity="secondary" />
                            }
                          </div>
                        </td>
                        <td class="text-right">
                          @if (canManageMembers()) {
                            <div class="inline-flex gap-1">
                              <p-button [label]="'COMMON.EDIT' | transloco" [text]="true" size="small" (onClick)="openEditMember(m)" />
                              <p-button [label]="'COMMON.REMOVE' | transloco" [text]="true" severity="danger" size="small" (onClick)="deleteMember(m)" />
                            </div>
                          }
                        </td>
                      </tr>
                    </ng-template>
                    <ng-template #emptymessage>
                      <tr>
                        <td colspan="4" class="py-4 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
                      </tr>
                    </ng-template>
                  </p-table>
                </div>
              </p-tabpanel>

              <!-- SUPERVISORS TAB -->
              <p-tabpanel value="supervisors">
                <div class="space-y-4 p-2">
                  <div class="flex items-center justify-between">
                    <p class="text-sm text-slate-600">{{ 'PROJECTS.SUPERVISORS_HINT' | transloco }}</p>
                    @if (canManageSupervisors()) {
                      <p-button [label]="'PROJECTS.ADD_SUPERVISOR_OVERRIDE' | transloco" icon="pi pi-plus" size="small" (onClick)="openSupervisorDialog()" />
                    }
                  </div>
                  <p-table [value]="supervisorOverrides()" styleClass="p-datatable-sm">
                    <ng-template #header>
                      <tr>
                        <th>{{ 'PROJECTS.MEMBER_USER' | transloco }}</th>
                        <th>{{ 'AUTH.SUPERVISOR' | transloco }}</th>
                        <th class="text-right">{{ 'COMMON.ACTIONS' | transloco }}</th>
                      </tr>
                    </ng-template>
                    <ng-template #body let-ov>
                      <tr>
                        <td>{{ ov.user_login }}</td>
                        <td>{{ ov.supervisor_login }}</td>
                        <td class="text-right">
                          @if (canManageSupervisors()) {
                            <p-button
                              [label]="'COMMON.REMOVE' | transloco"
                              [text]="true"
                              severity="danger"
                              size="small"
                              (onClick)="removeSupervisorOverride(ov)"
                            />
                          }
                        </td>
                      </tr>
                    </ng-template>
                    <ng-template #emptymessage>
                      <tr>
                        <td colspan="3" class="py-4 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
                      </tr>
                    </ng-template>
                  </p-table>
                </div>
              </p-tabpanel>

              <!-- VERSIONS TAB -->
              <p-tabpanel value="versions">
                <div class="space-y-4 p-2">
                  <div class="flex items-center justify-between">
                    <h2 class="text-base font-semibold text-slate-800">{{ 'PROJECTS.TAB_VERSIONS' | transloco }}</h2>
                    @if (canManageVersions()) {
                      <p-button [label]="'PROJECTS.NEW_VERSION' | transloco" icon="pi pi-plus" size="small" (onClick)="openVersionDialog()" />
                    }
                  </div>
                  <p-table [value]="versions()" styleClass="p-datatable-sm">
                    <ng-template #header>
                      <tr>
                        <th>{{ 'COMMON.NAME' | transloco }}</th>
                        <th>{{ 'COMMON.STATUS' | transloco }}</th>
                        <th>{{ 'PROJECTS.VERSION_SHARING' | transloco }}</th>
                        <th>{{ 'WP.START_DATE' | transloco }}</th>
                        <th>{{ 'WP.DUE_DATE' | transloco }}</th>
                        <th class="text-right">{{ 'COMMON.ACTIONS' | transloco }}</th>
                      </tr>
                    </ng-template>
                    <ng-template #body let-v>
                      <tr>
                        <td class="font-medium text-slate-900">{{ v.name }}</td>
                        <td><p-tag [value]="v.status" [severity]="v.status === 'open' ? 'success' : 'secondary'" /></td>
                        <td class="text-xs text-slate-600">{{ v.sharing }}</td>
                        <td class="text-xs text-slate-600">{{ v.start_date || '—' }}</td>
                        <td class="text-xs text-slate-600">{{ v.effective_date || '—' }}</td>
                        <td class="text-right">
                          @if (canManageVersions()) {
                            <div class="inline-flex gap-1">
                              <p-button [label]="'COMMON.EDIT' | transloco" [text]="true" size="small" (onClick)="openVersionDialog(v)" />
                              <p-button [label]="'COMMON.DELETE' | transloco" [text]="true" severity="danger" size="small" (onClick)="deleteVersion(v)" />
                            </div>
                          }
                        </td>
                      </tr>
                    </ng-template>
                    <ng-template #emptymessage>
                      <tr>
                        <td colspan="6" class="py-4 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
                      </tr>
                    </ng-template>
                  </p-table>
                </div>
              </p-tabpanel>

              <!-- CATEGORIES TAB -->
              <p-tabpanel value="categories">
                <div class="space-y-4 p-2">
                  <div class="flex items-center justify-between">
                    <h2 class="text-base font-semibold text-slate-800">{{ 'PROJECTS.TAB_CATEGORIES' | transloco }}</h2>
                    @if (canManageCategories()) {
                      <p-button [label]="'PROJECTS.NEW_CATEGORY' | transloco" icon="pi pi-plus" size="small" (onClick)="openCategoryDialog()" />
                    }
                  </div>
                  <p-table [value]="categories()" styleClass="p-datatable-sm">
                    <ng-template #header>
                      <tr>
                        <th>{{ 'COMMON.NAME' | transloco }}</th>
                        <th>{{ 'PROJECTS.DEFAULT_ASSIGNEE' | transloco }}</th>
                        <th class="text-right">{{ 'COMMON.ACTIONS' | transloco }}</th>
                      </tr>
                    </ng-template>
                    <ng-template #body let-c>
                      <tr>
                        <td class="font-medium text-slate-900">{{ c.name }}</td>
                        <td class="text-sm text-slate-600">{{ resolveUserLabel(c.assigned_to_id) }}</td>
                        <td class="text-right">
                          @if (canManageCategories()) {
                            <div class="inline-flex gap-1">
                              <p-button [label]="'COMMON.EDIT' | transloco" [text]="true" size="small" (onClick)="openCategoryDialog(c)" />
                              <p-button [label]="'COMMON.DELETE' | transloco" [text]="true" severity="danger" size="small" (onClick)="deleteCategory(c)" />
                            </div>
                          }
                        </td>
                      </tr>
                    </ng-template>
                    <ng-template #emptymessage>
                      <tr>
                        <td colspan="3" class="py-4 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
                      </tr>
                    </ng-template>
                  </p-table>
                </div>
              </p-tabpanel>

              <!-- ACTIVITIES TAB -->
              <p-tabpanel value="activities">
                <oh-project-activities-tab
                  [projectId]="project()!.id"
                  [canEdit]="canManageActivities()"
                />
              </p-tabpanel>
            </p-tabpanels>
          </p-tabs>
        </div>

        <!-- Member Dialog -->
        <p-dialog [visible]="memberDialogOpen()" (visibleChange)="memberDialogOpen.set($event)" [modal]="true" [header]="editingMembership() ? ('COMMON.EDIT' | transloco) : ('PROJECTS.ADD_MEMBER' | transloco)" styleClass="w-full max-w-md">
          <div class="space-y-4">
            @if (!editingMembership()) {
              <div class="flex gap-4">
                <label class="flex items-center gap-1.5 text-sm cursor-pointer">
                  <input type="radio" name="principalKind" value="user" [ngModel]="memberKind()" (ngModelChange)="memberKind.set($event)" />
                  <span>{{ 'PROJECTS.USER_PRINCIPAL' | transloco }}</span>
                </label>
                <label class="flex items-center gap-1.5 text-sm cursor-pointer">
                  <input type="radio" name="principalKind" value="group" [ngModel]="memberKind()" (ngModelChange)="memberKind.set($event)" />
                  <span>{{ 'PROJECTS.GROUP_PRINCIPAL' | transloco }}</span>
                </label>
              </div>
              @if (memberKind() === 'user') {
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.USER_PRINCIPAL' | transloco }}</label>
                  <p-select [options]="userOptions()" optionLabel="label" optionValue="value" [ngModel]="memberUserId()" (ngModelChange)="memberUserId.set($event)" [filter]="true" styleClass="w-full" appendTo="body" />
                </div>
              } @else {
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.GROUP_PRINCIPAL' | transloco }}</label>
                  <p-select [options]="groupOptions()" optionLabel="label" optionValue="value" [ngModel]="memberGroupId()" (ngModelChange)="memberGroupId.set($event)" [filter]="true" styleClass="w-full" appendTo="body" />
                </div>
              }
            }

            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'NAV.ADMIN_ROLES' | transloco }} *</label>
              <div class="max-h-48 space-y-1.5 overflow-y-auto rounded border border-slate-200 p-2">
                @for (r of metadata.roles(); track r.id) {
                  <label class="flex items-center gap-2 text-sm cursor-pointer">
                    <p-checkbox [binary]="true" [ngModel]="memberRoleIds().includes(r.id)" (ngModelChange)="toggleMemberRole(r.id, $event)" />
                    <span>{{ r.name }}</span>
                  </label>
                }
              </div>
            </div>

            <div class="flex justify-end gap-2">
              <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="memberDialogOpen.set(false)" />
              <p-button [label]="'COMMON.SAVE' | transloco" (onClick)="saveMember()" [disabled]="!canSubmitMember()" />
            </div>
          </div>
        </p-dialog>

        <!-- Supervisor Override Dialog -->
        <p-dialog [visible]="supDialogOpen()" (visibleChange)="supDialogOpen.set($event)" [modal]="true" [header]="'PROJECTS.ADD_SUPERVISOR_OVERRIDE' | transloco" styleClass="w-full max-w-md">
          <div class="space-y-4">
            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.MEMBER_USER' | transloco }}</label>
              <p-select [options]="userOptions()" optionLabel="label" optionValue="value" [ngModel]="supUserId()" (ngModelChange)="supUserId.set($event)" [filter]="true" styleClass="w-full" appendTo="body" />
            </div>
            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'AUTH.SUPERVISOR' | transloco }}</label>
              <p-select [options]="userOptions()" optionLabel="label" optionValue="value" [ngModel]="supSupervisorId()" (ngModelChange)="supSupervisorId.set($event)" [filter]="true" styleClass="w-full" appendTo="body" />
            </div>
            <div class="flex justify-end gap-2">
              <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="supDialogOpen.set(false)" />
              <p-button [label]="'COMMON.SAVE' | transloco" (onClick)="saveSupervisorOverride()" [disabled]="!supUserId() || !supSupervisorId()" />
            </div>
          </div>
        </p-dialog>

        <!-- Version Dialog -->
        <p-dialog [visible]="versionDialogOpen()" (visibleChange)="versionDialogOpen.set($event)" [modal]="true" [header]="editingVersion() ? ('COMMON.EDIT' | transloco) : ('PROJECTS.NEW_VERSION' | transloco)" styleClass="w-full max-w-md">
          <div class="space-y-3">
            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.NAME' | transloco }} *</label>
              <input type="text" pInputText [ngModel]="verName()" (ngModelChange)="verName.set($event)" class="w-full" />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.STATUS' | transloco }}</label>
                <p-select [options]="versionStatusOptions" [ngModel]="verStatus()" (ngModelChange)="verStatus.set($event)" styleClass="w-full" appendTo="body" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.VERSION_SHARING' | transloco }}</label>
                <p-select [options]="versionSharingOptions" [ngModel]="verSharing()" (ngModelChange)="verSharing.set($event)" styleClass="w-full" appendTo="body" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'WP.START_DATE' | transloco }}</label>
                <input type="date" pInputText [ngModel]="verStartDate()" (ngModelChange)="verStartDate.set($event)" class="w-full" />
              </div>
              <div>
                <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'WP.DUE_DATE' | transloco }}</label>
                <input type="date" pInputText [ngModel]="verEffectiveDate()" (ngModelChange)="verEffectiveDate.set($event)" class="w-full" />
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.DESCRIPTION' | transloco }}</label>
              <textarea pTextarea rows="2" [ngModel]="verDescription()" (ngModelChange)="verDescription.set($event)" class="w-full"></textarea>
            </div>
            <div class="flex justify-end gap-2 pt-2">
              <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="versionDialogOpen.set(false)" />
              <p-button [label]="'COMMON.SAVE' | transloco" (onClick)="saveVersion()" [disabled]="!verName().trim()" />
            </div>
          </div>
        </p-dialog>

        <!-- Category Dialog -->
        <p-dialog [visible]="catDialogOpen()" (visibleChange)="catDialogOpen.set($event)" [modal]="true" [header]="editingCategory() ? ('COMMON.EDIT' | transloco) : ('PROJECTS.NEW_CATEGORY' | transloco)" styleClass="w-full max-w-md">
          <div class="space-y-3">
            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.NAME' | transloco }} *</label>
              <input type="text" pInputText [ngModel]="catName()" (ngModelChange)="catName.set($event)" class="w-full" />
            </div>
            <div>
              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'PROJECTS.DEFAULT_ASSIGNEE' | transloco }}</label>
              <p-select [options]="userOptions()" optionLabel="label" optionValue="value" [ngModel]="catAssignedToId()" (ngModelChange)="catAssignedToId.set($event)" [showClear]="true" [filter]="true" styleClass="w-full" appendTo="body" />
            </div>
            <div class="flex justify-end gap-2 pt-2">
              <p-button [label]="'COMMON.CANCEL' | transloco" severity="secondary" [text]="true" (onClick)="catDialogOpen.set(false)" />
              <p-button [label]="'COMMON.SAVE' | transloco" (onClick)="saveCategory()" [disabled]="!catName().trim()" />
            </div>
          </div>
        </p-dialog>
      </div>
    }
  `,
})
export class ProjectSettingsComponent implements OnInit, OnDestroy {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly projectApi = inject(ProjectApiService);
  readonly projectCtx = inject(ProjectContextService);
  readonly metadata = inject(MetadataService);
  private readonly messageService = inject(MessageService);
  private readonly confirmationService = inject(ConfirmationService);
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly allowedModules = ALLOWED_MODULES;
  readonly versionStatusOptions: VersionStatus[] = ['open', 'locked', 'closed'];
  readonly versionSharingOptions: VersionSharing[] = ['none', 'descendants', 'hierarchy', 'tree', 'system'];

  readonly project = signal<ProjectDto | null>(null);
  readonly loading = signal(true);
  readonly notFound = signal(false);
  readonly activeTab = signal<ProjectSettingsTab>('general');

  // General form
  readonly genName = signal('');
  readonly genIdentifier = signal('');
  readonly genDescription = signal('');
  readonly genParentId = signal<number | null>(null);
  readonly genPublic = signal(false);
  readonly genActive = signal(true);
  readonly genStatusCode = signal<ProjectStatusCode | null>(null);
  readonly genStatusExplanation = signal('');
  readonly savingGeneral = signal(false);
  readonly generalError = signal<string | null>(null);

  // Modules
  readonly selectedModules = signal<EnabledModule[]>([]);
  readonly savingModules = signal(false);

  // Sub-resources
  readonly memberships = signal<ProjectMembershipDto[]>([]);
  readonly supervisorOverrides = signal<ProjectSupervisorOverrideDto[]>([]);
  readonly versions = signal<VersionDto[]>([]);
  readonly categories = signal<CategoryDto[]>([]);

  // Member dialog
  readonly memberDialogOpen = signal(false);
  readonly editingMembership = signal<ProjectMembershipDto | null>(null);
  readonly memberKind = signal<'user' | 'group'>('user');
  readonly memberUserId = signal<number | null>(null);
  readonly memberGroupId = signal<number | null>(null);
  readonly memberRoleIds = signal<number[]>([]);

  // Supervisor dialog
  readonly supDialogOpen = signal(false);
  readonly supUserId = signal<number | null>(null);
  readonly supSupervisorId = signal<number | null>(null);

  // Version dialog
  readonly versionDialogOpen = signal(false);
  readonly editingVersion = signal<VersionDto | null>(null);
  readonly verName = signal('');
  readonly verDescription = signal('');
  readonly verStartDate = signal('');
  readonly verEffectiveDate = signal('');
  readonly verStatus = signal<VersionStatus>('open');
  readonly verSharing = signal<VersionSharing>('none');

  // Category dialog
  readonly catDialogOpen = signal(false);
  readonly editingCategory = signal<CategoryDto | null>(null);
  readonly catName = signal('');
  readonly catAssignedToId = signal<number | null>(null);

  readonly canEditProject = computed(() => this.projectCtx.hasPermission('edit_project'));
  readonly canSelectModules = computed(() => this.projectCtx.hasPermission('select_project_modules'));
  readonly canManageMembers = computed(() => this.projectCtx.hasPermission('manage_members'));
  readonly canManageSupervisors = computed(() => this.projectCtx.hasPermission('manage_project_supervisors'));
  readonly canManageVersions = computed(() => this.projectCtx.hasPermission('manage_versions'));
  readonly canManageCategories = computed(() => this.projectCtx.hasPermission('manage_categories'));
  readonly canManageActivities = computed(
    () =>
      this.projectCtx.hasPermission('manage_project_activities') ||
      this.projectCtx.hasPermission('edit_project'),
  );
  readonly canSubmitMember = computed(() => {
    if (this.memberRoleIds().length === 0) {
      return false;
    }
    if (this.editingMembership()) {
      return true;
    }
    return this.memberKind() === 'user'
      ? this.memberUserId() !== null
      : this.memberGroupId() !== null;
  });

  readonly parentOptions = computed(() => {
    const pid = this.project()?.id;
    return this.projectCtx
      .projects()
      .filter((p) => p.id !== pid)
      .map((p) => ({ label: p.name, value: p.id }));
  });

  readonly statusCodeOptions = computed(() => {
    this.activeTranslations();
    return PROJECT_STATUS_CODES.map((code) => ({
      label: this.transloco.translate(`PROJECTS.STATUS_${code.toUpperCase()}`),
      value: code,
    }));
  });

  readonly userOptions = computed(() =>
    this.metadata.users().map((u) => ({
      label: this.metadata.userDisplayName(u),
      value: u.id,
    })),
  );

  readonly groupOptions = computed(() =>
    this.metadata.groups().map((g) => ({ label: g.name, value: g.id })),
  );

  private routeSub?: Subscription;
  private loadedIdentifier: string | null = null;

  ngOnInit(): void {
    void this.metadata.ensureLoaded();
    this.routeSub = this.route.paramMap.subscribe((pm) => {
      const ident = pm.get('identifier');
      const tabParam = pm.get('tab') as ProjectSettingsTab | null;
      if (!tabParam) {
        if (ident) {
          void this.router.navigate(['/projects', ident, 'settings', 'general'], { replaceUrl: true });
        }
        return;
      }
      const tab: ProjectSettingsTab = VALID_TABS.includes(tabParam) ? tabParam : 'general';
      this.activeTab.set(tab);
      if (ident && ident !== this.loadedIdentifier) {
        this.loadedIdentifier = ident;
        void this.loadAll(ident);
      }
    });
  }

  ngOnDestroy(): void {
    this.routeSub?.unsubscribe();
  }

  onTabChange(value: string | number | undefined): void {
    const tab = String(value ?? 'general') as ProjectSettingsTab;
    if (!VALID_TABS.includes(tab) || !this.project()) {
      return;
    }
    this.activeTab.set(tab);
    void this.router.navigate(['/projects', this.project()!.identifier, 'settings', tab]);
  }

  moduleLabelKey(mod: EnabledModule): string {
    return MODULE_LABEL_KEYS[mod];
  }

  isModuleEnabled(mod: EnabledModule): boolean {
    return this.selectedModules().includes(mod);
  }

  toggleModule(mod: EnabledModule, checked: boolean): void {
    this.selectedModules.update((curr) => {
      const set = new Set(curr);
      if (checked) {
        set.add(mod);
      } else {
        set.delete(mod);
      }
      return Array.from(set);
    });
  }

  resolveUserLabel(userId: number | null): string {
    if (!userId) {
      return '—';
    }
    const u = this.metadata.findUser(userId);
    return u ? this.metadata.userDisplayName(u) : `#${userId}`;
  }

  private async loadAll(identifier: string): Promise<void> {
    this.loading.set(true);
    this.notFound.set(false);
    try {
      const proj = await this.projectCtx.loadProject(identifier, true);
      if (!proj) {
        this.project.set(null);
        this.notFound.set(true);
        return;
      }
      this.syncProjectForms(proj);

      const [members, overrides, vers, cats] = await Promise.all([
        firstValueFrom(this.projectApi.listMemberships(proj.id).pipe(catchError(() => of([])))),
        firstValueFrom(this.projectApi.listSupervisorOverrides(proj.id).pipe(catchError(() => of([])))),
        firstValueFrom(this.projectApi.listVersions(proj.id).pipe(catchError(() => of([])))),
        firstValueFrom(this.projectApi.listCategories(proj.id).pipe(catchError(() => of([])))),
      ]);
      this.memberships.set(members);
      this.supervisorOverrides.set(overrides);
      this.versions.set(vers);
      this.categories.set(cats);
    } finally {
      this.loading.set(false);
    }
  }

  private syncProjectForms(proj: ProjectDto): void {
    this.project.set(proj);
    this.genName.set(proj.name);
    this.genIdentifier.set(proj.identifier);
    this.genDescription.set(proj.description ?? '');
    this.genParentId.set(proj.parent_id);
    this.genPublic.set(proj.public);
    this.genActive.set(proj.active);
    this.genStatusCode.set((proj.status_code as ProjectStatusCode | null) ?? null);
    this.genStatusExplanation.set(proj.status_explanation ?? '');
    this.selectedModules.set([...proj.enabled_modules]);
  }

  async saveGeneral(): Promise<void> {
    const proj = this.project();
    if (!proj || this.savingGeneral()) {
      return;
    }
    this.savingGeneral.set(true);
    this.generalError.set(null);
    try {
      const updated = await firstValueFrom(
        this.projectApi.updateProject(proj.id, {
          name: this.genName().trim(),
          identifier: this.genIdentifier().trim(),
          description: this.genDescription().trim() || null,
          parent_id: this.genParentId(),
          public: this.genPublic(),
          active: this.genActive(),
          status_code: this.genStatusCode(),
          status_explanation: this.genStatusExplanation().trim() || null,
        }),
      );
      this.syncProjectForms(updated);
      this.projectCtx.setCurrentProject(updated);
      this.loadedIdentifier = updated.identifier;
      this.toastSaved();
      if (updated.identifier !== proj.identifier) {
        void this.router.navigate(['/projects', updated.identifier, 'settings', this.activeTab()], {
          replaceUrl: true,
        });
      }
    } catch (err) {
      this.generalError.set(extractApiErrorMessage(err));
    } finally {
      this.savingGeneral.set(false);
    }
  }

  confirmDeleteProject(): void {
    const proj = this.project();
    if (!proj) {
      return;
    }
    this.confirmationService.confirm({
      message: this.transloco.translate('COMMON.CONFIRM_DELETE'),
      accept: async () => {
        try {
          await firstValueFrom(this.projectApi.deleteProject(proj.id));
          await this.projectCtx.loadProjects();
          this.messageService.add({
            severity: 'success',
            summary: this.transloco.translate('COMMON.DELETED_SUCCESS'),
          });
          void this.router.navigate(['/projects']);
        } catch (err) {
          this.toastError(err);
        }
      },
    });
  }

  async saveModules(): Promise<void> {
    const proj = this.project();
    if (!proj || this.savingModules()) {
      return;
    }
    this.savingModules.set(true);
    try {
      const res = await firstValueFrom(this.projectApi.updateModules(proj.id, this.selectedModules()));
      this.selectedModules.set([...res.enabled_modules]);
      this.project.set({ ...proj, enabled_modules: res.enabled_modules });
      this.projectCtx.updateCurrentModules(res.enabled_modules);
      this.toastSaved();
    } catch (err) {
      this.toastError(err);
    } finally {
      this.savingModules.set(false);
    }
  }

  openAddMember(): void {
    this.editingMembership.set(null);
    this.memberKind.set('user');
    this.memberUserId.set(null);
    this.memberGroupId.set(null);
    this.memberRoleIds.set([]);
    this.memberDialogOpen.set(true);
  }

  openEditMember(m: ProjectMembershipDto): void {
    this.editingMembership.set(m);
    this.memberRoleIds.set(m.roles.map((r) => r.role_id));
    this.memberDialogOpen.set(true);
  }

  toggleMemberRole(roleId: number, checked: boolean): void {
    this.memberRoleIds.update((curr) => {
      const set = new Set(curr);
      if (checked) {
        set.add(roleId);
      } else {
        set.delete(roleId);
      }
      return Array.from(set);
    });
  }

  async saveMember(): Promise<void> {
    const proj = this.project();
    if (!proj || !this.canSubmitMember()) {
      return;
    }
    try {
      const editing = this.editingMembership();
      if (editing) {
        await firstValueFrom(
          this.projectApi.updateMembership(proj.id, editing.id, { role_ids: this.memberRoleIds() }),
        );
      } else {
        await firstValueFrom(
          this.projectApi.createMembership(proj.id, {
            user_id: this.memberKind() === 'user' ? this.memberUserId() : undefined,
            group_id: this.memberKind() === 'group' ? this.memberGroupId() : undefined,
            role_ids: this.memberRoleIds(),
          }),
        );
      }
      this.memberDialogOpen.set(false);
      this.memberships.set(await firstValueFrom(this.projectApi.listMemberships(proj.id)));
      this.toastSaved();
    } catch (err) {
      this.toastError(err);
    }
  }

  async deleteMember(m: ProjectMembershipDto): Promise<void> {
    const proj = this.project();
    if (!proj) {
      return;
    }
    try {
      await firstValueFrom(this.projectApi.deleteMembership(proj.id, m.id));
      this.memberships.update((list) => list.filter((x) => x.id !== m.id));
    } catch (err) {
      this.toastError(err);
    }
  }

  openSupervisorDialog(): void {
    this.supUserId.set(null);
    this.supSupervisorId.set(null);
    this.supDialogOpen.set(true);
  }

  async saveSupervisorOverride(): Promise<void> {
    const proj = this.project();
    const uid = this.supUserId();
    const sid = this.supSupervisorId();
    if (!proj || !uid || !sid) {
      return;
    }
    try {
      await firstValueFrom(
        this.projectApi.upsertSupervisorOverride(proj.id, { user_id: uid, supervisor_user_id: sid }),
      );
      this.supDialogOpen.set(false);
      this.supervisorOverrides.set(await firstValueFrom(this.projectApi.listSupervisorOverrides(proj.id)));
      this.toastSaved();
    } catch (err) {
      this.toastError(err);
    }
  }

  async removeSupervisorOverride(ov: ProjectSupervisorOverrideDto): Promise<void> {
    const proj = this.project();
    if (!proj) {
      return;
    }
    try {
      await firstValueFrom(this.projectApi.deleteSupervisorOverride(proj.id, ov.user_id));
      this.supervisorOverrides.update((list) => list.filter((x) => x.user_id !== ov.user_id));
    } catch (err) {
      this.toastError(err);
    }
  }

  openVersionDialog(v?: VersionDto): void {
    this.editingVersion.set(v ?? null);
    this.verName.set(v?.name ?? '');
    this.verDescription.set(v?.description ?? '');
    this.verStartDate.set(v?.start_date ?? '');
    this.verEffectiveDate.set(v?.effective_date ?? '');
    this.verStatus.set(v?.status ?? 'open');
    this.verSharing.set(v?.sharing ?? 'none');
    this.versionDialogOpen.set(true);
  }

  async saveVersion(): Promise<void> {
    const proj = this.project();
    if (!proj || !this.verName().trim()) {
      return;
    }
    try {
      const editing = this.editingVersion();
      const body = {
        name: this.verName().trim(),
        description: this.verDescription().trim() || null,
        start_date: this.verStartDate().trim() || null,
        effective_date: this.verEffectiveDate().trim() || null,
        status: this.verStatus(),
        sharing: this.verSharing(),
      };
      if (editing) {
        await firstValueFrom(this.projectApi.updateVersion(proj.id, editing.id, body));
      } else {
        await firstValueFrom(this.projectApi.createVersion(proj.id, body));
      }
      this.versionDialogOpen.set(false);
      this.versions.set(await firstValueFrom(this.projectApi.listVersions(proj.id)));
      this.toastSaved();
    } catch (err) {
      this.toastError(err);
    }
  }

  async deleteVersion(v: VersionDto): Promise<void> {
    const proj = this.project();
    if (!proj) {
      return;
    }
    try {
      await firstValueFrom(this.projectApi.deleteVersion(proj.id, v.id));
      this.versions.update((list) => list.filter((x) => x.id !== v.id));
    } catch (err) {
      this.toastError(err);
    }
  }

  openCategoryDialog(c?: CategoryDto): void {
    this.editingCategory.set(c ?? null);
    this.catName.set(c?.name ?? '');
    this.catAssignedToId.set(c?.assigned_to_id ?? null);
    this.catDialogOpen.set(true);
  }

  async saveCategory(): Promise<void> {
    const proj = this.project();
    if (!proj || !this.catName().trim()) {
      return;
    }
    try {
      const editing = this.editingCategory();
      const body = {
        name: this.catName().trim(),
        assigned_to_id: this.catAssignedToId(),
      };
      if (editing) {
        await firstValueFrom(this.projectApi.updateCategory(proj.id, editing.id, body));
      } else {
        await firstValueFrom(this.projectApi.createCategory(proj.id, body));
      }
      this.catDialogOpen.set(false);
      this.categories.set(await firstValueFrom(this.projectApi.listCategories(proj.id)));
      this.toastSaved();
    } catch (err) {
      this.toastError(err);
    }
  }

  async deleteCategory(c: CategoryDto): Promise<void> {
    const proj = this.project();
    if (!proj) {
      return;
    }
    try {
      await firstValueFrom(this.projectApi.deleteCategory(proj.id, c.id));
      this.categories.update((list) => list.filter((x) => x.id !== c.id));
    } catch (err) {
      this.toastError(err);
    }
  }

  private toastSaved(): void {
    this.messageService.add({
      severity: 'success',
      summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
    });
  }

  private toastError(err: unknown): void {
    this.messageService.add({
      severity: 'error',
      summary: this.transloco.translate('ERRORS.UNEXPECTED'),
      detail: extractApiErrorMessage(err),
    });
  }
}
