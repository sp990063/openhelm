import { DashboardWidgetDto } from '../../../core/models/shell.models';
import { DashboardWidgetDefinition } from './dashboard-grid.models';

export interface GridLayoutResult {
  widgets: DashboardWidgetDto[];
  rowCount: number;
}

function collides(
  a: { start_row: number; end_row: number; start_column: number; end_column: number },
  b: { start_row: number; end_row: number; start_column: number; end_column: number },
): boolean {
  return (
    a.start_row < b.end_row &&
    a.end_row > b.start_row &&
    a.start_column < b.end_column &&
    a.end_column > b.start_column
  );
}

function computeRowCount(widgets: readonly DashboardWidgetDto[], minRows = 6): number {
  let maxRow = minRows;
  for (const w of widgets) {
    const end = (w.end_row ?? 2) - 1;
    if (end > maxRow) {
      maxRow = end;
    }
  }
  return Math.min(50, Math.max(1, maxRow));
}

function packWidgets(
  rawWidgets: readonly DashboardWidgetDto[],
  columnCount: number,
): DashboardWidgetDto[] {
  const placed: DashboardWidgetDto[] = [];
  for (let i = 0; i < rawWidgets.length; i++) {
    const w = rawWidgets[i];
    const colSpan = Math.min(
      columnCount,
      Math.max(1, (w.end_column ?? 3) - (w.start_column ?? 1)),
    );
    const rowSpan = Math.max(1, (w.end_row ?? 3) - (w.start_row ?? 1));

    let found: { sr: number; er: number; sc: number; ec: number } | null = null;
    for (let r = 1; r <= 50 && !found; r++) {
      for (let c = 1; c <= columnCount - colSpan + 1; c++) {
        const candidate = {
          start_row: r,
          end_row: r + rowSpan,
          start_column: c,
          end_column: c + colSpan,
        };
        const overlaps = placed.some((p) =>
          collides(candidate, {
            start_row: p.start_row!,
            end_row: p.end_row!,
            start_column: p.start_column!,
            end_column: p.end_column!,
          }),
        );
        if (!overlaps) {
          found = { sr: r, er: r + rowSpan, sc: c, ec: c + colSpan };
          break;
        }
      }
    }

    const slot = found ?? { sr: 1, er: 1 + rowSpan, sc: 1, ec: 1 + colSpan };
    placed.push({
      ...w,
      start_row: slot.sr,
      end_row: slot.er,
      start_column: slot.sc,
      end_column: slot.ec,
      options: w.options ?? {},
    });
  }
  return placed;
}

export function normalizeGridWidgets(
  widgets: readonly DashboardWidgetDto[],
  columnCount = 4,
): GridLayoutResult {
  const normalized: DashboardWidgetDto[] = [];
  const needPack: DashboardWidgetDto[] = [];

  for (const w of widgets) {
    if (
      typeof w.start_row === 'number' &&
      typeof w.end_row === 'number' &&
      typeof w.start_column === 'number' &&
      typeof w.end_column === 'number' &&
      w.start_row >= 1 &&
      w.end_row > w.start_row &&
      w.start_column >= 1 &&
      w.end_column > w.start_column &&
      w.end_column <= columnCount + 1 &&
      !normalized.some((p) =>
        collides(
          {
            start_row: w.start_row!,
            end_row: w.end_row!,
            start_column: w.start_column!,
            end_column: w.end_column!,
          },
          {
            start_row: p.start_row!,
            end_row: p.end_row!,
            start_column: p.start_column!,
            end_column: p.end_column!,
          },
        ),
      )
    ) {
      normalized.push({ ...w, options: w.options ?? {} });
    } else {
      needPack.push(w);
    }
  }

  if (needPack.length === 0) {
    return {
      widgets: normalized,
      rowCount: computeRowCount(normalized),
    };
  }

  const allPacked = packWidgets(widgets, columnCount);
  return {
    widgets: allPacked,
    rowCount: computeRowCount(allPacked),
  };
}

export function addWidgetToGrid(
  widgets: readonly DashboardWidgetDto[],
  def: DashboardWidgetDefinition,
  columnCount = 4,
): GridLayoutResult {
  const existingIds = new Set(widgets.map((w) => w.id));
  let suffix = widgets.length + 1;
  let newId = `${def.identifier}_${suffix}`;
  while (existingIds.has(newId)) {
    suffix++;
    newId = `${def.identifier}_${suffix}`;
  }

  const normalized = normalizeGridWidgets(widgets, columnCount).widgets;
  const colSpan = Math.min(columnCount, Math.max(1, def.defaultColSpan));
  const rowSpan = Math.max(1, def.defaultRowSpan);

  let found: { sr: number; er: number; sc: number; ec: number } | null = null;
  for (let r = 1; r <= 50 && !found; r++) {
    for (let c = 1; c <= columnCount - colSpan + 1; c++) {
      const candidate = {
        start_row: r,
        end_row: r + rowSpan,
        start_column: c,
        end_column: c + colSpan,
      };
      if (
        !normalized.some((p) =>
          collides(candidate, {
            start_row: p.start_row!,
            end_row: p.end_row!,
            start_column: p.start_column!,
            end_column: p.end_column!,
          }),
        )
      ) {
        found = { sr: r, er: r + rowSpan, sc: c, ec: c + colSpan };
        break;
      }
    }
  }

  const maxEnd = normalized.reduce((acc, w) => Math.max(acc, w.end_row ?? 1), 1);
  const slot = found ?? { sr: maxEnd, er: maxEnd + rowSpan, sc: 1, ec: 1 + colSpan };
  const next: DashboardWidgetDto[] = [
    ...normalized,
    {
      id: newId,
      identifier: def.identifier,
      title: def.defaultTitle,
      start_row: slot.sr,
      end_row: slot.er,
      start_column: slot.sc,
      end_column: slot.ec,
      options: { ...(def.defaultOptions ?? {}) },
    },
  ];
  return {
    widgets: next,
    rowCount: computeRowCount(next),
  };
}

