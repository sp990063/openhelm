import {
  addWidgetToGrid,
  normalizeGridWidgets,
  removeWidget,
  reorderWidgets,
  resizeWidget,
} from './dashboard-grid.util';
import { MY_PAGE_WIDGET_CATALOG } from './dashboard-grid.models';

describe('dashboard-grid.util', () => {
  it('normalizes legacy minimal widgets and adds/resizes/reorders/removes widgets cleanly', () => {
    const initial = normalizeGridWidgets(
      [{ id: 'pending_my_approval', identifier: 'pending_my_approval' }],
      4,
    );
    expect(initial.widgets[0].start_row).toBe(1);
    expect(initial.widgets[0].start_column).toBe(1);

    const def = MY_PAGE_WIDGET_CATALOG.find((c) => c.identifier === 'custom_text')!;
    const added = addWidgetToGrid(initial.widgets, def, 4);
    expect(added.widgets.length).toBe(2);

    const widened = resizeWidget(added.widgets, added.widgets[1].id, 1, 1, 4);
    const w2 = widened.widgets[1];
    expect((w2.end_column ?? 0) - (w2.start_column ?? 0)).toBeGreaterThanOrEqual(2);

    const reordered = reorderWidgets(widened.widgets, 0, 1, 4);
    expect(reordered.widgets[0].identifier).toBe('custom_text');

    const removed = removeWidget(reordered.widgets, reordered.widgets[0].id);
    expect(removed.widgets.length).toBe(1);
  });

  it('re-packs colliding adjacent widgets cleanly without overlap on resizeWidget', () => {
    const widgets = [
      {
        id: 'pending_my_approval',
        identifier: 'pending_my_approval',
        start_row: 1,
        end_row: 3,
        start_column: 1,
        end_column: 3,
        options: {},
      },
      {
        id: 'my_work_packages',
        identifier: 'my_work_packages',
        start_row: 1,
        end_row: 4,
        start_column: 3,
        end_column: 5,
        options: {},
      },
    ];

    const resized = resizeWidget(widgets, 'pending_my_approval', 1, 0, 4);
    const w1 = resized.widgets[0];
    const w2 = resized.widgets[1];
    expect(w1.start_column).toBe(1);
    expect(w1.end_column).toBe(4);

    const overlaps =
      w1.start_row! < w2.end_row! &&
      w1.end_row! > w2.start_row! &&
      w1.start_column! < w2.end_column! &&
      w1.end_column! > w2.start_column!;
    expect(overlaps).toBe(false);
    expect(resized.rowCount).toBeGreaterThanOrEqual(5);
  });

  it('shifts start_column left when widening a right-edge widget and avoids collisions', () => {
    const widgets = [
      {
        id: 'left_w',
        identifier: 'pending_my_approval',
        start_row: 1,
        end_row: 3,
        start_column: 1,
        end_column: 3,
        options: {},
      },
      {
        id: 'right_w',
        identifier: 'my_work_packages',
        start_row: 1,
        end_row: 4,
        start_column: 3,
        end_column: 5,
        options: {},
      },
    ];

    const step1 = resizeWidget(widgets, 'right_w', 1, 0, 4);
    const r1 = step1.widgets.find((w) => w.id === 'right_w')!;
    const l1 = step1.widgets.find((w) => w.id === 'left_w')!;
    expect(r1.start_column).toBe(2);
    expect(r1.end_column).toBe(5);
    expect(
      r1.start_row! < l1.end_row! &&
        r1.end_row! > l1.start_row! &&
        r1.start_column! < l1.end_column! &&
        r1.end_column! > l1.start_column!,
    ).toBe(false);

    const step2 = resizeWidget(step1.widgets, 'right_w', 1, 0, 4);
    const r2 = step2.widgets.find((w) => w.id === 'right_w')!;
    expect(r2.start_column).toBe(1);
    expect(r2.end_column).toBe(5);
  });
});
