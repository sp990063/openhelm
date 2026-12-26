import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { TableModule } from '@openng/optimus-ui/table';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { NonWorkingDayDto } from '../../../core/models/working-days.models';
import { WorkingDaysService } from '../../../core/services/working-days.service';
import { isoWeekday } from '../../../shared/scheduling/date-utils';
import { AdminApiService } from '../services/admin-api.service';

interface WeekdayOption {
  day: number;
  labelKey: string;
}

const WEEKDAY_OPTIONS: readonly WeekdayOption[] = [
  { day: 1, labelKey: 'ADMIN.WD_MON' },
  { day: 2, labelKey: 'ADMIN.WD_TUE' },
  { day: 3, labelKey: 'ADMIN.WD_WED' },
  { day: 4, labelKey: 'ADMIN.WD_THU' },
  { day: 5, labelKey: 'ADMIN.WD_FRI' },
  { day: 6, labelKey: 'ADMIN.WD_SAT' },
  { day: 7, labelKey: 'ADMIN.WD_SUN' },
] as const;

const WEEKDAY_KEY_BY_ISO: Record<number, string> = {
  1: 'ADMIN.WD_MON',
  2: 'ADMIN.WD_TUE',
  3: 'ADMIN.WD_WED',
  4: 'ADMIN.WD_THU',
  5: 'ADMIN.WD_FRI',
  6: 'ADMIN.WD_SAT',
  7: 'ADMIN.WD_SUN',
};

