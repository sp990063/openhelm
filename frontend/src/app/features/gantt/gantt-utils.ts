import { WorkPackageDto, WpBaselineSnapshotDto } from '../../core/models/shell.models';
import { WorkPackageRelationDto } from '../../core/models/work-package.models';
import {
  addCalendarDays,
  diffCalendarDays,
  parseIsoDate,
  todayIsoDate,
} from '../../shared/scheduling/date-utils';

export type GanttZoomLevel = 'day' | 'week' | 'month' | 'quarter';

export const GANTT_PX_PER_DAY: Record<GanttZoomLevel, number> = {
  day: 36,
  week: 18,
  month: 6,
  quarter: 2.5,
};

export const GANTT_ROW_HEIGHT = 44;

export interface TimelineBounds {
  startIso: string;
  endIso: string;
  totalDays: number;
}

export interface TimelineTierCell {
  key: string;
  label: string;
  leftPx: number;
  widthPx: number;
}

export interface BarGeometry {
  leftPx: number;
  widthPx: number;
}

export interface NormalizedDependencyEdge {
  id: number;
  predId: number;
  succId: number;
  lag: number;
  predIdx: number;
  succIdx: number;
  violated: boolean;
}

export interface BaselineDeltaInfo {
  isNew: boolean;
  daysDelta: number | null;
  statusChanged: boolean;
  label: string;
  severity: 'danger' | 'success' | 'info' | 'secondary';
}

export function computeTimelineBounds(
  items: WorkPackageDto[],
  baselinesByWp: Record<string, WpBaselineSnapshotDto[]> = {},
): TimelineBounds {
  const today = todayIsoDate();
  let minIso: string | null = null;
  let maxIso: string | null = null;

  const consider = (d: string | null | undefined) => {
    if (!d) {
      return;
    }
    if (!minIso || d < minIso) {
      minIso = d;
    }
    if (!maxIso || d > maxIso) {
      maxIso = d;
    }
  };

  for (const wp of items) {
    consider(wp.start_date);
    consider(wp.due_date);
    const snaps = baselinesByWp[String(wp.id)];
    if (snaps && snaps[0] && snaps[0].existed) {
      consider(snaps[0].start_date);
      consider(snaps[0].due_date);
    }
  }

  if (!minIso || !maxIso) {
    const startIso = addCalendarDays(today, -7);
    const endIso = addCalendarDays(today, 28);
    return { startIso, endIso, totalDays: diffCalendarDays(startIso, endIso) + 1 };
  }

  const startIso = addCalendarDays(minIso, -7);
  const endIso = addCalendarDays(maxIso, 14);
  const totalDays = Math.max(21, diffCalendarDays(startIso, endIso) + 1);
  return { startIso, endIso, totalDays };
}

