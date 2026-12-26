import { CommonModule } from '@angular/common';
import {
  Component,
  computed,
  DestroyRef,
  inject,
  OnDestroy,
  OnInit,
  signal,
} from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputNumberModule } from '@openng/optimus-ui/inputnumber';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TabsModule } from '@openng/optimus-ui/tabs';
import { TagModule } from '@openng/optimus-ui/tag';
import { catchError, firstValueFrom, of, Subscription } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import { ProjectDto, WorkPackageDto, WorkPackageListResponse } from '../../core/models/shell.models';
import {
  CostEntryDto,
  CostRateDto,
  CostTypeDto,
  HourlyRateDto,
  TimeCostReportResponseDto,
  TimeEntryActivityDto,
  TimeEntryDto,
} from '../../core/models/time-costs.models';
import { ApiClientService } from '../../core/services/api-client.service';
import { MetadataService } from '../../core/services/metadata.service';
import { ProjectContextService } from '../../core/services/project-context.service';
import { ModuleDisabledStateComponent } from '../../shared/components/module-disabled-state.component';
import {
  extractBlobErrorMessage,
  triggerBlobDownload,
} from '../../shared/utils/file-download.util';
import { NotFoundComponent } from '../errors/not-found.component';
import { TimeCostsApiService } from './services/time-costs-api.service';

