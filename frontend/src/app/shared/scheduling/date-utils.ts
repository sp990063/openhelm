export interface IsoDateParts {
  y: number;
  m: number; // 1..12
  d: number; // 1..31
}

export function parseIsoDate(iso: string | null | undefined): IsoDateParts | null {
  if (!iso) {
    return null;
  }
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso.trim());
  if (!m) {
    return null;
  }
  const y = Number(m[1]);
  const mo = Number(m[2]);
  const d = Number(m[3]);
  const dt = new Date(Date.UTC(y, mo - 1, d));
  if (dt.getUTCFullYear() !== y || dt.getUTCMonth() !== mo - 1 || dt.getUTCDate() !== d) {
    return null;
  }
  return { y, m: mo, d };
}

export function formatIsoDate(y: number, m: number, d: number): string {
  const yy = String(y).padStart(4, '0');
  const mm = String(m).padStart(2, '0');
  const dd = String(d).padStart(2, '0');
  return `${yy}-${mm}-${dd}`;
}

export function dateToUtcMs(iso: string): number {
  const p = parseIsoDate(iso);
  if (!p) {
    return 0;
  }
  return Date.UTC(p.y, p.m - 1, p.d);
}

export function utcMsToIso(ms: number): string {
  const dt = new Date(ms);
  return formatIsoDate(dt.getUTCFullYear(), dt.getUTCMonth() + 1, dt.getUTCDate());
}

export function todayIsoDate(): string {
  const now = new Date();
  return formatIsoDate(now.getFullYear(), now.getMonth() + 1, now.getDate());
}

/** ISO weekday: 1 = Monday .. 7 = Sunday */
export function isoWeekday(iso: string): number {
  const p = parseIsoDate(iso);
  if (!p) {
    return 1;
  }
  const day = new Date(Date.UTC(p.y, p.m - 1, p.d)).getUTCDay();
  return day === 0 ? 7 : day;
}

export function diffCalendarDays(startIso: string, endIso: string): number {
  const s = dateToUtcMs(startIso);
  const e = dateToUtcMs(endIso);
  return Math.round((e - s) / 86_400_000);
}

export function addCalendarDays(iso: string, delta: number): string {
  const p = parseIsoDate(iso);
  if (!p) {
    return iso;
  }
  const ms = Date.UTC(p.y, p.m - 1, p.d + delta);
  return utcMsToIso(ms);
}

export function isWorkingDay(
  iso: string,
  workingWeekdays: ReadonlySet<number>,
  holidayDates: ReadonlySet<string>,
  ignoreNonWorkingDays = false,
): boolean {
  if (ignoreNonWorkingDays) {
    return true;
  }
  if (workingWeekdays.size === 0) {
    return !holidayDates.has(iso);
  }
  return workingWeekdays.has(isoWeekday(iso)) && !holidayDates.has(iso);
}

export function snapForwardWorkingDay(
  iso: string,
  workingWeekdays: ReadonlySet<number>,
  holidayDates: ReadonlySet<string>,
  ignoreNonWorkingDays = false,
): string {
  if (ignoreNonWorkingDays || workingWeekdays.size === 0) {
    return iso;
  }
  let cur = iso;
  for (let i = 0; i < 3660; i++) {
    if (isWorkingDay(cur, workingWeekdays, holidayDates, false)) {
      return cur;
    }
    cur = addCalendarDays(cur, 1);
  }
  return iso;
}

export function countWorkingDaysInclusive(
  startIso: string,
  dueIso: string,
  workingWeekdays: ReadonlySet<number>,
  holidayDates: ReadonlySet<string>,
  ignoreNonWorkingDays = false,
): number {
  const span = diffCalendarDays(startIso, dueIso);
  if (span < 0) {
    return 0;
  }
  if (ignoreNonWorkingDays || workingWeekdays.size === 0) {
    return span + 1;
  }
  let count = 0;
  for (let i = 0; i <= span; i++) {
    const d = addCalendarDays(startIso, i);
    if (isWorkingDay(d, workingWeekdays, holidayDates, false)) {
      count++;
    }
  }
  return count;
}