export function buildTimelineHeaderTiers(
  startIso: string,
  totalDays: number,
  zoom: GanttZoomLevel,
  pxPerDay: number,
): { topTier: TimelineTierCell[]; bottomTier: TimelineTierCell[] } {
  const topTier: TimelineTierCell[] = [];
  const bottomTier: TimelineTierCell[] = [];

  if (zoom === 'day') {
    let curMonthKey = '';
    let monthStartCol = 0;
    for (let i = 0; i < totalDays; i++) {
      const iso = addCalendarDays(startIso, i);
      const p = parseIsoDate(iso);
      const mKey = p ? `${p.y}-${String(p.m).padStart(2, '0')}` : iso.slice(0, 7);
      if (mKey !== curMonthKey) {
        if (curMonthKey) {
          topTier.push({
            key: `m-${curMonthKey}-${monthStartCol}`,
            label: curMonthKey,
            leftPx: monthStartCol * pxPerDay,
            widthPx: (i - monthStartCol) * pxPerDay,
          });
        }
        curMonthKey = mKey;
        monthStartCol = i;
      }
      bottomTier.push({
        key: `d-${iso}`,
        label: String(p?.d ?? iso.slice(8)),
        leftPx: i * pxPerDay,
        widthPx: pxPerDay,
      });
    }
    if (curMonthKey) {
      topTier.push({
        key: `m-${curMonthKey}-${monthStartCol}`,
        label: curMonthKey,
        leftPx: monthStartCol * pxPerDay,
        widthPx: (totalDays - monthStartCol) * pxPerDay,
      });
    }
    return { topTier, bottomTier };
  }

  if (zoom === 'week') {
    let curMonthKey = '';
    let monthStartCol = 0;
    for (let i = 0; i < totalDays; i++) {
      const iso = addCalendarDays(startIso, i);
      const mKey = iso.slice(0, 7);
      if (mKey !== curMonthKey) {
        if (curMonthKey) {
          topTier.push({
            key: `m-${curMonthKey}-${monthStartCol}`,
            label: curMonthKey,
            leftPx: monthStartCol * pxPerDay,
            widthPx: (i - monthStartCol) * pxPerDay,
          });
        }
        curMonthKey = mKey;
        monthStartCol = i;
      }
    }
    if (curMonthKey) {
      topTier.push({
        key: `m-${curMonthKey}-${monthStartCol}`,
        label: curMonthKey,
        leftPx: monthStartCol * pxPerDay,
        widthPx: (totalDays - monthStartCol) * pxPerDay,
      });
    }

    for (let i = 0; i < totalDays; i += 7) {
      const span = Math.min(7, totalDays - i);
      const iso = addCalendarDays(startIso, i);
      bottomTier.push({
        key: `w-${iso}`,
        label: iso.slice(5),
        leftPx: i * pxPerDay,
        widthPx: span * pxPerDay,
      });
    }
    return { topTier, bottomTier };
  }

  if (zoom === 'month') {
    let curYear = '';
    let yearStart = 0;
    let curMonth = '';
    let monthStart = 0;
    for (let i = 0; i < totalDays; i++) {
      const iso = addCalendarDays(startIso, i);
      const y = iso.slice(0, 4);
      const m = iso.slice(0, 7);
      if (y !== curYear) {
        if (curYear) {
          topTier.push({
            key: `y-${curYear}-${yearStart}`,
            label: curYear,
            leftPx: yearStart * pxPerDay,
            widthPx: (i - yearStart) * pxPerDay,
          });
        }
        curYear = y;
        yearStart = i;
      }
      if (m !== curMonth) {
        if (curMonth) {
          bottomTier.push({
            key: `m-${curMonth}-${monthStart}`,
            label: curMonth.slice(5),
            leftPx: monthStart * pxPerDay,
            widthPx: (i - monthStart) * pxPerDay,
          });
        }
        curMonth = m;
        monthStart = i;
      }
    }
    if (curYear) {
      topTier.push({
        key: `y-${curYear}-${yearStart}`,
        label: curYear,
        leftPx: yearStart * pxPerDay,
        widthPx: (totalDays - yearStart) * pxPerDay,
      });
    }
    if (curMonth) {
      bottomTier.push({
        key: `m-${curMonth}-${monthStart}`,
        label: curMonth.slice(5),
        leftPx: monthStart * pxPerDay,
        widthPx: (totalDays - monthStart) * pxPerDay,
      });
    }
    return { topTier, bottomTier };
  }

  // quarter
  let curYear = '';
  let yearStart = 0;
  let curQ = '';
  let qStart = 0;
  for (let i = 0; i < totalDays; i++) {
    const iso = addCalendarDays(startIso, i);
    const p = parseIsoDate(iso);
    const y = iso.slice(0, 4);
    const q = p ? `${y}-Q${Math.floor((p.m - 1) / 3) + 1}` : `${y}-Q1`;
    if (y !== curYear) {
      if (curYear) {
        topTier.push({
          key: `y-${curYear}-${yearStart}`,
          label: curYear,
          leftPx: yearStart * pxPerDay,
          widthPx: (i - yearStart) * pxPerDay,
        });
      }
      curYear = y;
      yearStart = i;
    }
    if (q !== curQ) {
      if (curQ) {
        bottomTier.push({
          key: `q-${curQ}-${qStart}`,
          label: curQ.slice(5),
          leftPx: qStart * pxPerDay,
          widthPx: (i - qStart) * pxPerDay,
        });
      }
      curQ = q;
      qStart = i;
    }
  }
  if (curYear) {
    topTier.push({
      key: `y-${curYear}-${yearStart}`,
      label: curYear,
      leftPx: yearStart * pxPerDay,
      widthPx: (totalDays - yearStart) * pxPerDay,
    });
  }
  if (curQ) {
    bottomTier.push({
      key: `q-${curQ}-${qStart}`,
      label: curQ.slice(5),
      leftPx: qStart * pxPerDay,
      widthPx: (totalDays - qStart) * pxPerDay,
    });
  }
  return { topTier, bottomTier };
}

