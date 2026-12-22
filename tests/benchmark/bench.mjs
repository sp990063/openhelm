#!/usr/bin/env node
import fs from 'node:fs';
import { performance } from 'node:perf_hooks';

const BASE_URL = (process.env.BENCH_BASE_URL || 'http://127.0.0.1:18100').replace(/\/+$/, '');
const ADMIN_LOGIN = process.env.BENCH_ADMIN_LOGIN || 'admin';
const ADMIN_PASSWORD = process.env.BENCH_ADMIN_PASSWORD || '';
const REPORT_JSON = process.env.BENCH_REPORT_JSON || '';
const WARMUP_ITERS = Number(process.env.BENCH_WARMUP_ITERS || 5);
const SEQ_ITERS = Number(process.env.BENCH_SEQ_ITERS || 40);
const CONCURRENT_WORKERS = Number(process.env.BENCH_WORKERS || 8);
const CONCURRENT_DURATION_MS = Number(process.env.BENCH_CONCURRENT_MS || 10000);

if (!ADMIN_PASSWORD) {
  console.error('BENCH_ADMIN_PASSWORD env var is required');
  process.exit(1);
}

function percentile(sorted, p) {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[idx];
}

function summarize(samples, totalElapsedMs, extra = {}) {
  const sorted = [...samples].sort((a, b) => a - b);
  const sum = sorted.reduce((acc, v) => acc + v, 0);
  const rps = totalElapsedMs > 0 ? (samples.length / (totalElapsedMs / 1000)) : 0;
  return {
    count: samples.length,
    min: Number((sorted[0] ?? 0).toFixed(2)),
    p50: Number(percentile(sorted, 50).toFixed(2)),
    p95: Number(percentile(sorted, 95).toFixed(2)),
    p99: Number(percentile(sorted, 99).toFixed(2)),
    max: Number((sorted[sorted.length - 1] ?? 0).toFixed(2)),
    mean: Number((samples.length ? sum / samples.length : 0).toFixed(2)),
    rps: Number(rps.toFixed(2)),
    ...extra,
  };
}

async function apiGet(path, token) {
  const t0 = performance.now();
  const res = await fetch(`${BASE_URL}${path}`, {
    headers: {
      Authorization: `Bearer ${token}`,
      Accept: 'application/json',
    },
  });
  const text = await res.text();
  const elapsedMs = performance.now() - t0;
  if (!res.ok) {
    throw new Error(`GET ${path} -> HTTP ${res.status}: ${text.slice(0, 300)}`);
  }
  const data = JSON.parse(text);
  return { elapsedMs, bytes: Buffer.byteLength(text, 'utf8'), data };
}

async function login() {
  const res = await fetch(`${BASE_URL}/api/v1/auth/login`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ login: ADMIN_LOGIN, password: ADMIN_PASSWORD }),
  });
  const body = await res.json();
  if (!res.ok || !body.access_token) {
    throw new Error(`Login failed: HTTP ${res.status} ${JSON.stringify(body)}`);
  }
  return body.access_token;
}

async function runSequential(name, fn, checkFn, threshold) {
  for (let i = 0; i < WARMUP_ITERS; i++) {
    const r = await fn(i);
    checkFn(r.data);
  }
  const samples = [];
  let totalBytes = 0;
  let lastRows = 0;
  let lastTotal = null;
  const wallStart = performance.now();
  for (let i = 0; i < SEQ_ITERS; i++) {
    const r = await fn(i);
    checkFn(r.data);
    samples.push(r.elapsedMs);
    totalBytes += r.bytes;
    lastRows = Array.isArray(r.data.items) ? r.data.items.length : 0;
    lastTotal = r.data.total ?? null;
  }
  const wallMs = performance.now() - wallStart;
  const stats = summarize(samples, wallMs, {
    avg_bytes: Math.round(totalBytes / samples.length),
    rows: lastRows,
    total: lastTotal,
    threshold,
  });
  const passed =
    stats.p50 <= threshold.p50 &&
    stats.p95 <= threshold.p95 &&
    stats.p99 <= threshold.p99;
  return { name, ...stats, passed };
}