export function dueDateFromStartAndWorkingDuration(
  startIso: string,
  workingDuration: number,
  workingWeekdays: ReadonlySet<number>,
  holidayDates: ReadonlySet<string>,
  ignoreNonWorkingDays = false,
): string {
  if (workingDuration <= 1) {
    return snapForwardWorkingDay(startIso, workingWeekdays, holidayDates, ignoreNonWorkingDays);
  }
  let cur = snapForwardWorkingDay(startIso, workingWeekdays, holidayDates, ignoreNonWorkingDays);
  let remaining = workingDuration - 1;
  let guard = 0;
  while (remaining > 0 && guard < 3660) {
    guard++;
    cur = addCalendarDays(cur, 1);
    if (isWorkingDay(cur, workingWeekdays, holidayDates, ignoreNonWorkingDays)) {
      remaining--;
    }
  }
  return cur;
}

export function shiftDateRangePreservingDuration(
  startIso: string | null,
  dueIso: string | null,
  targetStartIso: string,
  workingWeekdays?: ReadonlySet<number>,
  holidayDates?: ReadonlySet<string>,
  ignoreNonWorkingDays = false,
): { start_date: string | null; due_date: string | null } {
  const effStart = startIso ?? dueIso;
  const effDue = dueIso ?? startIso;
  if (!effStart || !effDue) {
    return { start_date: targetStartIso, due_date: targetStartIso };
  }
  if (startIso && !dueIso) {
    return { start_date: targetStartIso, due_date: null };
  }
  if (!startIso && dueIso) {
    return { start_date: null, due_date: targetStartIso };
  }
  if (workingWeekdays && holidayDates && !ignoreNonWorkingDays && workingWeekdays.size > 0) {
    const workDur = Math.max(
      1,
      countWorkingDaysInclusive(effStart, effDue, workingWeekdays, holidayDates, false),
    );
    const snappedStart = snapForwardWorkingDay(
      targetStartIso,
      workingWeekdays,
      holidayDates,
      false,
    );
    const nextDue = dueDateFromStartAndWorkingDuration(
      snappedStart,
      workDur,
      workingWeekdays,
      holidayDates,
      false,
    );
    return { start_date: snappedStart, due_date: nextDue };
  }
  const calSpan = Math.max(0, diffCalendarDays(effStart, effDue));
  return {
    start_date: targetStartIso,
    due_date: addCalendarDays(targetStartIso, calSpan),
  };
}

/** Builds a Monday-first calendar grid (5 or 6 rows of 7 YYYY-MM-DD strings) for the given month. */
export function buildMonthGrid(year: number, month1Based: number): string[][] {
  const firstDay = formatIsoDate(year, month1Based, 1);
  const firstWd = isoWeekday(firstDay); // 1=Mon..7=Sun
  const gridStart = addCalendarDays(firstDay, -(firstWd - 1));

  const lastDayDate = new Date(Date.UTC(year, month1Based, 0));
  const lastDayIso = formatIsoDate(
    lastDayDate.getUTCFullYear(),
    lastDayDate.getUTCMonth() + 1,
    lastDayDate.getUTCDate(),
  );
  const totalSpan = diffCalendarDays(gridStart, lastDayIso) + 1;
  const weeks = Math.ceil(totalSpan / 7);

  const grid: string[][] = [];
  for (let w = 0; w < weeks; w++) {
    const row: string[] = [];
    for (let d = 0; d < 7; d++) {
      row.push(addCalendarDays(gridStart, w * 7 + d));
    }
    grid.push(row);
  }
  return grid;
}

/** Builds a 7-day Monday..Sunday array containing anchorIso. */
export function buildWeekRange(anchorIso: string): string[] {
  const wd = isoWeekday(anchorIso);
  const monday = addCalendarDays(anchorIso, -(wd - 1));
  return Array.from({ length: 7 }, (_, i) => addCalendarDays(monday, i));
}

export function shiftMonthAnchor(anchorIso: string, deltaMonths: number): string {
  const p = parseIsoDate(anchorIso);
  if (!p) {
    return anchorIso;
  }
  const dt = new Date(Date.UTC(p.y, p.m - 1 + deltaMonths, 1));
  return formatIsoDate(dt.getUTCFullYear(), dt.getUTCMonth() + 1, 1);
}
