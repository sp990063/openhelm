import { computeVisualLineDiff } from './wiki-diff.util';

describe('computeVisualLineDiff', () => {
  it('detects unchanged, removed, and added lines accurately', () => {
    const rows = computeVisualLineDiff('a\nb\nc', 'a\nb-edited\nc\nd');
    expect(rows.map((r) => r.type)).toEqual(['unchanged', 'removed', 'added', 'unchanged', 'added']);
    expect(rows[1].text).toBe('b');
    expect(rows[2].text).toBe('b-edited');
    expect(rows[4].text).toBe('d');
  });
});
