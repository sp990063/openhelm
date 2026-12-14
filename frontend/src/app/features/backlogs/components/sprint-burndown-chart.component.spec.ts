import { TestBed } from '@angular/core/testing';
import { provideTestTransloco, ZONELESS_TEST_PROVIDERS } from '../../../testing/testing-helpers';
import { SprintBurndownChartComponent } from './sprint-burndown-chart.component';

describe('SprintBurndownChartComponent', () => {
  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [SprintBurndownChartComponent, provideTestTransloco()],
      providers: [...ZONELESS_TEST_PROVIDERS],
    }).compileComponents();
  });

  it('renders SVG chart with remaining, guideline, and projection series polylines', () => {
    const fixture = TestBed.createComponent(SprintBurndownChartComponent);
    fixture.componentInstance.data = {
      sprint_id: 1,
      sprint_name: 'Sprint Alpha',
      status: 'active',
      start_date: '2026-07-01',
      finish_date: '2026-07-14',
      unit: 'story_points',
      step: 'day',
      charted_from: '2026-07-01T00:00:00Z',
      charted_until: '2026-07-14T23:59:59Z',
      measured_until: '2026-07-07T12:00:00Z',
      planned_finish: '2026-07-14T23:59:59Z',
      initial_value: 20,
      remaining_value: 12,
      completed_value: 8,
      remaining: [
        { at: '2026-07-01T00:00:00Z', value: 20 },
        { at: '2026-07-07T12:00:00Z', value: 12 },
      ],
      guideline: [
        { at: '2026-07-01T00:00:00Z', value: 20 },
        { at: '2026-07-14T23:59:59Z', value: 0 },
      ],
      projection: [
        { at: '2026-07-07T12:00:00Z', value: 12 },
        { at: '2026-07-14T23:59:59Z', value: 0 },
      ],
      non_working_intervals: [{ start: '2026-07-04', end: '2026-07-05' }],
    };
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="sprint-burndown-chart"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="burndown-series-remaining"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="burndown-series-guideline"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="burndown-series-projection"]')).toBeTruthy();
    expect(el.textContent).toContain('20');
    expect(el.textContent).toContain('12');
    expect(el.textContent).toContain('Remaining');
    expect(el.textContent).toContain('Guideline');
    expect(el.textContent).toContain('Projection');
  });

  it('renders same-day low-scope sprint without NG0955 duplicate track key errors', () => {
    const fixture = TestBed.createComponent(SprintBurndownChartComponent);
    fixture.componentInstance.data = {
      sprint_id: 2,
      sprint_name: 'Same Day Sprint',
      status: 'active',
      start_date: '2026-07-01',
      finish_date: '2026-07-01',
      unit: 'story_points',
      step: 'hour',
      charted_from: '2026-07-01T00:00:00Z',
      charted_until: '2026-07-01T23:59:59Z',
      measured_until: '2026-07-01T02:00:00Z',
      planned_finish: '2026-07-01T23:59:59Z',
      initial_value: 1,
      remaining_value: 1,
      completed_value: 0,
      remaining: [
        { at: '2026-07-01T00:00:00Z', value: 0 },
        { at: '2026-07-01T02:00:00Z', value: 1 },
      ],
      guideline: [
        { at: '2026-07-01T00:00:00Z', value: 1 },
        { at: '2026-07-01T23:59:59Z', value: 0 },
      ],
      projection: [],
      non_working_intervals: [],
    };
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="burndown-series-guideline"]')).toBeTruthy();
    expect(el.querySelector('[data-testid="burndown-series-remaining"]')).toBeTruthy();
  });
});
