import {
  addCalendarDays,
  buildMonthGrid,
  buildWeekRange,
  countWorkingDaysInclusive,
  diffCalendarDays,
  isWorkingDay,
  isoWeekday,
  parseIsoDate,
  shiftDateRangePreservingDuration,
  shiftMonthAnchor,
} from './date-utils';

describe('date-utils', () => {
  it('parses valid ISO dates and rejects invalid dates', () => {
    expect(parseIsoDate('2026-12-07')).toEqual({ y: 2026, m: 12, d: 7 });
    expect(parseIsoDate('2026-02-30')).toBeNull();
    expect(parseIsoDate('not-a-date')).toBeNull();
  });

  it('computes ISO weekdays and calendar day arithmetic in UTC without drift', () => {
    // 2026-12-07 is Monday
    expect(isoWeekday('2026-12-07')).toBe(1);
    expect(isoWeekday('2026-12-13')).toBe(7);
    expect(addCalendarDays('2026-12-07', 4)).toBe('2026-12-11');
    expect(diffCalendarDays('2026-12-07', '2026-12-11')).toBe(4);
  });

  it('respects working weekdays and holiday dates', () => {
    const weekdays = new Set([1, 2, 3, 4, 5]);
    const holidays = new Set(['2026-12-08']); // Tuesday

    expect(isWorkingDay('2026-12-07', weekdays, holidays)).toBe(true);
    expect(isWorkingDay('2026-12-08', weekdays, holidays)).toBe(false);
    expect(isWorkingDay('2026-12-12', weekdays, holidays)).toBe(false); // Saturday
    expect(isWorkingDay('2026-12-08', weekdays, holidays, true)).toBe(true);

    expect(countWorkingDaysInclusive('2026-12-07', '2026-12-10', weekdays, holidays)).toBe(3);
  });

  it('shifts date ranges preserving working duration across holidays and weekends', () => {
    const weekdays = new Set([1, 2, 3, 4, 5]);
    const holidays = new Set(['2026-12-08']);

    // Original: Mon Dec 7..Thu Dec 10 (3 working days because Tue Dec 8 is holiday)
    // Shift onto Fri Dec 11 -> Fri Dec 11 (1), Mon Dec 14 (2), Tue Dec 15 (3)
    expect(
      shiftDateRangePreservingDuration('2026-12-07', '2026-12-10', '2026-12-11', weekdays, holidays),
    ).toEqual({ start_date: '2026-12-11', due_date: '2026-12-15' });

    // Ignore non-working days preserves calendar span
    expect(
      shiftDateRangePreservingDuration('2026-12-07', '2026-12-09', '2026-12-12', weekdays, holidays, true),
    ).toEqual({ start_date: '2026-12-12', due_date: '2026-12-14' });
  });

  it('builds Monday-first month grid and week range', () => {
    const grid = buildMonthGrid(2026, 12);
    expect(grid.length).toBeGreaterThanOrEqual(5);
    expect(grid[0][0]).toBe('2026-11-30'); // Mon before Tue Dec 1
    expect(grid[0][1]).toBe('2026-12-01');
    expect(buildWeekRange('2026-12-09')).toEqual([
      '2026-12-07',
      '2026-12-08',
      '2026-12-09',
      '2026-12-10',
      '2026-12-11',
      '2026-12-12',
      '2026-12-13',
    ]);
    expect(shiftMonthAnchor('2026-12-15', 1)).toBe('2027-01-01');
  });
});
