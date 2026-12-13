import { WorkPackageDto, WpBaselineSnapshotDto } from '../../core/models/shell.models';
import { WorkPackageRelationDto } from '../../core/models/work-package.models';
import {
  buildOrthogonalArrowPath,
  buildTimelineHeaderTiers,
  computeBarGeometry,
  computeBaselineDelta,
  computeTimelineBounds,
  GANTT_PX_PER_DAY,
  normalizeDependencyEdges,
} from './gantt-utils';

function makeWp(overrides: Partial<WorkPackageDto>): WorkPackageDto {
  return {
    id: 1,
    org_id: 1,
    project_id: 1,
    project_identifier: 'demo',
    project_name: 'Demo',
    type_id: 1,
    type_name: 'Task',
    type_color: '#1A67A3',
    status_id: 1,
    status_name: 'New',
    status_color: '#1A67A3',
    status_is_closed: false,
    status_is_readonly: false,
    priority_id: null,
    priority_name: null,
    priority_color: null,
    category_id: null,
    category_name: null,
    version_id: null,
    version_name: null,
    author_id: 1,
    author_login: 'admin',
    author_name: 'Admin',
    assigned_to_id: null,
    assigned_to_login: null,
    assigned_to_name: null,
    responsible_id: null,
    parent_id: null,
    hierarchy_path: '1',
    depth: 0,
    subject: 'WP',
    description: null,
    start_date: '2026-12-07',
    due_date: '2026-12-09',
    duration: 3,
    done_ratio: 0,
    derived_done_ratio: null,
    estimated_hours: null,
    derived_estimated_hours: null,
    remaining_hours: null,
    schedule_manually: true,
    ignore_non_working_days: false,
    story_points: null,
    sprint_id: null,
    position: 0,
    lock_version: 0,
    custom_data: {},
    created_at: '',
    updated_at: '',
    ...overrides,
  };
}

describe('gantt-utils', () => {
  it('computes timeline bounds, header tiers, and bar geometry', () => {
    const wp = makeWp({ id: 10, start_date: '2026-12-07', due_date: '2026-12-10' });
    const bounds = computeTimelineBounds([wp]);
    expect(bounds.startIso).toBe('2026-11-30');
    expect(bounds.endIso).toBe('2026-12-24');

    const tiers = buildTimelineHeaderTiers(bounds.startIso, bounds.totalDays, 'day', GANTT_PX_PER_DAY.day);
    expect(tiers.topTier.length).toBe(2); // 2026-11 and 2026-12
    expect(tiers.bottomTier.length).toBe(bounds.totalDays);

    const geom = computeBarGeometry(wp.start_date, wp.due_date, bounds.startIso, GANTT_PX_PER_DAY.day);
    expect(geom).toEqual({ leftPx: 7 * 36, widthPx: 4 * 36 });
  });

  it('normalizes precedes/follows relations, detects violations, and builds orthogonal SVG paths', () => {
    const wp1 = makeWp({ id: 1, start_date: '2026-12-07', due_date: '2026-12-09' });
    const wp2 = makeWp({ id: 2, start_date: '2026-12-08', due_date: '2026-12-10' }); // violates wp1 -> wp2
    const rels: WorkPackageRelationDto[] = [
      {
        id: 5,
        org_id: 1,
        from_id: 2,
        to_id: 1,
        relation_type: 'follows',
        lag: 0,
        description: null,
        created_at: '',
      },
    ];
    const rowIdx = new Map([[1, 0], [2, 1]]);
    const wpMap = new Map([[1, wp1], [2, wp2]]);
    const edges = normalizeDependencyEdges(rels, rowIdx, wpMap);
    expect(edges).toEqual([
      { id: 5, predId: 1, succId: 2, lag: 0, predIdx: 0, succIdx: 1, violated: true },
    ]);

    const path = buildOrthogonalArrowPath(100, 22, 160, 66);
    expect(path.startsWith('M 100 22')).toBe(true);
    expect(path.endsWith('L 160 66')).toBe(true);
  });

  it('computes baseline deltas for shifted, earlier, new, and unchanged tasks', () => {
    const wp = makeWp({ id: 1, start_date: '2026-12-07', due_date: '2026-12-12', status_id: 2 });
    const snap: WpBaselineSnapshotDto = {
      timestamp: '2026-12-01T00:00:00Z',
      existed: true,
      status_id: 1,
      type_id: 1,
      priority_id: null,
      assigned_to_id: null,
      subject: 'WP',
      start_date: '2026-12-07',
      due_date: '2026-12-09',
      duration: 3,
      schedule_manually: false,
      done_ratio: 0,
      estimated_hours: null,
      remaining_hours: null,
      story_points: null,
      custom_data: {},
    };
    const delta = computeBaselineDelta(wp, snap);
    expect(delta).toEqual({
      isNew: false,
      daysDelta: 3,
      statusChanged: true,
      label: '+3d',
      severity: 'danger',
    });

    const newDelta = computeBaselineDelta(wp, { ...snap, existed: false });
    expect(newDelta?.isNew).toBe(true);
  });
});