async function main() {
  const token = await login();

  // Sanity check 100k dataset
  const sanity = await apiGet('/api/v1/work-packages?project_id=100&include_subprojects=true&limit=1', token);
  if (sanity.data.total !== 100000) {
    throw new Error(`Expected 100000 WPs under bench-root (project_id=100), got ${sanity.data.total}`);
  }

  // Pre-collect 5 consecutive cursor URLs for B2 (Tree Table virtual scroll on 40k project)
  const b2Paths = [];
  let cursor = '';
  for (let p = 0; p < 5; p++) {
    const q = `/api/v1/work-packages?project_id=101&include_subprojects=false&show_hierarchies=true&limit=50${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ''}`;
    const r = await apiGet(q, token);
    if (!r.data.next_cursor) {
      throw new Error(`Expected next_cursor on B2 page ${p}`);
    }
    b2Paths.push(q);
    cursor = r.data.next_cursor;
  }

  const b1Path = '/api/v1/work-packages?project_id=100&include_subprojects=true&show_hierarchies=true&limit=50';
  const b3aFilters = encodeURIComponent(JSON.stringify([
    { field: 'status', operator: 'o', values: [] },
    { field: 'custom_field_101', operator: '=', values: ['Gateway'] },
    { field: 'custom_field_102', operator: '>=', values: ['10'] },
  ]));
  const b3aPath = `/api/v1/work-packages?project_id=100&include_subprojects=true&filters=${b3aFilters}&sort_by=${encodeURIComponent('priority_id:desc,due_date:asc')}&limit=50`;
  const b3bPath = `/api/v1/work-packages?project_id=100&include_subprojects=true&group_by=status_id&show_sums=true&sort_by=${encodeURIComponent('updated_at:desc')}&limit=50`;
  const b4Filters = encodeURIComponent(JSON.stringify([
    { field: 'search', operator: '~', values: ['Gateway'] },
  ]));
  const b4Path = `/api/v1/work-packages?project_id=100&include_subprojects=true&filters=${b4Filters}&limit=50`;
  const b5Filters = encodeURIComponent(JSON.stringify([
    { field: 'dates_interval', operator: '<>d', values: ['2026-06-01', '2026-12-31'] },
  ]));
  const b5aPath = `/api/v1/work-packages?project_id=101&include_subprojects=true&module=gantt&include_relations=true&show_hierarchies=true&filters=${b5Filters}&limit=500`;
  const b5bPath = `${b5aPath}&timestamps=${encodeURIComponent(JSON.stringify(['oneDayAgo@00:00+00:00']))}`;

  const results = [];

  results.push(await runSequential(
    'B1: Tree Table initial load (100k scope, limit=50)',
    () => apiGet(b1Path, token),
    (d) => {
      if (d.items.length !== 50 || d.total !== 100000 || !d.next_cursor) {
        throw new Error(`B1 invariant failed: items=${d.items.length} total=${d.total}`);
      }
    },
    { p50: 50, p95: 120, p99: 200 },
  ));

  results.push(await runSequential(
    'B2: Tree Table virtual-scroll cursor (40k proj, limit=50)',
    (i) => apiGet(b2Paths[i % b2Paths.length], token),
    (d) => {
      if (d.items.length !== 50 || d.total !== 40000) {
        throw new Error(`B2 invariant failed: items=${d.items.length} total=${d.total}`);
      }
    },
    { p50: 35, p95: 80, p99: 150 },
  ));

  results.push(await runSequential(
    'B3a: Saved Query JSONB + status + multi-sort (100k scope)',
    () => apiGet(b3aPath, token),
    (d) => {
      if (d.items.length !== 50 || d.total <= 0) {
        throw new Error(`B3a invariant failed: items=${d.items.length} total=${d.total}`);
      }
    },
    { p50: 80, p95: 180, p99: 300 },
  ));

  results.push(await runSequential(
    'B3b: Saved Query group_by=status + show_sums (100k scope)',
    () => apiGet(b3bPath, token),
    (d) => {
      if (d.items.length !== 50 || d.group_sums.length !== 5 || !d.sums || d.sums.count !== 100000) {
        throw new Error(`B3b invariant failed: items=${d.items.length} groups=${d.group_sums.length}`);
      }
    },
    { p50: 120, p95: 250, p99: 400 },
  ));

  results.push(await runSequential(
    'B4: pg_trgm search ("Gateway", 100k scope)',
    () => apiGet(b4Path, token),
    (d) => {
      if (d.items.length !== 50 || d.total < 5000) {
        throw new Error(`B4 invariant failed: items=${d.items.length} total=${d.total}`);
      }
    },
    { p50: 80, p95: 180, p99: 300 },
  ));

  results.push(await runSequential(
    'B5a: Gantt load + relations + dates_interval (limit=500)',
    () => apiGet(b5aPath, token),
    (d) => {
      if (d.items.length !== 500 || !Array.isArray(d.relations) || d.relations.length === 0) {
        throw new Error(`B5a invariant failed: items=${d.items.length} rels=${d.relations?.length}`);
      }
    },
    { p50: 80, p95: 180, p99: 300 },
  ));

  results.push(await runSequential(
    'B5b: Gantt load + Baseline replay (timestamps, limit=500)',
    () => apiGet(b5bPath, token),
    (d) => {
      if (d.items.length !== 500 || Object.keys(d.baselines_by_wp || {}).length !== 500) {
        throw new Error(`B5b invariant failed: items=${d.items.length} baselines=${Object.keys(d.baselines_by_wp || {}).length}`);
      }
    },
    { p50: 150, p95: 300, p99: 500 },
  ));

  // B6: Concurrent mixed read workload (8 workers for CONCURRENT_DURATION_MS)
  const mixedPool = [
    { tag: 'B1', path: b1Path },
    { tag: 'B2', path: b2Paths[1] },
    { tag: 'B3a', path: b3aPath },
    { tag: 'B3b', path: b3bPath },
    { tag: 'B4', path: b4Path },
    { tag: 'B5a', path: b5aPath },
  ];
  const concSamples = [];
  const concByTag = Object.fromEntries(mixedPool.map((m) => [m.tag, []]));
  let concErrors = 0;
  const concStart = performance.now();
  const stopAt = concStart + CONCURRENT_DURATION_MS;

  await Promise.all(
    Array.from({ length: CONCURRENT_WORKERS }, (_, wIdx) => (async () => {
      let step = wIdx;
      while (performance.now() < stopAt) {
        const entry = mixedPool[step % mixedPool.length];
        step++;
        try {
          const r = await apiGet(entry.path, token);
          concSamples.push(r.elapsedMs);
          concByTag[entry.tag].push(r.elapsedMs);
        } catch (err) {
          concErrors++;
          console.error(`Worker ${wIdx} error:`, err.message);
        }
      }
    })())
  );
  const concWallMs = performance.now() - concStart;
  const concBreakdown = Object.fromEntries(
    Object.entries(concByTag).map(([tag, arr]) => [tag, summarize(arr, concWallMs)])
  );
  console.log('\nB6 Per-Scenario Breakdown:', JSON.stringify(concBreakdown, null, 2));
  const concThreshold = { rps: 40, p95: 350, errors: 0 };
  const concStats = summarize(concSamples, concWallMs, {
    workers: CONCURRENT_WORKERS,
    duration_ms: Math.round(concWallMs),
    errors: concErrors,
    breakdown: concBreakdown,
    threshold: concThreshold,
  });
  const concPassed =
    concStats.rps >= concThreshold.rps &&
    concStats.p95 <= concThreshold.p95 &&
    concErrors === 0;
  results.push({
    name: `B6: Concurrent mixed read (${CONCURRENT_WORKERS} workers, ${Math.round(concWallMs / 1000)}s)`,
    ...concStats,
    passed: concPassed,
  });

  // Print summary table
  console.log('\n=== OpenHelm 100k Work Packages Benchmark Results ===');
  for (const r of results) {
    const status = r.passed ? 'PASS' : 'FAIL';
    console.log(
      `[${status}] ${r.name} | count=${r.count} min=${r.min}ms p50=${r.p50}ms p95=${r.p95}ms p99=${r.p99}ms max=${r.max}ms rps=${r.rps}`
    );
  }

  const report = {
    generated_at: new Date().toISOString(),
    base_url: BASE_URL,
    dataset: { total_work_packages: 100000, sub1_work_packages: 40000, relations: 25000, journals: 120000 },
    all_passed: results.every((r) => r.passed),
    scenarios: results,
  };

  if (REPORT_JSON) {
    fs.writeFileSync(REPORT_JSON, JSON.stringify(report, null, 2));
  }

  if (!report.all_passed) {
    console.error('\nERROR: One or more benchmark scenarios exceeded thresholds.');
    process.exit(1);
  }
  console.log('\nALL 100K BENCHMARK THRESHOLDS MET.');
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