export function formatLocalDateIso(d: Date = new Date()): string {
  const year = d.getFullYear();
  const month = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

function todayIso(): string {
  return formatLocalDateIso();
}

@Component({
  selector: 'oh-time-costs-page',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    TabsModule,
    TableModule,
    ButtonModule,
    InputTextModule,
    InputNumberModule,
    SelectModule,
    TagModule,
    ModuleDisabledStateComponent,
    NotFoundComponent,
  ],
  template: `
    @if (notFound()) {
      <oh-not-found />
    } @else if (loadingProject()) {
      <div class="rounded-lg border border-slate-200 bg-white p-6 text-sm text-slate-500">
        {{ 'COMMON.LOADING' | transloco }}
      </div>
    } @else if (project() && !timeModuleEnabled()) {
      <oh-module-disabled-state [project]="project()" moduleKey="NAV.TIME_COSTS" />
    } @else {
      <div class="space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 class="text-2xl font-bold text-slate-900">
              {{ 'TIME_COSTS.TITLE' | transloco }}
              @if (project()) {
                <span class="ml-2 text-base font-normal text-slate-500">— {{ project()!.name }}</span>
              }
            </h1>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <p-button
              size="small"
              severity="secondary"
              [outlined]="true"
              icon="pi pi-download"
              data-testid="time-costs-export-csv-btn"
              [label]="'COMMON.EXPORT_CSV' | transloco"
              [loading]="exportingFormat() === 'csv'"
              [disabled]="exportingFormat() !== null"
              (onClick)="exportTimeCosts('csv')"
            />
            <p-button
              size="small"
              severity="secondary"
              [outlined]="true"
              icon="pi pi-file-excel"
              data-testid="time-costs-export-xlsx-btn"
              [label]="'COMMON.EXPORT_XLSX' | transloco"
              [loading]="exportingFormat() === 'xlsx'"
              [disabled]="exportingFormat() !== null"
              (onClick)="exportTimeCosts('xlsx')"
            />
            @if (activeTimer()) {
              <div class="flex items-center gap-3 rounded-lg border border-amber-300 bg-amber-50 px-3 py-1.5 text-xs">
                <span class="font-semibold text-amber-900">
                  {{ 'TIME_COSTS.TIMER_RUNNING' | transloco }}: {{ timerElapsedDisplay() }}
                </span>
                <p-button
                  size="small"
                  severity="warn"
                  [label]="'TIME_COSTS.TIMER_STOP' | transloco"
                  (onClick)="toggleTimer()"
                />
              </div>
            }
          </div>
        </div>

        @if (errorMsg()) {
          <div class="rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
            {{ errorMsg() }}
          </div>
        }

        <div class="rounded-lg border border-slate-200 bg-white">
          <p-tabs [value]="activeTab()" (valueChange)="onTabChange($event)">
            <p-tablist>
              <p-tab value="entries">{{ 'TIME_COSTS.ENTRIES_TAB' | transloco }}</p-tab>
              <p-tab value="report">{{ 'TIME_COSTS.REPORT_TAB' | transloco }}</p-tab>
              @if (canViewRatesTab()) {
                <p-tab value="rates">{{ 'TIME_COSTS.RATES_TAB' | transloco }}</p-tab>
              }
            </p-tablist>

            <p-tabpanels>
              <!-- TAB 1: LOG & ENTRIES -->
              <p-tabpanel value="entries">
                <div class="space-y-6 p-2">
                  <div class="grid grid-cols-1 gap-6 xl:grid-cols-2">
                    <!-- Log Time Form -->
                    <form
                      data-testid="time-entry-form"
                      (ngSubmit)="submitTimeEntry()"
                      class="rounded-lg border border-slate-200 bg-slate-50/50 p-4 space-y-3"
                    >
                      <div class="flex items-center justify-between">
                        <h2 class="text-base font-semibold text-slate-800">
                          {{ 'TIME_COSTS.LOG_TIME' | transloco }}
                        </h2>
                        <p-button
                          size="small"
                          [severity]="activeTimer() ? 'warn' : 'secondary'"
                          [icon]="activeTimer() ? 'pi pi-stop' : 'pi pi-play'"
                          [label]="(activeTimer() ? 'TIME_COSTS.TIMER_STOP' : 'TIME_COSTS.TIMER_START') | transloco"
                          data-testid="time-entry-timer-toggle"
                          (onClick)="toggleTimer()"
                        />
                      </div>

                      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
                        @if (!project()) {
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">
                              {{ 'COMMON.PROJECT' | transloco }} *
                            </label>
                            <p-select
                              [options]="projectOptions()"
                              optionLabel="label"
                              optionValue="value"
                              [ngModel]="teProjectId()"
                              (ngModelChange)="onFormProjectChange($event)"
                              name="teProjectId"
                              styleClass="w-full"
                            />
                          </div>
                        }
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.ACTIVITY' | transloco }} *
                          </label>
                          <p-select
                            [options]="activityOptions()"
                            optionLabel="label"
                            optionValue="value"
                            [ngModel]="teActivityId()"
                            (ngModelChange)="teActivityId.set($event)"
                            name="teActivityId"
                            styleClass="w-full"
                          />
                        </div>
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'NAV.WORK_PACKAGES' | transloco }}
                          </label>
                          <p-select
                            [options]="wpOptions()"
                            optionLabel="label"
                            optionValue="value"
                            [ngModel]="teWorkPackageId()"
                            (ngModelChange)="teWorkPackageId.set($event)"
                            [showClear]="true"
                            [filter]="true"
                            name="teWpId"
                            styleClass="w-full"
                          />
                        </div>
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.SPENT_ON' | transloco }} *
                          </label>
                          <input
                            type="date"
                            pInputText
                            name="teSpentOn"
                            [ngModel]="teSpentOn()"
                            (ngModelChange)="teSpentOn.set($event)"
                            class="w-full"
                            required
                          />
                        </div>
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.HOURS' | transloco }} *
                          </label>
                          <input
                            type="number"
                            step="0.25"
                            min="0.01"
                            max="1000"
                            pInputText
                            data-testid="time-entry-hours-input"
                            name="teHours"
                            [ngModel]="teHours()"
                            (ngModelChange)="teHours.set($event === '' ? null : +$event)"
                            class="w-full"
                            required
                          />
                        </div>
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.COMMENTS' | transloco }}
                          </label>
                          <input
                            type="text"
                            pInputText
                            name="teComments"
                            [ngModel]="teComments()"
                            (ngModelChange)="teComments.set($event)"
                            class="w-full"
                          />
                        </div>
                      </div>

                      <div class="flex justify-end">
                        <button
                          type="submit"
                          pButton
                          size="small"
                          [disabled]="!canSubmitTime() || savingTime()"
                          data-testid="time-entry-submit-btn"
                        >
                          {{ 'TIME_COSTS.LOG_TIME' | transloco }}
                        </button>
                      </div>
                    </form>

                    <!-- Log Cost Form -->
                    <form
                      data-testid="cost-entry-form"
                      (ngSubmit)="submitCostEntry()"
                      class="rounded-lg border border-slate-200 bg-slate-50/50 p-4 space-y-3"
                    >
                      <h2 class="text-base font-semibold text-slate-800">
                        {{ 'TIME_COSTS.LOG_COST' | transloco }}
                      </h2>
                      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
                        @if (!project()) {
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">
                              {{ 'COMMON.PROJECT' | transloco }} *
                            </label>
                            <p-select
                              [options]="projectOptions()"
                              optionLabel="label"
                              optionValue="value"
                              [ngModel]="ceProjectId()"
                              (ngModelChange)="ceProjectId.set($event)"
                              name="ceProjectId"
                              styleClass="w-full"
                            />
                          </div>
                        }
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.COST_TYPE' | transloco }} *
                          </label>
                          <p-select
                            [options]="costTypeOptions()"
                            optionLabel="label"
                            optionValue="value"
                            [ngModel]="ceCostTypeId()"
                            (ngModelChange)="ceCostTypeId.set($event)"
                            name="ceCostTypeId"
                            styleClass="w-full"
                          />
                        </div>
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.UNITS' | transloco }} *
                          </label>
                          <input
                            type="number"
                            step="0.5"
                            min="0.01"
                            pInputText
                            data-testid="cost-entry-units-input"
                            name="ceUnits"
                            [ngModel]="ceUnits()"
                            (ngModelChange)="ceUnits.set($event === '' ? null : +$event)"
                            class="w-full"
                            required
                          />
                        </div>
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.SPENT_ON' | transloco }} *
                          </label>
                          <input
                            type="date"
                            pInputText
                            name="ceSpentOn"
                            [ngModel]="ceSpentOn()"
                            (ngModelChange)="ceSpentOn.set($event)"
                            class="w-full"
                            required
                          />
                        </div>
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.OVERRIDDEN_COSTS' | transloco }}
                          </label>
                          <input
                            type="number"
                            step="0.01"
                            min="0"
                            pInputText
                            name="ceOverride"
                            [ngModel]="ceOverridden()"
                            (ngModelChange)="ceOverridden.set($event === '' ? null : +$event)"
                            class="w-full"
                          />
                        </div>
                        <div>
                          <label class="mb-1 block text-xs font-semibold text-slate-700">
                            {{ 'TIME_COSTS.COMMENTS' | transloco }}
                          </label>
                          <input
                            type="text"
                            pInputText
                            name="ceComments"
                            [ngModel]="ceComments()"
                            (ngModelChange)="ceComments.set($event)"
                            class="w-full"
                          />
                        </div>
                      </div>
                      <div class="flex justify-end">
                        <button
                          type="submit"
                          pButton
                          size="small"
                          [disabled]="!canSubmitCost() || savingCost()"
                          data-testid="cost-entry-submit-btn"
                        >
                          {{ 'TIME_COSTS.LOG_COST' | transloco }}
                        </button>
                      </div>
                    </form>
                  </div>

                  <!-- Recent Time Entries -->
                  <div class="space-y-2">
                    <h3 class="text-sm font-semibold text-slate-800">
                      {{ 'TIME_COSTS.RECENT_TIME_ENTRIES' | transloco }}
                    </h3>
                    <p-table [value]="timeEntries()" styleClass="p-datatable-sm">
                      <ng-template #header>
                        <tr>
                          <th>{{ 'TIME_COSTS.SPENT_ON' | transloco }}</th>
                          <th>{{ 'COMMON.PROJECT' | transloco }}</th>
                          <th>{{ 'TIME_COSTS.ACTIVITY' | transloco }}</th>
                          <th>{{ 'COMMON.USER' | transloco }}</th>
                          <th>{{ 'TIME_COSTS.HOURS' | transloco }}</th>
                          <th>{{ 'TIME_COSTS.CALCULATED_COST' | transloco }}</th>
                          <th>{{ 'TIME_COSTS.COMMENTS' | transloco }}</th>
                          <th class="w-24"></th>
                        </tr>
                      </ng-template>
                      <ng-template #body let-te>
                        <tr>
                          <td>{{ te.spent_on }}</td>
                          <td>{{ te.project_name }}</td>
                          <td>{{ te.activity_name }}</td>
                          <td>{{ te.user_name || te.user_login }}</td>
                          <td class="font-mono">
                            @if (te.ongoing) {
                              <p-tag [value]="'TIME_COSTS.TIMER_RUNNING' | transloco" severity="warn" />
                            } @else {
                              {{ te.hours | number: '1.2-2' }} h
                            }
                          </td>
                          <td class="font-mono">
                            {{ te.computed_cost !== null && te.computed_cost !== undefined ? (te.computed_cost | number: '1.2-2') + ' ' + (te.currency || 'USD') : '—' }}
                          </td>
                          <td class="text-slate-600">{{ te.comments || '—' }}</td>
                          <td class="text-right">
                            <button
                              type="button"
                              class="rounded px-2 py-1 text-xs text-red-600 hover:bg-red-50"
                              (click)="deleteTimeEntry(te.id)"
                            >
                              {{ 'COMMON.DELETE' | transloco }}
                            </button>
                          </td>
                        </tr>
                      </ng-template>
                      <ng-template #emptymessage>
                        <tr>
                          <td colspan="8" class="py-4 text-center text-sm text-slate-500">
                            {{ 'COMMON.NO_DATA' | transloco }}
                          </td>
                        </tr>
                      </ng-template>
                    </p-table>
                    @if (timeEntriesTotal() > entriesPageSize) {
                      <div class="flex items-center justify-between text-xs text-slate-600" data-testid="time-entries-pagination">
                        <span>{{ 'COMMON.PAGE' | transloco }} {{ timeEntriesPage() }} / {{ timeEntriesTotalPages() }} ({{ timeEntriesTotal() }})</span>
                        <div class="flex items-center gap-2">
                          <p-button
                            size="small"
                            severity="secondary"
                            [outlined]="true"
                            data-testid="time-entries-prev-page"
                            [label]="'COMMON.PREVIOUS' | transloco"
                            [disabled]="timeEntriesPage() <= 1"
                            (onClick)="changeTimeEntriesPage(timeEntriesPage() - 1)"
                          />
                          <p-button
                            size="small"
                            severity="secondary"
                            [outlined]="true"
                            data-testid="time-entries-next-page"
                            [label]="'COMMON.NEXT' | transloco"
                            [disabled]="timeEntriesPage() >= timeEntriesTotalPages()"
                            (onClick)="changeTimeEntriesPage(timeEntriesPage() + 1)"
                          />
                        </div>
                      </div>
                    }
                  </div>

                  <!-- Recent Cost Entries -->
                  <div class="space-y-2">
                    <h3 class="text-sm font-semibold text-slate-800">
                      {{ 'TIME_COSTS.RECENT_COST_ENTRIES' | transloco }}
                    </h3>
                    <p-table [value]="costEntries()" styleClass="p-datatable-sm">
                      <ng-template #header>
                        <tr>
                          <th>{{ 'TIME_COSTS.SPENT_ON' | transloco }}</th>
                          <th>{{ 'COMMON.PROJECT' | transloco }}</th>
                          <th>{{ 'TIME_COSTS.COST_TYPE' | transloco }}</th>
                          <th>{{ 'TIME_COSTS.UNITS' | transloco }}</th>
                          <th>{{ 'TIME_COSTS.CALCULATED_COST' | transloco }}</th>
                          <th>{{ 'TIME_COSTS.COMMENTS' | transloco }}</th>
                          <th class="w-24"></th>
                        </tr>
                      </ng-template>
                      <ng-template #body let-ce>
                        <tr>
                          <td>{{ ce.spent_on }}</td>
                          <td>{{ ce.project_name }}</td>
                          <td>{{ ce.cost_type_name }}</td>
                          <td class="font-mono">{{ ce.units }} {{ ce.cost_unit }}</td>
                          <td class="font-mono">
                            {{ ce.computed_cost !== null && ce.computed_cost !== undefined ? (ce.computed_cost | number: '1.2-2') + ' ' + (ce.currency || 'USD') : '—' }}
                          </td>
                          <td class="text-slate-600">{{ ce.comments || '—' }}</td>
                          <td class="text-right">
                            <button
                              type="button"
                              class="rounded px-2 py-1 text-xs text-red-600 hover:bg-red-50"
                              (click)="deleteCostEntry(ce.id)"
                            >
                              {{ 'COMMON.DELETE' | transloco }}
                            </button>
                          </td>
                        </tr>
                      </ng-template>
                      <ng-template #emptymessage>
                        <tr>
                          <td colspan="7" class="py-4 text-center text-sm text-slate-500">
                            {{ 'COMMON.NO_DATA' | transloco }}
                          </td>
                        </tr>
                      </ng-template>
                    </p-table>
                    @if (costEntriesTotal() > entriesPageSize) {
                      <div class="flex items-center justify-between text-xs text-slate-600" data-testid="cost-entries-pagination">
                        <span>{{ 'COMMON.PAGE' | transloco }} {{ costEntriesPage() }} / {{ costEntriesTotalPages() }} ({{ costEntriesTotal() }})</span>
                        <div class="flex items-center gap-2">
                          <p-button
                            size="small"
                            severity="secondary"
                            [outlined]="true"
                            data-testid="cost-entries-prev-page"
                            [label]="'COMMON.PREVIOUS' | transloco"
                            [disabled]="costEntriesPage() <= 1"
                            (onClick)="changeCostEntriesPage(costEntriesPage() - 1)"
                          />
                          <p-button
                            size="small"
                            severity="secondary"
                            [outlined]="true"
                            data-testid="cost-entries-next-page"
                            [label]="'COMMON.NEXT' | transloco"
                            [disabled]="costEntriesPage() >= costEntriesTotalPages()"
                            (onClick)="changeCostEntriesPage(costEntriesPage() + 1)"
                          />
                        </div>
                      </div>
                    }
                  </div>
                </div>
              </p-tabpanel>

              <!-- TAB 2: REPORT -->
              <p-tabpanel value="report">
                <div class="space-y-5 p-2">
                  <div class="flex flex-wrap items-end gap-3 rounded border border-slate-200 bg-slate-50 p-3">
                    <div>
                      <label class="mb-1 block text-xs font-semibold text-slate-700">
                        {{ 'TIME_COSTS.DATE_FROM' | transloco }}
                      </label>
                      <input
                        type="date"
                        pInputText
                        [ngModel]="repFrom()"
                        (ngModelChange)="repFrom.set($event)"
                      />
                    </div>
                    <div>
                      <label class="mb-1 block text-xs font-semibold text-slate-700">
                        {{ 'TIME_COSTS.DATE_TO' | transloco }}
                      </label>
                      <input
                        type="date"
                        pInputText
                        [ngModel]="repTo()"
                        (ngModelChange)="repTo.set($event)"
                      />
                    </div>
                    <div>
                      <label class="mb-1 block text-xs font-semibold text-slate-700">
                        {{ 'TIME_COSTS.GROUP_BY' | transloco }}
                      </label>
                      <p-select
                        [options]="groupByOptions()"
                        optionLabel="label"
                        optionValue="value"
                        [ngModel]="repGroupBy()"
                        (ngModelChange)="repGroupBy.set($event)"
                      />
                    </div>
                    <p-button
                      [label]="'COMMON.APPLY' | transloco"
                      size="small"
                      (onClick)="loadReport()"
                    />
                  </div>

                  @if (report(); as rep) {
                    <div class="grid grid-cols-2 gap-4 lg:grid-cols-4">
                      <div class="rounded border border-slate-200 bg-white p-3">
                        <div class="text-xs text-slate-500">{{ 'TIME_COSTS.TOTAL_HOURS' | transloco }}</div>
                        <div class="mt-1 text-xl font-bold text-slate-900">
                          {{ rep.totals.total_hours | number: '1.2-2' }} h
                        </div>
                      </div>
                      <div class="rounded border border-slate-200 bg-white p-3">
                        <div class="text-xs text-slate-500">{{ 'TIME_COSTS.LABOR_COST' | transloco }}</div>
                        <div class="mt-1 text-xl font-bold text-slate-900">
                          {{ rep.totals.total_labor_cost !== null ? (rep.totals.total_labor_cost | number: '1.2-2') : '—' }}
                        </div>
                      </div>
                      <div class="rounded border border-slate-200 bg-white p-3">
                        <div class="text-xs text-slate-500">{{ 'TIME_COSTS.MATERIAL_COST' | transloco }}</div>
                        <div class="mt-1 text-xl font-bold text-slate-900">
                          {{ rep.totals.total_material_cost !== null ? (rep.totals.total_material_cost | number: '1.2-2') : '—' }}
                        </div>
                      </div>
                      <div class="rounded border border-sky-200 bg-sky-50 p-3">
                        <div class="text-xs text-sky-700">{{ 'TIME_COSTS.GRAND_TOTAL' | transloco }}</div>
                        <div class="mt-1 text-xl font-bold text-sky-900">
                          {{ rep.totals.total_cost !== null ? (rep.totals.total_cost | number: '1.2-2') : '—' }}
                        </div>
                      </div>
                    </div>

                    <div data-testid="time-costs-report-table" class="overflow-x-auto rounded border border-slate-200">
                      @if (rep.groups.length > 0) {
                        @for (g of rep.groups; track g.group_key) {
                          <div class="border-b border-slate-200 last:border-b-0">
                            <div class="flex flex-wrap items-center justify-between gap-2 bg-slate-100 px-3 py-2 text-xs font-semibold text-slate-800">
                              <span>{{ g.group_label }}</span>
                              <span class="font-mono">
                                {{ g.total_hours | number: '1.2-2' }} h
                                @if (g.total_cost !== null) {
                                  · {{ g.total_cost | number: '1.2-2' }}
                                }
                              </span>
                            </div>
                            <table class="min-w-full border-collapse text-xs">
                              <tbody>
                                @for (item of g.items; track item.entry_kind + '-' + item.id) {
                                  <tr class="border-t border-slate-100">
                                    <td class="px-3 py-1.5 w-24">{{ item.spent_on }}</td>
                                    <td class="px-3 py-1.5">{{ item.project_name }}</td>
                                    <td class="px-3 py-1.5">{{ item.activity_name || item.cost_type_name }}</td>
                                    <td class="px-3 py-1.5">{{ item.user_name || item.user_login }}</td>
                                    <td class="px-3 py-1.5 font-mono text-right">
                                      {{ item.entry_kind === 'time' ? (item.hours | number: '1.2-2') + ' h' : item.units + ' ' + (item.cost_unit || '') }}
                                    </td>
                                    <td class="px-3 py-1.5 font-mono text-right">
                                      {{ item.total_cost !== null ? (item.total_cost | number: '1.2-2') : '—' }}
                                    </td>
                                  </tr>
                                }
                              </tbody>
                            </table>
                          </div>
                        }
                      } @else {
                        <table class="min-w-full border-collapse text-xs">
                          <thead>
                            <tr class="border-b border-slate-200 bg-slate-50 text-left">
                              <th class="px-3 py-2">{{ 'TIME_COSTS.SPENT_ON' | transloco }}</th>
                              <th class="px-3 py-2">{{ 'COMMON.PROJECT' | transloco }}</th>
                              <th class="px-3 py-2">{{ 'TIME_COSTS.ACTIVITY' | transloco }} / {{ 'TIME_COSTS.COST_TYPE' | transloco }}</th>
                              <th class="px-3 py-2">{{ 'COMMON.USER' | transloco }}</th>
                              <th class="px-3 py-2 text-right">{{ 'TIME_COSTS.HOURS' | transloco }} / {{ 'TIME_COSTS.UNITS' | transloco }}</th>
                              <th class="px-3 py-2 text-right">{{ 'TIME_COSTS.CALCULATED_COST' | transloco }}</th>
                            </tr>
                          </thead>
                          <tbody>
                            @for (item of rep.entries; track item.entry_kind + '-' + item.id) {
                              <tr class="border-b border-slate-100">
                                <td class="px-3 py-1.5">{{ item.spent_on }}</td>
                                <td class="px-3 py-1.5">{{ item.project_name }}</td>
                                <td class="px-3 py-1.5">{{ item.activity_name || item.cost_type_name }}</td>
                                <td class="px-3 py-1.5">{{ item.user_name || item.user_login }}</td>
                                <td class="px-3 py-1.5 font-mono text-right">
                                  {{ item.entry_kind === 'time' ? (item.hours | number: '1.2-2') + ' h' : item.units + ' ' + (item.cost_unit || '') }}
                                </td>
                                <td class="px-3 py-1.5 font-mono text-right">
                                  {{ item.total_cost !== null ? (item.total_cost | number: '1.2-2') : '—' }}
                                </td>
                              </tr>
                            }
                          </tbody>
                        </table>
                      }
                    </div>
                  }
                </div>
              </p-tabpanel>

              <!-- TAB 3: RATES & COST TYPES -->
              @if (canViewRatesTab()) {
                <p-tabpanel value="rates">
                  <div class="space-y-6 p-2">
                    <!-- Hourly Rates -->
                    <div class="space-y-3">
                      <h2 class="text-base font-semibold text-slate-800">
                        {{ 'TIME_COSTS.HOURLY_RATES' | transloco }}
                      </h2>
                      @if (canEditHourlyRates()) {
                        <div class="flex flex-wrap items-end gap-2 rounded border border-slate-200 bg-slate-50 p-3">
                          @if (!project()) {
                            <div>
                              <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.PROJECT' | transloco }}</label>
                              <p-select
                                [options]="hrEditableProjectOptions()"
                                optionLabel="label"
                                optionValue="value"
                                [ngModel]="hrProjectId()"
                                (ngModelChange)="hrProjectId.set($event)"
                                [showClear]="auth.isAdmin()"
                                [placeholder]="'COMMON.NONE' | transloco"
                              />
                            </div>
                          }
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.USER' | transloco }}</label>
                            <p-select
                              [options]="userOptions()"
                              optionLabel="label"
                              optionValue="value"
                              [ngModel]="hrUserId()"
                              (ngModelChange)="hrUserId.set($event)"
                              [showClear]="true"
                            />
                          </div>
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'TIME_COSTS.VALID_FROM' | transloco }}</label>
                            <input type="date" pInputText [ngModel]="hrValidFrom()" (ngModelChange)="hrValidFrom.set($event)" />
                          </div>
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'TIME_COSTS.RATE' | transloco }}</label>
                            <input type="number" step="0.01" min="0" pInputText [ngModel]="hrRate()" (ngModelChange)="hrRate.set(+$event)" class="w-28" />
                          </div>
                          <p-button [label]="'COMMON.ADD' | transloco" size="small" (onClick)="addHourlyRate()" />
                        </div>
                      }

                      <p-table [value]="hourlyRates()" data-testid="hourly-rates-table" styleClass="p-datatable-sm">
                        <ng-template #header>
                          <tr>
                            <th>{{ 'TIME_COSTS.SCOPE' | transloco }}</th>
                            <th>{{ 'COMMON.USER' | transloco }}</th>
                            <th>{{ 'COMMON.PROJECT' | transloco }}</th>
                            <th>{{ 'TIME_COSTS.VALID_FROM' | transloco }}</th>
                            <th>{{ 'TIME_COSTS.RATE' | transloco }}</th>
                            <th></th>
                          </tr>
                        </ng-template>
                        <ng-template #body let-hr>
                          <tr>
                            <td><p-tag [value]="hr.rate_scope" severity="info" /></td>
                            <td>{{ hr.user_name || hr.user_login || '—' }}</td>
                            <td>{{ hr.project_name || '—' }}</td>
                            <td>{{ hr.valid_from }}</td>
                            <td class="font-mono">{{ hr.rate | number: '1.2-2' }} {{ hr.currency }}</td>
                            <td class="text-right">
                              @if (canDeleteHourlyRate(hr)) {
                                <button type="button" class="text-xs text-red-600 hover:underline" (click)="deleteHourlyRate(hr.id)">
                                  {{ 'COMMON.DELETE' | transloco }}
                                </button>
                              }
                            </td>
                          </tr>
                        </ng-template>
                      </p-table>
                    </div>

                    <!-- Cost Types & Unit Rates -->
                    <div class="space-y-3">
                      <h2 class="text-base font-semibold text-slate-800">
                        {{ 'TIME_COSTS.COST_TYPES' | transloco }}
                      </h2>
                      @if (auth.isAdmin()) {
                        <div class="flex flex-wrap items-end gap-2 rounded border border-slate-200 bg-slate-50 p-3">
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'COMMON.NAME' | transloco }}</label>
                            <input type="text" pInputText [ngModel]="ctName()" (ngModelChange)="ctName.set($event)" />
                          </div>
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'TIME_COSTS.UNIT' | transloco }}</label>
                            <input type="text" pInputText [ngModel]="ctUnit()" (ngModelChange)="ctUnit.set($event)" class="w-28" />
                          </div>
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'TIME_COSTS.UNIT_PLURAL' | transloco }}</label>
                            <input type="text" pInputText [ngModel]="ctUnitPlural()" (ngModelChange)="ctUnitPlural.set($event)" class="w-28" />
                          </div>
                          <div>
                            <label class="mb-1 block text-xs font-semibold text-slate-700">{{ 'TIME_COSTS.RATE' | transloco }}</label>
                            <input type="number" step="0.01" min="0" pInputText [ngModel]="ctRate()" (ngModelChange)="ctRate.set(+$event)" class="w-28" />
                          </div>
                          <p-button [label]="'COMMON.ADD' | transloco" size="small" [disabled]="!ctName().trim() || !ctUnit().trim()" (onClick)="addCostType()" />
                        </div>
                      }

                      <p-table [value]="costTypes()" data-testid="cost-types-table" styleClass="p-datatable-sm">
                        <ng-template #header>
                          <tr>
                            <th>{{ 'COMMON.NAME' | transloco }}</th>
                            <th>{{ 'TIME_COSTS.UNIT' | transloco }}</th>
                            <th>{{ 'TIME_COSTS.RATE' | transloco }}</th>
                            <th></th>
                          </tr>
                        </ng-template>
                        <ng-template #body let-ct>
                          <tr>
                            <td class="font-medium">{{ ct.name }}</td>
                            <td>{{ ct.unit }} / {{ ct.unit_plural }}</td>
                            <td class="font-mono">
                              {{ ct.current_rate !== null && ct.current_rate !== undefined ? (ct.current_rate | number: '1.2-2') + ' ' + (ct.currency || 'USD') : '—' }}
                            </td>
                            <td class="text-right">
                              @if (auth.isAdmin()) {
                                <button type="button" class="text-xs text-red-600 hover:underline" (click)="deleteCostType(ct.id)">
                                  {{ 'COMMON.DELETE' | transloco }}
                                </button>
                              }
                            </td>
                          </tr>
                        </ng-template>
                      </p-table>
                    </div>
                  </div>
                </p-tabpanel>
              }
            </p-tabpanels>
          </p-tabs>
        </div>
      </div>
    }
  `,
})
export class TimeCostsPageComponent implements OnInit, OnDestroy {
  private readonly route = inject(ActivatedRoute);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly tcApi = inject(TimeCostsApiService);
  private readonly api = inject(ApiClientService);
  private readonly metadata = inject(MetadataService);
  readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });
  private readonly destroyRef = inject(DestroyRef);

  readonly project = signal<ProjectDto | null>(null);
  readonly loadingProject = signal(true);
  readonly notFound = signal(false);
  readonly activeTab = signal<'entries' | 'report' | 'rates'>('entries');
  readonly errorMsg = signal<string | null>(null);

  readonly activities = signal<TimeEntryActivityDto[]>([]);
  readonly workPackages = signal<WorkPackageDto[]>([]);
  readonly timeEntries = signal<TimeEntryDto[]>([]);
  readonly costEntries = signal<CostEntryDto[]>([]);
  readonly entriesPageSize = 50;
  readonly timeEntriesPage = signal(1);
  readonly timeEntriesTotal = signal(0);
  readonly timeEntriesTotalPages = computed(() =>
    Math.max(1, Math.ceil(this.timeEntriesTotal() / this.entriesPageSize)),
  );
  readonly costEntriesPage = signal(1);
  readonly costEntriesTotal = signal(0);
  readonly costEntriesTotalPages = computed(() =>
    Math.max(1, Math.ceil(this.costEntriesTotal() / this.entriesPageSize)),
  );
  readonly costTypes = signal<CostTypeDto[]>([]);
  readonly hourlyRates = signal<HourlyRateDto[]>([]);
  readonly report = signal<TimeCostReportResponseDto | null>(null);

  // Time entry form
  readonly teProjectId = signal<number | null>(null);
  readonly teActivityId = signal<number | null>(null);
  readonly teWorkPackageId = signal<number | null>(null);
  readonly teSpentOn = signal(todayIso());
  readonly teHours = signal<number | null>(1);
  readonly teComments = signal('');
  readonly savingTime = signal(false);

  // Timer tick
  readonly nowEpochMs = signal(Date.now());
  readonly activeTimer = computed(() => this.timeEntries().find((t) => t.ongoing) ?? null);
  readonly timerElapsedDisplay = computed(() => {
    const t = this.activeTimer();
    if (!t?.start_time) {
      return '00:00:00';
    }
    const secs = Math.max(0, Math.floor((this.nowEpochMs() - Date.parse(t.start_time)) / 1000));
    const h = String(Math.floor(secs / 3600)).padStart(2, '0');
    const m = String(Math.floor((secs % 3600) / 60)).padStart(2, '0');
    const s = String(secs % 60).padStart(2, '0');
    return `${h}:${m}:${s}`;
  });

  // Cost entry form
  readonly ceProjectId = signal<number | null>(null);
  readonly ceCostTypeId = signal<number | null>(null);
  readonly ceUnits = signal<number | null>(1);
  readonly ceSpentOn = signal(todayIso());
  readonly ceOverridden = signal<number | null>(null);
  readonly ceComments = signal('');
  readonly savingCost = signal(false);

  // Report filters
  readonly repFrom = signal('');
  readonly repTo = signal('');
  readonly repGroupBy = signal<string>('project');
  readonly exportingFormat = signal<'csv' | 'xlsx' | null>(null);

  // Rates forms
  readonly hrProjectId = signal<number | null>(null);
  readonly hrUserId = signal<number | null>(null);
  readonly hrValidFrom = signal(todayIso());
  readonly hrRate = signal<number>(100);
  readonly ctName = signal('');
  readonly ctUnit = signal('unit');
  readonly ctUnitPlural = signal('units');
  readonly ctRate = signal<number>(10);

  readonly timeModuleEnabled = computed(() => {
    const p = this.project();
    return !p || p.enabled_modules.includes('time_and_costs');
  });

  readonly canViewRatesTab = computed(() => {
    if (this.auth.isAdmin()) {
      return true;
    }
    if (this.project()) {
      return (
        this.projectCtx.hasPermission('view_hourly_rates') ||
        this.projectCtx.hasPermission('view_own_hourly_rates') ||
        this.projectCtx.hasPermission('view_cost_rates')
      );
    }
    return (
      this.projectCtx.hasAnyProjectPermission('view_hourly_rates') ||
      this.projectCtx.hasAnyProjectPermission('view_own_hourly_rates') ||
      this.projectCtx.hasAnyProjectPermission('view_cost_rates')
    );
  });

  readonly canEditHourlyRates = computed(() => {
    if (this.auth.isAdmin()) {
      return true;
    }
    if (this.project()) {
      return this.projectCtx.hasPermission('edit_hourly_rates');
    }
    return this.projectCtx.hasAnyProjectPermission('edit_hourly_rates');
  });

  readonly hrEditableProjectOptions = computed(() =>
    this.projectOptions().filter(
      (opt) => this.auth.isAdmin() || this.projectCtx.hasPermissionForProject(opt.value, 'edit_hourly_rates'),
    ),
  );

  canDeleteHourlyRate(hr: HourlyRateDto): boolean {
    if (this.auth.isAdmin()) {
      return true;
    }
    return hr.project_id !== null && this.projectCtx.hasPermissionForProject(hr.project_id, 'edit_hourly_rates');
  }

  readonly projectOptions = computed(() =>
    this.projectCtx
      .activeProjects()
      .filter((p) => p.enabled_modules.includes('time_and_costs'))
      .map((p) => ({ label: p.name, value: p.id })),
  );

  readonly activityOptions = computed(() =>
    this.activities()
      .filter((a) => a.active)
      .map((a) => ({ label: a.name, value: a.id })),
  );

  readonly wpOptions = computed(() =>
    this.workPackages().map((w) => ({ label: `#${w.id} ${w.subject}`, value: w.id })),
  );

  readonly costTypeOptions = computed(() =>
    this.costTypes().map((c) => ({ label: `${c.name} (${c.unit})`, value: c.id })),
  );

  readonly userOptions = computed(() =>
    (this.metadata.users() ?? []).map((u) => ({ label: this.metadata.userDisplayName(u), value: u.id })),
  );

  readonly groupByOptions = computed(() => {
    this.activeTranslations();
    return [
      { label: this.transloco.translate('TIME_COSTS.GROUP_NONE'), value: 'none' },
      { label: this.transloco.translate('COMMON.PROJECT'), value: 'project' },
      { label: this.transloco.translate('COMMON.USER'), value: 'user' },
      { label: this.transloco.translate('NAV.WORK_PACKAGES'), value: 'work_package' },
      { label: this.transloco.translate('TIME_COSTS.ACTIVITY'), value: 'activity' },
      { label: this.transloco.translate('TIME_COSTS.COST_TYPE'), value: 'cost_type' },
      { label: this.transloco.translate('TIME_COSTS.GROUP_MONTH'), value: 'month' },
    ];
  });

  readonly canSubmitTime = computed(
    () =>
      Boolean(this.teProjectId() ?? this.project()?.id) &&
      Boolean(this.teActivityId()) &&
      (this.teHours() ?? 0) > 0,
  );

  readonly canSubmitCost = computed(
    () =>
      Boolean(this.ceProjectId() ?? this.project()?.id) &&
      Boolean(this.ceCostTypeId()) &&
      (this.ceUnits() ?? 0) > 0,
  );

  private routeSub?: Subscription;

  ngOnInit(): void {
    void this.metadata.ensureLoaded();
    const timerHandle = setInterval(() => this.nowEpochMs.set(Date.now()), 1000);
    this.destroyRef.onDestroy(() => clearInterval(timerHandle));

    this.routeSub = this.route.paramMap.subscribe((pm) => {
      const ident = pm.get('identifier');
      void this.loadAll(ident);
    });
  }

  ngOnDestroy(): void {
    this.routeSub?.unsubscribe();
  }

  onTabChange(val: string | number | undefined): void {
    const tab = (val ?? 'entries') as 'entries' | 'report' | 'rates';
    this.activeTab.set(tab);
    if (tab === 'report') {
      void this.loadReport();
    } else if (tab === 'rates') {
      void this.loadRates();
    }
  }

  async onFormProjectChange(projectId: number): Promise<void> {
    this.teProjectId.set(projectId);
    if (!this.ceProjectId()) {
      this.ceProjectId.set(projectId);
    }
    await this.loadProjectScopedOptions(projectId);
  }

  async submitTimeEntry(): Promise<void> {
    const pid = this.project()?.id ?? this.teProjectId();
    const aid = this.teActivityId();
    const hrs = this.teHours();
    if (!pid || !aid || !hrs || hrs <= 0) {
      return;
    }
    this.savingTime.set(true);
    this.errorMsg.set(null);
    try {
      await firstValueFrom(
        this.tcApi.createTimeEntry({
          project_id: pid,
          work_package_id: this.teWorkPackageId(),
          activity_id: aid,
          hours: hrs,
          spent_on: this.teSpentOn(),
          comments: this.teComments().trim() || null,
        }),
      );
      this.teComments.set('');
      await this.loadEntries();
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    } finally {
      this.savingTime.set(false);
    }
  }

  async toggleTimer(): Promise<void> {
    const running = this.activeTimer();
    this.errorMsg.set(null);
    try {
      if (running) {
        const stopped = await firstValueFrom(this.tcApi.stopTimeEntryTimer(running.id));
        this.teHours.set(stopped.hours);
        await this.loadEntries();
      } else {
        const pid = this.project()?.id ?? this.teProjectId();
        const aid = this.teActivityId();
        if (!pid || !aid) {
          return;
        }
        await firstValueFrom(
          this.tcApi.createTimeEntry({
            project_id: pid,
            work_package_id: this.teWorkPackageId(),
            activity_id: aid,
            spent_on: todayIso(),
            ongoing: true,
            comments: this.teComments().trim() || null,
          }),
        );
        await this.loadEntries();
      }
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  async submitCostEntry(): Promise<void> {
    const pid = this.project()?.id ?? this.ceProjectId();
    const ctid = this.ceCostTypeId();
    const units = this.ceUnits();
    if (!pid || !ctid || !units || units <= 0) {
      return;
    }
    this.savingCost.set(true);
    this.errorMsg.set(null);
    try {
      await firstValueFrom(
        this.tcApi.createCostEntry({
          project_id: pid,
          cost_type_id: ctid,
          units,
          spent_on: this.ceSpentOn(),
          overridden_costs: this.ceOverridden(),
          comments: this.ceComments().trim() || null,
        }),
      );
      this.ceComments.set('');
      this.ceOverridden.set(null);
      await this.loadEntries();
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    } finally {
      this.savingCost.set(false);
    }
  }

  async deleteTimeEntry(id: number): Promise<void> {
    try {
      await firstValueFrom(this.tcApi.deleteTimeEntry(id));
      await this.loadEntries();
    } catch (err) {
      this.messageService.add({ severity: 'error', summary: extractApiErrorMessage(err) });
    }
  }

  async deleteCostEntry(id: number): Promise<void> {
    try {
      await firstValueFrom(this.tcApi.deleteCostEntry(id));
      await this.loadEntries();
    } catch (err) {
      this.messageService.add({ severity: 'error', summary: extractApiErrorMessage(err) });
    }
  }

  async loadReport(): Promise<void> {
    const pid = this.project()?.id;
    const res = await firstValueFrom(
      this.tcApi
        .getReport({
          project_id: pid ?? undefined,
          from: this.repFrom() || undefined,
          to: this.repTo() || undefined,
          group_by: this.repGroupBy(),
        })
        .pipe(catchError(() => of(null))),
    );
    this.report.set(res);
  }

  async exportTimeCosts(format: 'csv' | 'xlsx'): Promise<void> {
    if (this.exportingFormat() !== null) {
      return;
    }
    this.exportingFormat.set(format);
    this.errorMsg.set(null);
    try {
      const pid = this.project()?.id;
      const gb = this.repGroupBy();
      const blob = await firstValueFrom(
        this.tcApi.exportTimeCosts(format, {
          project_id: pid ?? undefined,
          from: this.repFrom() || undefined,
          to: this.repTo() || undefined,
          group_by: gb && gb !== 'none' ? gb : undefined,
        }),
      );
      triggerBlobDownload(blob, `time-costs.${format}`);
    } catch (err) {
      const detail = await extractBlobErrorMessage(
        err,
        this.transloco.translate('ERRORS.UNEXPECTED'),
      );
      this.errorMsg.set(detail);
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('COMMON.EXPORT_FAILED'),
        detail,
      });
    } finally {
      this.exportingFormat.set(null);
    }
  }

  async loadRates(): Promise<void> {
    const pid = this.project()?.id;
    const [rates, types] = await Promise.all([
      firstValueFrom(
        this.tcApi.listHourlyRates(pid ? { project_id: pid } : undefined).pipe(catchError(() => of([]))),
      ),
      firstValueFrom(this.tcApi.listCostTypes().pipe(catchError(() => of([])))),
    ]);
    this.hourlyRates.set(rates);
    this.costTypes.set(types);
    if (types.length > 0 && this.ceCostTypeId() === null) {
      this.ceCostTypeId.set((types.find((c) => c.is_default) ?? types[0]).id);
    }
  }

  async addHourlyRate(): Promise<void> {
    try {
      const targetProjectId = this.project()?.id ?? this.hrProjectId();
      await firstValueFrom(
        this.tcApi.createHourlyRate({
          user_id: this.hrUserId(),
          project_id: targetProjectId,
          valid_from: this.hrValidFrom(),
          rate: this.hrRate(),
          currency: 'USD',
        }),
      );
      await this.loadRates();
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  async deleteHourlyRate(id: number): Promise<void> {
    try {
      await firstValueFrom(this.tcApi.deleteHourlyRate(id));
      await this.loadRates();
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  async addCostType(): Promise<void> {
    try {
      await firstValueFrom(
        this.tcApi.createCostType({
          name: this.ctName().trim(),
          unit: this.ctUnit().trim(),
          unit_plural: this.ctUnitPlural().trim() || this.ctUnit().trim(),
          rate: this.ctRate(),
          valid_from: todayIso(),
          currency: 'USD',
        }),
      );
      this.ctName.set('');
      await this.loadRates();
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  async deleteCostType(id: number): Promise<void> {
    try {
      await firstValueFrom(this.tcApi.deleteCostType(id));
      await this.loadRates();
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  private async loadProjectScopedOptions(projectId: number | null): Promise<void> {
    const [acts, wpRes] = await Promise.all([
      projectId
        ? firstValueFrom(this.tcApi.listProjectActivities(projectId).pipe(catchError(() => of([]))))
        : firstValueFrom(this.tcApi.listOrgActivities().pipe(catchError(() => of([])))),
      projectId
        ? firstValueFrom(
            this.api
              .get<WorkPackageListResponse>('/work-packages', { project_id: projectId, limit: 100 })
              .pipe(catchError(() => of<WorkPackageListResponse>({ items: [], total: 0, has_more: false, next_cursor: null }))),
          )
        : Promise.resolve({ items: [], total: 0, has_more: false, next_cursor: null }),
    ]);
    this.activities.set(acts);
    const defaultAct = acts.find((a) => a.active && a.is_default) ?? acts.find((a) => a.active);
    if (defaultAct) {
      this.teActivityId.set(defaultAct.id);
    }
    this.workPackages.set(wpRes.items);
  }

  async changeTimeEntriesPage(page: number): Promise<void> {
    this.timeEntriesPage.set(Math.max(1, page));
    await this.loadEntries();
  }

  async changeCostEntriesPage(page: number): Promise<void> {
    this.costEntriesPage.set(Math.max(1, page));
    await this.loadEntries();
  }

  private async loadEntries(): Promise<void> {
    const pid = this.project()?.id;
    const tePage = this.timeEntriesPage();
    const cePage = this.costEntriesPage();
    const [teRes, ceRes] = await Promise.all([
      firstValueFrom(
        this.tcApi
          .listTimeEntries(
            pid
              ? { project_id: pid, page: tePage, page_size: this.entriesPageSize }
              : { page: tePage, page_size: this.entriesPageSize },
          )
          .pipe(catchError(() => of({ items: [], total: 0, page: tePage, page_size: this.entriesPageSize }))),
      ),
      firstValueFrom(
        this.tcApi
          .listCostEntries(
            pid
              ? { project_id: pid, page: cePage, page_size: this.entriesPageSize }
              : { page: cePage, page_size: this.entriesPageSize },
          )
          .pipe(catchError(() => of({ items: [], total: 0, page: cePage, page_size: this.entriesPageSize }))),
      ),
    ]);
    this.timeEntries.set(teRes.items);
    this.timeEntriesTotal.set(teRes.total);
    this.costEntries.set(ceRes.items);
    this.costEntriesTotal.set(ceRes.total);
  }

  private async loadAll(identifier: string | null): Promise<void> {
    this.loadingProject.set(true);
    this.notFound.set(false);
    this.errorMsg.set(null);
    this.timeEntriesPage.set(1);
    this.costEntriesPage.set(1);
    try {
      if (identifier) {
        const proj = await this.projectCtx.loadProject(identifier, false);
        if (!proj) {
          this.project.set(null);
          this.notFound.set(true);
          return;
        }
        this.project.set(proj);
        this.teProjectId.set(proj.id);
        this.ceProjectId.set(proj.id);
        if (!proj.enabled_modules.includes('time_and_costs')) {
          return;
        }
        await Promise.all([
          this.loadProjectScopedOptions(proj.id),
          this.loadEntries(),
          firstValueFrom(this.tcApi.listCostTypes().pipe(catchError(() => of([])))).then((cts) => {
            this.costTypes.set(cts);
            if (cts.length > 0 && !this.ceCostTypeId()) {
              this.ceCostTypeId.set((cts.find((c) => c.is_default) ?? cts[0]).id);
            }
          }),
        ]);
      } else {
        this.project.set(null);
        this.projectCtx.currentProject.set(null);
        this.projectCtx.currentPermissions.set(null);
        const projects = await this.projectCtx.loadProjects();
        if (!this.auth.isAdmin() && projects.length > 0) {
          await this.projectCtx.ensurePermissionsLoaded(projects.map((p) => p.id));
        }
        const firstProj = projects.find((p) => p.enabled_modules.includes('time_and_costs')) ?? null;
        this.teProjectId.set(firstProj?.id ?? null);
        this.ceProjectId.set(firstProj?.id ?? null);
        if (!this.auth.isAdmin()) {
          const editableProj = projects.find((p) =>
            this.projectCtx.hasPermissionForProject(p.id, 'edit_hourly_rates'),
          );
          this.hrProjectId.set(editableProj?.id ?? null);
        }
        await Promise.all([
          this.loadProjectScopedOptions(firstProj?.id ?? null),
          this.loadEntries(),
          firstValueFrom(this.tcApi.listCostTypes().pipe(catchError(() => of([])))).then((cts) => {
            this.costTypes.set(cts);
            if (cts.length > 0 && !this.ceCostTypeId()) {
              this.ceCostTypeId.set((cts.find((c) => c.is_default) ?? cts[0]).id);
            }
          }),
        ]);
      }
    } finally {
      this.loadingProject.set(false);
    }
  }
}
