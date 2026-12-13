import { computed, inject, Injectable, signal } from '@angular/core';
import { catchError, firstValueFrom, of } from 'rxjs';
import { NonWorkingDayDto, WorkingCalendarConfigDto } from '../models/working-days.models';
import { ApiClientService } from './api-client.service';

@Injectable({ providedIn: 'root' })
export class WorkingDaysService {
  private readonly api = inject(ApiClientService);

  readonly workingDays = signal<number[]>([1, 2, 3, 4, 5]);
  readonly nonWorkingDays = signal<NonWorkingDayDto[]>([]);
  readonly loaded = signal(false);
  readonly loading = signal(false);

  private inflight: Promise<void> | null = null;

  readonly workingDaySet = computed(() => new Set(this.workingDays()));
  readonly holidayDateSet = computed(() => new Set(this.nonWorkingDays().map((d) => d.date)));
  readonly holidayByDate = computed(() => {
    const map = new Map<string, NonWorkingDayDto>();
    for (const d of this.nonWorkingDays()) {
      map.set(d.date, d);
    }
    return map;
  });

  async ensureLoaded(force = false): Promise<void> {
    if (this.loaded() && !force) {
      return;
    }
    if (this.inflight && !force) {
      return this.inflight;
    }
    this.loading.set(true);
    const task = (async () => {
      try {
        const res = await firstValueFrom(
          this.api
            .get<WorkingCalendarConfigDto>('/working-days')
            .pipe(
              catchError(() =>
                of<WorkingCalendarConfigDto>({
                  working_days: [1, 2, 3, 4, 5],
                  days: [],
                  non_working_days: [],
                }),
              ),
            ),
        );
        this.workingDays.set(
          res.working_days && res.working_days.length > 0 ? res.working_days : [1, 2, 3, 4, 5],
        );
        this.nonWorkingDays.set(res.non_working_days ?? []);
        this.loaded.set(true);
      } finally {
        this.loading.set(false);
        this.inflight = null;
      }
    })();
    this.inflight = task;
    return task;
  }

  invalidate(): void {
    this.loaded.set(false);
  }

  clear(): void {
    this.workingDays.set([1, 2, 3, 4, 5]);
    this.nonWorkingDays.set([]);
    this.loaded.set(false);
    this.loading.set(false);
    this.inflight = null;
  }

  isWorkingDate(isoDate: string, ignoreNonWorkingDays = false): boolean {
    if (ignoreNonWorkingDays) {
      return true;
    }
    if (this.holidayByDate().has(isoDate)) {
      return false;
    }
    const parsed = /^(\d{4})-(\d{2})-(\d{2})$/.exec(isoDate);
    if (!parsed) {
      return true;
    }
    const utcDay = new Date(
      Date.UTC(Number(parsed[1]), Number(parsed[2]) - 1, Number(parsed[3])),
    ).getUTCDay();
    const isoWd = utcDay === 0 ? 7 : utcDay;
    return this.workingDaySet().has(isoWd);
  }

  holidayName(isoDate: string): string | null {
    return this.holidayByDate().get(isoDate)?.name ?? null;
  }
}