export function resizeWidget(
  widgets: readonly DashboardWidgetDto[],
  widgetId: string,
  deltaCols: number,
  deltaRows: number,
  columnCount = 4,
): GridLayoutResult {
  const normalized = normalizeGridWidgets(widgets, columnCount).widgets;
  const targetIdx = normalized.findIndex((w) => w.id === widgetId);
  if (targetIdx === -1) {
    return {
      widgets: normalized,
      rowCount: computeRowCount(normalized),
    };
  }

  const target = normalized[targetIdx];
  const sc = target.start_column ?? 1;
  const sr = target.start_row ?? 1;
  const curCols = Math.max(1, (target.end_column ?? sc + 1) - sc);
  const curRows = Math.max(1, (target.end_row ?? sr + 1) - sr);
  const newCols = Math.max(1, Math.min(columnCount, curCols + deltaCols));
  const newRows = Math.max(1, Math.min(8, curRows + deltaRows));
  const newSc = sc + newCols > columnCount + 1 ? Math.max(1, columnCount - newCols + 1) : sc;

  const resizedTarget: DashboardWidgetDto = {
    ...target,
    start_row: sr,
    end_row: sr + newRows,
    start_column: newSc,
    end_column: newSc + newCols,
  };

  const placed: DashboardWidgetDto[] = [resizedTarget];
  const resultById = new Map<string, DashboardWidgetDto>([[resizedTarget.id, resizedTarget]]);
  const displaced: DashboardWidgetDto[] = [];

  for (const w of normalized) {
    if (w.id === widgetId) {
      continue;
    }
    const rect = {
      start_row: w.start_row!,
      end_row: w.end_row!,
      start_column: w.start_column!,
      end_column: w.end_column!,
    };
    const overlapsPlaced = placed.some((p) =>
      collides(rect, {
        start_row: p.start_row!,
        end_row: p.end_row!,
        start_column: p.start_column!,
        end_column: p.end_column!,
      }),
    );
    if (!overlapsPlaced) {
      placed.push(w);
      resultById.set(w.id, w);
    } else {
      displaced.push(w);
    }
  }

  for (const w of displaced) {
    const colSpan = Math.min(columnCount, Math.max(1, (w.end_column ?? 3) - (w.start_column ?? 1)));
    const rowSpan = Math.max(1, (w.end_row ?? 3) - (w.start_row ?? 1));

    let found: { sr: number; er: number; sc: number; ec: number } | null = null;
    for (let r = 1; r <= 50 && !found; r++) {
      for (let c = 1; c <= columnCount - colSpan + 1; c++) {
        const candidate = {
          start_row: r,
          end_row: r + rowSpan,
          start_column: c,
          end_column: c + colSpan,
        };
        const overlaps = placed.some((p) =>
          collides(candidate, {
            start_row: p.start_row!,
            end_row: p.end_row!,
            start_column: p.start_column!,
            end_column: p.end_column!,
          }),
        );
        if (!overlaps) {
          found = { sr: r, er: r + rowSpan, sc: c, ec: c + colSpan };
          break;
        }
      }
    }

    const maxEnd = placed.reduce((acc, p) => Math.max(acc, p.end_row ?? 1), 1);
    const slot = found ?? { sr: maxEnd, er: maxEnd + rowSpan, sc: 1, ec: 1 + colSpan };
    const packedWidget: DashboardWidgetDto = {
      ...w,
      start_row: slot.sr,
      end_row: slot.er,
      start_column: slot.sc,
      end_column: slot.ec,
      options: w.options ?? {},
    };
    placed.push(packedWidget);
    resultById.set(w.id, packedWidget);
  }

  const next = normalized.map((w) => resultById.get(w.id)!);
  return {
    widgets: next,
    rowCount: computeRowCount(next),
  };
}

export function reorderWidgets(
  widgets: readonly DashboardWidgetDto[],
  fromIndex: number,
  toIndex: number,
  columnCount = 4,
): GridLayoutResult {
  const normalized = [...normalizeGridWidgets(widgets, columnCount).widgets];
  if (
    fromIndex < 0 ||
    toIndex < 0 ||
    fromIndex >= normalized.length ||
    toIndex >= normalized.length ||
    fromIndex === toIndex
  ) {
    return {
      widgets: normalized,
      rowCount: computeRowCount(normalized),
    };
  }
  const [moved] = normalized.splice(fromIndex, 1);
  normalized.splice(toIndex, 0, moved);
  const packed = packWidgets(normalized, columnCount);
  return {
    widgets: packed,
    rowCount: computeRowCount(packed),
  };
}

export function removeWidget(
  widgets: readonly DashboardWidgetDto[],
  widgetId: string,
): GridLayoutResult {
  const next = widgets.filter((w) => w.id !== widgetId);
  return {
    widgets: next,
    rowCount: computeRowCount(next),
  };
}