export function computeBarGeometry(
  startIso: string | null,
  dueIso: string | null,
  timelineStartIso: string,
  pxPerDay: number,
): BarGeometry | null {
  const effStart = startIso ?? dueIso;
  const effDue = dueIso ?? startIso;
  if (!effStart || !effDue) {
    return null;
  }
  const offsetDays = diffCalendarDays(timelineStartIso, effStart);
  const spanDays = Math.max(1, diffCalendarDays(effStart, effDue) + 1);
  return {
    leftPx: offsetDays * pxPerDay,
    widthPx: Math.max(pxPerDay, spanDays * pxPerDay),
  };
}

export function normalizeDependencyEdges(
  relations: WorkPackageRelationDto[],
  rowIndexById: Map<number, number>,
  wpById: Map<number, WorkPackageDto>,
): NormalizedDependencyEdge[] {
  const edges: NormalizedDependencyEdge[] = [];
  for (const r of relations) {
    if (r.relation_type !== 'precedes' && r.relation_type !== 'follows') {
      continue;
    }
    const predId = r.relation_type === 'follows' ? r.to_id : r.from_id;
    const succId = r.relation_type === 'follows' ? r.from_id : r.to_id;
    const predIdx = rowIndexById.get(predId);
    const succIdx = rowIndexById.get(succId);
    if (predIdx === undefined || succIdx === undefined) {
      continue;
    }
    const predWp = wpById.get(predId);
    const succWp = wpById.get(succId);
    const lag = r.lag ?? 0;

    let violated = false;
    const predAnchor = predWp?.due_date ?? predWp?.start_date;
    const succStart = succWp?.start_date ?? succWp?.due_date;
    if (predAnchor && succStart) {
      const gap = diffCalendarDays(predAnchor, succStart);
      if (gap < 1 + lag) {
        violated = true;
      }
    }

    edges.push({
      id: r.id,
      predId,
      succId,
      lag,
      predIdx,
      succIdx,
      violated,
    });
  }
  return edges;
}

export function buildOrthogonalArrowPath(x1: number, y1: number, x2: number, y2: number): string {
  const stub = 10;
  if (x2 >= x1 + stub * 2) {
    const midX = x1 + (x2 - x1) / 2;
    return `M ${x1} ${y1} L ${midX} ${y1} L ${midX} ${y2} L ${x2} ${y2}`;
  }
  const midY = y1 < y2 ? y1 + GANTT_ROW_HEIGHT / 2 : y1 - GANTT_ROW_HEIGHT / 2;
  return `M ${x1} ${y1} L ${x1 + stub} ${y1} L ${x1 + stub} ${midY} L ${x2 - stub} ${midY} L ${x2 - stub} ${y2} L ${x2} ${y2}`;
}

export function computeBaselineDelta(
  wp: WorkPackageDto,
  snap: WpBaselineSnapshotDto | undefined,
): BaselineDeltaInfo | null {
  if (!snap) {
    return null;
  }
  if (!snap.existed) {
    return {
      isNew: true,
      daysDelta: null,
      statusChanged: false,
      label: 'NEW',
      severity: 'info',
    };
  }
  const statusChanged = snap.status_id !== null && snap.status_id !== wp.status_id;
  const curEnd = wp.due_date ?? wp.start_date;
  const oldEnd = snap.due_date ?? snap.start_date;
  let daysDelta: number | null = null;
  if (curEnd && oldEnd) {
    daysDelta = diffCalendarDays(oldEnd, curEnd);
  } else {
    const curStart = wp.start_date;
    const oldStart = snap.start_date;
    if (curStart && oldStart) {
      daysDelta = diffCalendarDays(oldStart, curStart);
    }
  }

  if (daysDelta !== null && daysDelta > 0) {
    return {
      isNew: false,
      daysDelta,
      statusChanged,
      label: `+${daysDelta}d`,
      severity: 'danger',
    };
  }
  if (daysDelta !== null && daysDelta < 0) {
    return {
      isNew: false,
      daysDelta,
      statusChanged,
      label: `${daysDelta}d`,
      severity: 'success',
    };
  }
  return {
    isNew: false,
    daysDelta: 0,
    statusChanged,
    label: '0d',
    severity: statusChanged ? 'info' : 'secondary',
  };
}
