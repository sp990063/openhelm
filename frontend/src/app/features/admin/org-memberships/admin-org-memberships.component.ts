import { CommonModule } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { ApiErrorResponse, ValidationFieldError } from '../../../core/models/api.models';
import {
  BatchOrgMembershipResultDto,
  OrgMembershipDto,
  OrgMembershipItemRequest,
} from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

interface EditableOrgRow extends OrgMembershipDto {
  dirty: boolean;
}

@Component({
  selector: 'oh-admin-org-memberships',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    InputTextModule,
    SelectModule,
    TableModule,
    TextareaModule,
  ],
  template: `
    <div class="space-y-6">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ADMIN.ORG_TITLE' | transloco }}</h1>
        <p-button
          [label]="'ADMIN.ORG_SAVE_CHANGES' | transloco"
          icon="pi pi-save"
          [disabled]="dirtyCount() === 0"
          [loading]="saving()"
          (onClick)="saveDirtyRows()"
        />
      </div>

      <!-- Filters -->
      <div class="flex flex-wrap items-center gap-3 rounded-lg border border-slate-200 bg-white p-3">
        <input
          pInputText
          type="search"
          data-testid="org-search-input"
          [placeholder]="'COMMON.SEARCH' | transloco"
          [ngModel]="searchQ()"
          (ngModelChange)="searchQ.set($event)"
          (keyup.enter)="loadRows()"
          class="w-full sm:w-56"
        />
        <input
          pInputText
          type="text"
          data-testid="org-dept-input"
          [placeholder]="'ADMIN.ORG_DEPARTMENT' | transloco"
          [ngModel]="deptFilter()"
          (ngModelChange)="deptFilter.set($event)"
          (keyup.enter)="loadRows()"
          class="w-full sm:w-48"
        />
        <p-button data-testid="org-filter-btn" [label]="'COMMON.FILTER' | transloco" severity="secondary" [outlined]="true" (onClick)="loadRows()" />
      </div>

      <!-- Editable Matrix Table -->
      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table
          [value]="rows()"
          [loading]="loading()"
          [paginator]="rows().length > 50"
          [rows]="50"
          [rowsPerPageOptions]="[25, 50, 100]"
          styleClass="p-datatable-sm"
        >
          <ng-template #header>
            <tr>
              <th>{{ 'ADMIN.USER_LOGIN' | transloco }}</th>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'ADMIN.ORG_DEPARTMENT' | transloco }}</th>
              <th>{{ 'ADMIN.ORG_JOB_TITLE' | transloco }}</th>
              <th>{{ 'ADMIN.ORG_EMP_CODE' | transloco }}</th>
              <th>{{ 'ADMIN.ORG_SUPERVISOR' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-row>
            <tr [class.bg-amber-50]="row.dirty" [attr.data-testid]="'org-row-' + row.login">
              <td class="font-medium">{{ row.login }}</td>
              <td class="text-sm">{{ row.firstname }} {{ row.lastname }}</td>
              <td>
                <input
                  pInputText
                  [attr.data-testid]="'org-dept-' + row.login"
                  [ngModel]="row.department ?? ''"
                  (ngModelChange)="updateField(row, 'department', $event)"
                  class="w-36 text-xs"
                />
              </td>
              <td>
                <input
                  pInputText
                  [ngModel]="row.job_title ?? ''"
                  (ngModelChange)="updateField(row, 'job_title', $event)"
                  class="w-36 text-xs"
                />
              </td>
              <td>
                <input
                  pInputText
                  [ngModel]="row.employee_code ?? ''"
                  (ngModelChange)="updateField(row, 'employee_code', $event)"
                  class="w-28 text-xs"
                />
              </td>
              <td>
                <p-select
                  [options]="supervisorOptionsFor(row.user_id)"
                  optionLabel="login"
                  optionValue="user_id"
                  [showClear]="true"
                  [filter]="true"
                  [ngModel]="row.supervisor_user_id"
                  (ngModelChange)="updateSupervisor(row, $event)"
                  appendTo="body"
                  styleClass="w-44 text-xs"
                />
              </td>
            </tr>
          </ng-template>
        </p-table>
      </div>

      <!-- CSV Batch Import -->
      <section class="rounded-lg border border-slate-200 bg-white p-5 space-y-4">
        <h2 class="text-base font-semibold text-slate-900">{{ 'ADMIN.ORG_CSV_TITLE' | transloco }}</h2>
        <p class="text-xs text-slate-600">{{ 'ADMIN.ORG_CSV_HINT' | transloco }}</p>

        <div class="flex flex-wrap items-center gap-3">
          <input
            type="file"
            data-testid="org-csv-import-input"
            accept=".csv,text/csv"
            (change)="onCsvFileSelected($event)"
            class="block text-sm text-slate-700 file:mr-3 file:rounded file:border-0 file:bg-[#1A67A3] file:px-3 file:py-1.5 file:text-xs file:font-medium file:text-white hover:file:bg-[#134E7C]"
          />
        </div>

        <div class="space-y-2">
          <label class="block text-xs font-medium text-slate-700">{{ 'ADMIN.ORG_CSV_PASTE' | transloco }}</label>
          <textarea
            pTextarea
            rows="4"
            [ngModel]="csvText()"
            (ngModelChange)="csvText.set($event)"
            placeholder="login,department,job_title,supervisor_login"
            class="w-full font-mono text-xs"
          ></textarea>
          <p-button
            [label]="'ADMIN.ORG_CSV_IMPORT_TEXT' | transloco"
            size="small"
            [disabled]="!csvText().trim()"
            [loading]="importing()"
            (onClick)="importPastedCsv()"
          />
        </div>

        @if (importResult(); as res) {
          <div data-testid="org-csv-result" class="rounded-md border border-emerald-200 bg-emerald-50 p-3 text-sm text-emerald-900">
            {{ 'ADMIN.ORG_CSV_RESULT' | transloco }}:
            total={{ res.total_rows }}, created={{ res.created }}, updated={{ res.updated }}
          </div>
        }

        @if (importErrors().length > 0) {
          <div data-testid="org-csv-errors" role="alert" class="rounded-md border border-red-200 bg-red-50 p-3 text-xs text-red-800 space-y-1">
            <div class="font-semibold">{{ 'ADMIN.ORG_CSV_ERRORS' | transloco }}</div>
            @for (err of importErrors(); track $index) {
              <div><span class="font-mono">{{ err.field }}</span>: {{ err.message }}</div>
            }
          </div>
        }
      </section>
    </div>
  `,
})
export class AdminOrgMembershipsComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly rows = signal<EditableOrgRow[]>([]);
  readonly allMemberships = signal<OrgMembershipDto[]>([]);
  readonly loading = signal(false);
  readonly saving = signal(false);
  readonly importing = signal(false);

  readonly searchQ = signal('');
  readonly deptFilter = signal('');
  readonly csvText = signal('');
  readonly importResult = signal<BatchOrgMembershipResultDto | null>(null);
  readonly importErrors = signal<ValidationFieldError[]>([]);

  readonly dirtyCount = computed(() => this.rows().filter((r) => r.dirty).length);

  ngOnInit(): void {
    void this.loadRows();
  }

  private async fetchRemainingMembershipPages(
    initial: OrgMembershipDto[],
    total: number,
    params?: { q?: string; department?: string },
  ): Promise<OrgMembershipDto[]> {
    const collected = [...initial];
    let page = 2;
    const maxPages = 50;
    while (collected.length < total && page <= maxPages) {
      const res = await firstValueFrom(
        this.adminApi.listOrgMemberships({
          q: params?.q,
          department: params?.department,
          page,
          page_size: 200,
        }),
      );
      collected.push(...res.items);
      if (res.items.length === 0) {
        break;
      }
      page += 1;
    }
    return collected;
  }

  async loadRows(): Promise<void> {
    this.loading.set(true);
    try {
      const q = this.searchQ().trim() || undefined;
      const department = this.deptFilter().trim() || undefined;
      const isFiltered = !!(q || department);
      const first = await firstValueFrom(
        this.adminApi.listOrgMemberships({
          q,
          department,
          page: 1,
          page_size: 200,
        }),
      );
      const items =
        first.items.length < first.total
          ? await this.fetchRemainingMembershipPages(first.items, first.total, { q, department })
          : first.items;
      this.rows.set(items.map((item) => ({ ...item, dirty: false })));
      if (!isFiltered) {
        this.allMemberships.set(items);
      } else if (this.allMemberships().length === 0) {
        await this.loadAllMemberships();
      }
    } finally {
      this.loading.set(false);
    }
  }

  async loadAllMemberships(): Promise<void> {
    const first = await firstValueFrom(
      this.adminApi.listOrgMemberships({
        page: 1,
        page_size: 200,
      }),
    );
    const items =
      first.items.length < first.total
        ? await this.fetchRemainingMembershipPages(first.items, first.total)
        : first.items;
    this.allMemberships.set(items);
  }

  supervisorOptionsFor(userId: number): OrgMembershipDto[] {
    const pool = this.allMemberships().length > 0 ? this.allMemberships() : this.rows();
    return pool.filter((r) => r.user_id !== userId);
  }

  updateField(row: EditableOrgRow, field: 'department' | 'job_title' | 'employee_code', val: string): void {
    const normalized = val.trim() ? val : null;
    this.rows.update((list) =>
      list.map((r) => (r.user_id === row.user_id ? { ...r, [field]: normalized, dirty: true } : r)),
    );
  }

  updateSupervisor(row: EditableOrgRow, supervisorId: number | null): void {
    this.rows.update((list) =>
      list.map((r) => (r.user_id === row.user_id ? { ...r, supervisor_user_id: supervisorId ?? null, dirty: true } : r)),
    );
  }

  async saveDirtyRows(): Promise<void> {
    const dirty = this.rows().filter((r) => r.dirty);
    if (dirty.length === 0) {
      return;
    }
    const items: OrgMembershipItemRequest[] = dirty.map((r) => ({
      user_id: r.user_id,
      department: r.department?.trim() || null,
      job_title: r.job_title?.trim() || null,
      employee_code: r.employee_code?.trim() || null,
      supervisor_user_id: r.supervisor_user_id ?? null,
    }));

    this.saving.set(true);
    try {
      await firstValueFrom(this.adminApi.upsertOrgMemberships(items));
      await this.refreshAfterMutation();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    } finally {
      this.saving.set(false);
    }
  }

  private async refreshAfterMutation(): Promise<void> {
    const isFiltered = !!(this.searchQ().trim() || this.deptFilter().trim());
    if (isFiltered) {
      await Promise.all([this.loadRows(), this.loadAllMemberships()]);
    } else {
      await this.loadRows();
    }
  }

  async onCsvFileSelected(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) {
      return;
    }
    this.importResult.set(null);
    this.importErrors.set([]);
    this.importing.set(true);
    try {
      const res = await firstValueFrom(this.adminApi.importOrgCsvFile(file));
      this.handleImportSuccess(res);
    } catch (err) {
      this.handleImportError(err);
    } finally {
      this.importing.set(false);
      input.value = '';
    }
  }

  async importPastedCsv(): Promise<void> {
    const text = this.csvText().trim();
    if (!text) {
      return;
    }
    this.importResult.set(null);
    this.importErrors.set([]);
    this.importing.set(true);
    try {
      const res = await firstValueFrom(this.adminApi.importOrgCsvText(text));
      this.handleImportSuccess(res);
    } catch (err) {
      this.handleImportError(err);
    } finally {
      this.importing.set(false);
    }
  }

  private handleImportSuccess(res: BatchOrgMembershipResultDto): void {
    this.importResult.set(res);
    if (res.errors?.length) {
      this.importErrors.set(
        res.errors.map((e) => ({ field: `row_${e.row}.${e.column}`, message: e.message })),
      );
    }
    void this.refreshAfterMutation();
  }

  private handleImportError(err: unknown): void {
    if (err instanceof HttpErrorResponse) {
      const body = err.error as Partial<ApiErrorResponse> | null;
      if (body?.details?.length) {
        this.importErrors.set(body.details);
        return;
      }
      if (body?.message) {
        this.importErrors.set([{ field: 'csv', message: body.message }]);
        return;
      }
    }
    this.importErrors.set([{ field: 'csv', message: extractApiErrorMessage(err) }]);
  }
}