@Component({
  selector: 'oh-admin-working-days',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    CheckboxModule,
    InputTextModule,
    TableModule,
  ],
  template: `
    <div class="space-y-6" data-testid="admin-working-days-page">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-xl font-bold text-slate-900">{{ 'ADMIN.WD_TITLE' | transloco }}</h1>
      </div>

      <!-- Working Weekdays Card -->
      <section class="rounded-lg border border-slate-200 bg-white p-5 shadow-xs">
        <h2 class="text-base font-semibold text-slate-900">
          {{ 'ADMIN.WD_WEEKDAYS_TITLE' | transloco }}
        </h2>
        <p class="mt-1 text-xs text-slate-500">
          {{ 'ADMIN.WD_WEEKDAYS_HINT' | transloco }}
        </p>

        @if (loadingDays()) {
          <div class="py-6 text-sm text-slate-500">{{ 'COMMON.LOADING' | transloco }}</div>
        } @else {
          <div class="mt-4 grid grid-cols-2 gap-3 sm:grid-cols-4 lg:grid-cols-7">
            @for (opt of weekdayOptions; track opt.day) {
              <label
                class="flex cursor-pointer items-center gap-2 rounded-md border px-3 py-2.5 text-sm transition"
                [class.border-[#1A67A3]]="isDaySelected(opt.day)"
                [class.bg-blue-50/50]="isDaySelected(opt.day)"
                [class.border-slate-200]="!isDaySelected(opt.day)"
              >
                <p-checkbox
                  [binary]="true"
                  [ngModel]="isDaySelected(opt.day)"
                  (ngModelChange)="toggleDay(opt.day, $event)"
                  [inputId]="'wd-toggle-' + opt.day"
                  [attr.data-testid]="'working-day-toggle-' + opt.day"
                />
                <span class="font-medium text-slate-800">{{ opt.labelKey | transloco }}</span>
              </label>
            }
          </div>

          @if (selectedDays().length === 0) {
            <div
              class="mt-3 rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700"
              data-testid="working-days-min-error"
            >
              {{ 'ADMIN.WD_MIN_ONE_ERROR' | transloco }}
            </div>
          }

          @if (daysError()) {
            <div class="mt-3 rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
              {{ daysError() }}
            </div>
          }

          <div class="mt-4 flex justify-end">
            <p-button
              data-testid="working-days-save-btn"
              [label]="'COMMON.SAVE' | transloco"
              icon="pi pi-check"
              [disabled]="selectedDays().length === 0 || savingDays()"
              [loading]="savingDays()"
              (onClick)="saveWorkingDays()"
            />
          </div>
        }
      </section>

      <!-- Non-Working Days (Holidays) Card -->
      <section class="rounded-lg border border-slate-200 bg-white p-5 shadow-xs">
        <h2 class="text-base font-semibold text-slate-900">
          {{ 'ADMIN.WD_HOLIDAYS_TITLE' | transloco }}
        </h2>

        <form (ngSubmit)="addHoliday()" class="mt-4 flex flex-wrap items-end gap-3">
          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-700" for="holiday-date">
              {{ 'ADMIN.WD_HOLIDAY_DATE' | transloco }} *
            </label>
            <input
              id="holiday-date"
              name="holiday_date"
              type="date"
              pInputText
              data-testid="holiday-date-input"
              [ngModel]="newHolidayDate()"
              (ngModelChange)="newHolidayDate.set($event)"
              class="w-44"
              required
            />
          </div>

          <div class="min-w-[220px] flex-1">
            <label class="mb-1 block text-xs font-semibold text-slate-700" for="holiday-name">
              {{ 'ADMIN.WD_HOLIDAY_NAME' | transloco }} *
            </label>
            <input
              id="holiday-name"
              name="holiday_name"
              type="text"
              pInputText
              data-testid="holiday-name-input"
              [ngModel]="newHolidayName()"
              (ngModelChange)="newHolidayName.set($event)"
              class="w-full"
              required
            />
          </div>

          <p-button
            type="submit"
            data-testid="holiday-add-btn"
            [label]="'ADMIN.WD_HOLIDAY_ADD' | transloco"
            icon="pi pi-plus"
            [disabled]="!canAddHoliday() || addingHoliday()"
            [loading]="addingHoliday()"
          />
        </form>

        @if (holidayError()) {
          <div
            class="mt-3 rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700"
            data-testid="holiday-error-banner"
          >
            {{ holidayError() }}
          </div>
        }

        <div class="mt-4">
          <p-table
            [value]="holidays()"
            [loading]="loadingHolidays()"
            styleClass="p-datatable-sm"
            data-testid="holidays-table"
          >
            <ng-template #header>
              <tr>
                <th class="w-40">{{ 'ADMIN.WD_HOLIDAY_DATE' | transloco }}</th>
                <th class="w-40">{{ 'SCHEDULING.WEEKDAY' | transloco }}</th>
                <th>{{ 'ADMIN.WD_HOLIDAY_NAME' | transloco }}</th>
                <th class="w-24 text-right">{{ 'COMMON.ACTIONS' | transloco }}</th>
              </tr>
            </ng-template>
            <ng-template #body let-row>
              <tr>
                <td class="font-mono text-xs">{{ row.date }}</td>
                <td class="text-xs text-slate-600">{{ weekdayLabelKey(row.date) | transloco }}</td>
                <td class="font-medium text-slate-800">{{ row.name }}</td>
                <td class="text-right">
                  <p-button
                    icon="pi pi-trash"
                    severity="danger"
                    [text]="true"
                    size="small"
                    [attr.data-testid]="'holiday-delete-' + row.id"
                    [ariaLabel]="'COMMON.DELETE' | transloco"
                    (onClick)="deleteHoliday(row)"
                  />
                </td>
              </tr>
            </ng-template>
            <ng-template #emptymessage>
              <tr>
                <td colspan="4" class="py-6 text-center text-sm text-slate-500">
                  {{ 'ADMIN.WD_HOLIDAY_EMPTY' | transloco }}
                </td>
              </tr>
            </ng-template>
          </p-table>
        </div>
      </section>
    </div>
  `,
})
export class AdminWorkingDaysComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly workingDaysSvc = inject(WorkingDaysService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly weekdayOptions = WEEKDAY_OPTIONS;
  readonly selectedDays = signal<number[]>([1, 2, 3, 4, 5]);
  readonly loadingDays = signal(false);
  readonly savingDays = signal(false);
  readonly daysError = signal<string | null>(null);

  readonly holidays = signal<NonWorkingDayDto[]>([]);
  readonly loadingHolidays = signal(false);
  readonly newHolidayDate = signal('');
  readonly newHolidayName = signal('');
  readonly addingHoliday = signal(false);
  readonly holidayError = signal<string | null>(null);

  readonly canAddHoliday = computed(
    () => this.newHolidayDate().trim().length > 0 && this.newHolidayName().trim().length > 0,
  );

  ngOnInit(): void {
    void this.loadAll();
  }

  async loadAll(): Promise<void> {
    this.loadingDays.set(true);
    this.loadingHolidays.set(true);
    try {
      const [wd, nwd] = await Promise.all([
        firstValueFrom(this.adminApi.getWorkingDays()),
        firstValueFrom(this.adminApi.listNonWorkingDays()),
      ]);
      this.selectedDays.set([...wd.working_days].sort((a, b) => a - b));
      this.holidays.set(nwd);
    } catch (err) {
      this.daysError.set(extractApiErrorMessage(err));
    } finally {
      this.loadingDays.set(false);
      this.loadingHolidays.set(false);
    }
  }

  isDaySelected(day: number): boolean {
    return this.selectedDays().includes(day);
  }

  toggleDay(day: number, checked: boolean): void {
    const set = new Set(this.selectedDays());
    if (checked) {
      set.add(day);
    } else {
      set.delete(day);
    }
    this.selectedDays.set(Array.from(set).sort((a, b) => a - b));
  }

  async saveWorkingDays(): Promise<void> {
    if (this.selectedDays().length === 0 || this.savingDays()) {
      return;
    }
    this.savingDays.set(true);
    this.daysError.set(null);
    try {
      const res = await firstValueFrom(this.adminApi.updateWorkingDays(this.selectedDays(), true));
      this.selectedDays.set([...res.working_days].sort((a, b) => a - b));
      this.workingDaysSvc.invalidate();
      void this.workingDaysSvc.ensureLoaded(true);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.SAVED_SUCCESS'),
      });
    } catch (err) {
      this.daysError.set(extractApiErrorMessage(err));
    } finally {
      this.savingDays.set(false);
    }
  }

  async addHoliday(): Promise<void> {
    if (!this.canAddHoliday() || this.addingHoliday()) {
      return;
    }
    this.addingHoliday.set(true);
    this.holidayError.set(null);
    try {
      await firstValueFrom(
        this.adminApi.createNonWorkingDay({
          date: this.newHolidayDate().trim(),
          name: this.newHolidayName().trim(),
          reschedule_affected: true,
        }),
      );
      this.newHolidayDate.set('');
      this.newHolidayName.set('');
      this.holidays.set(await firstValueFrom(this.adminApi.listNonWorkingDays()));
      this.workingDaysSvc.invalidate();
      void this.workingDaysSvc.ensureLoaded(true);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.CREATED_SUCCESS'),
      });
    } catch (err) {
      this.holidayError.set(extractApiErrorMessage(err));
    } finally {
      this.addingHoliday.set(false);
    }
  }

  async deleteHoliday(row: NonWorkingDayDto): Promise<void> {
    this.holidayError.set(null);
    try {
      await firstValueFrom(this.adminApi.deleteNonWorkingDay(row.id, true));
      this.holidays.update((list) => list.filter((d) => d.id !== row.id));
      this.workingDaysSvc.invalidate();
      void this.workingDaysSvc.ensureLoaded(true);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.DELETED_SUCCESS'),
      });
    } catch (err) {
      this.holidayError.set(extractApiErrorMessage(err));
    }
  }

  weekdayLabelKey(isoDate: string): string {
    return WEEKDAY_KEY_BY_ISO[isoWeekday(isoDate)] ?? 'ADMIN.WD_MON';
  }
}
