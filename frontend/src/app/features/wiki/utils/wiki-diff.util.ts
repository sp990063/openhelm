export interface VisualDiffRow {
  type: 'unchanged' | 'added' | 'removed';
  lineNumberLeft: number | null;
  lineNumberRight: number | null;
  text: string;
}

/**
 * Clean-room LCS line-level diff for Wiki revision comparison.
 */
export function computeVisualLineDiff(fromText: string, toText: string): VisualDiffRow[] {
  const oldLines = fromText ? fromText.replace(/\r\n/g, '\n').split('\n') : [];
  const newLines = toText ? toText.replace(/\r\n/g, '\n').split('\n') : [];
  const n = oldLines.length;
  const m = newLines.length;

  let prefix = 0;
  while (prefix < n && prefix < m && oldLines[prefix] === newLines[prefix]) {
    prefix++;
  }

  let suffix = 0;
  while (
    suffix < n - prefix &&
    suffix < m - prefix &&
    oldLines[n - 1 - suffix] === newLines[m - 1 - suffix]
  ) {
    suffix++;
  }

  const rows: VisualDiffRow[] = [];
  for (let i = 0; i < prefix; i++) {
    rows.push({
      type: 'unchanged',
      lineNumberLeft: i + 1,
      lineNumberRight: i + 1,
      text: oldLines[i],
    });
  }

  const oldMid = oldLines.slice(prefix, n - suffix);
  const newMid = newLines.slice(prefix, m - suffix);
  const mn = oldMid.length;
  const mm = newMid.length;

  if (mn > 0 && mm > 0 && mn * mm <= 100_000) {
    const cols = mm + 1;
    const dp = new Int32Array((mn + 1) * cols);
    for (let i = mn - 1; i >= 0; i--) {
      for (let j = mm - 1; j >= 0; j--) {
        if (oldMid[i] === newMid[j]) {
          dp[i * cols + j] = dp[(i + 1) * cols + (j + 1)] + 1;
        } else {
          const down = dp[(i + 1) * cols + j];
          const right = dp[i * cols + (j + 1)];
          dp[i * cols + j] = down >= right ? down : right;
        }
      }
    }
    let i = 0;
    let j = 0;
    while (i < mn && j < mm) {
      if (oldMid[i] === newMid[j]) {
        rows.push({
          type: 'unchanged',
          lineNumberLeft: prefix + i + 1,
          lineNumberRight: prefix + j + 1,
          text: oldMid[i],
        });
        i++;
        j++;
      } else if (dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)]) {
        rows.push({
          type: 'removed',
          lineNumberLeft: prefix + i + 1,
          lineNumberRight: null,
          text: oldMid[i],
        });
        i++;
      } else {
        rows.push({
          type: 'added',
          lineNumberLeft: null,
          lineNumberRight: prefix + j + 1,
          text: newMid[j],
        });
        j++;
      }
    }
    while (i < mn) {
      rows.push({
        type: 'removed',
        lineNumberLeft: prefix + i + 1,
        lineNumberRight: null,
        text: oldMid[i],
      });
      i++;
    }
    while (j < mm) {
      rows.push({
        type: 'added',
        lineNumberLeft: null,
        lineNumberRight: prefix + j + 1,
        text: newMid[j],
      });
      j++;
    }
  } else {
    for (let i = 0; i < mn; i++) {
      rows.push({
        type: 'removed',
        lineNumberLeft: prefix + i + 1,
        lineNumberRight: null,
        text: oldMid[i],
      });
    }
    for (let j = 0; j < mm; j++) {
      rows.push({
        type: 'added',
        lineNumberLeft: null,
        lineNumberRight: prefix + j + 1,
        text: newMid[j],
      });
    }
  }

  for (let k = 0; k < suffix; k++) {
    rows.push({
      type: 'unchanged',
      lineNumberLeft: n - suffix + k + 1,
      lineNumberRight: m - suffix + k + 1,
      text: oldLines[n - suffix + k],
    });
  }

  return rows;
}
