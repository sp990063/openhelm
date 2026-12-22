import { spawn } from 'node:child_process';
import * as fs from 'node:fs';
import * as fsp from 'node:fs/promises';
import * as net from 'node:net';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { OpenHelmApiClient } from '../../helpers/api';
import { loginViaApi, uniqueIdentifier } from '../../helpers/auth';
import { expect, test } from '../../helpers/fixtures';
import {
  buildMigrateArgs,
  PgHelper,
  runOpenHelmMigrate,
  sha256Buffer,
  sha256File,
} from '../../helpers/migrator';

const THIS_DIR = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT =
  process.env.OPENHELM_WORKSPACE_ROOT || path.resolve(THIS_DIR, '../../../..');

interface MigrationTableCount {
  source_count: number;
  migrated_count: number;
  skipped_count: number;
}

interface MigrationReportDto {
  mode: string;
  status: string;
  org_id: number;
  schema_drift?: Record<string, string>;
  tables: Record<string, MigrationTableCount>;
  out_of_scope_skipped_tables: Array<{ table: string; row_count: number }>;
  polymorphic_skipped?: Array<{ category: string; value: string; count: number }>;
  deferred_v2_v3_tables?: string[];
  attachments_audit: {
    checked: number;
    copied_and_verified: number;
    missing_on_disk: number;
    size_mismatches: number;
    sha256_mismatches: number;
    bytes_copied: number;
    missing_files?: Array<{ id: number; filename: string }>;
  };
  sequences_calibrated: string[];
  warnings?: string[];
}

function getTargetBasePgUrl(): string {
  return (
    process.env.OPENHELM_DATABASE_URL ||
    process.env.DATABASE_URL ||
    'postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm'
  );
}

function getLegacyPgUrl(): string {
  return (
    process.env.LEGACY_DATABASE_URL ||
    'postgres://openproject:openproject_dev_pw@localhost:5433/openproject_legacy'
  );
}

function getLegacyFilesDir(): string {
  return (
    process.env.LEGACY_FILES_DIR ||
    path.join(WORKSPACE_ROOT, 'fixtures/legacy_openproject/files')
  );
}

function replacePgDatabase(connStr: string, dbName: string): string {
  const url = new URL(connStr);
  url.pathname = `/${dbName}`;
  return url.toString();
}

function resolveExecutable(candidates: Array<string | undefined>): string | undefined {
  for (const candidate of candidates) {
    const trimmed = candidate?.trim();
    if (!trimmed) continue;
    try {
      const st = fs.statSync(trimmed);
      if (st.isFile()) {
        fs.accessSync(trimmed, fs.constants.X_OK);
        return trimmed;
      }
    } catch {
      // try next candidate
    }
  }
  return undefined;
}

function resolveMigrateBin(): string | undefined {
  return resolveExecutable([
    process.env.OPENHELM_MIGRATE_BIN,
    path.join(WORKSPACE_ROOT, 'target/debug/openhelm-migrate'),
    path.join(WORKSPACE_ROOT, 'target/release/openhelm-migrate'),
  ]);
}

function resolveServerBin(): string {
  const found = resolveExecutable([
    process.env.OPENHELM_SERVER_BIN,
    path.join(WORKSPACE_ROOT, 'target/debug/openhelm-server'),
    path.join(WORKSPACE_ROOT, 'target/release/openhelm-server'),
  ]);
  if (!found) {
    throw new Error('openhelm-server binary not found in target/debug or target/release');
  }
  return found;
}

async function getFreePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      if (!addr || typeof addr === 'string') {
        srv.close(() => reject(new Error('Failed to bind ephemeral port')));
        return;
      }
      const { port } = addr;
      srv.close((err) => (err ? reject(err) : resolve(port)));
    });
  });
}

async function withEphemeralTargetEnv<T>(
  prefix: string,
  fn: (ctx: {
    targetDbName: string;
    targetPgUrl: string;
    tmpDir: string;
    targetFilesDir: string;
    reportPath: string;
  }) => Promise<T>,
): Promise<T> {
  const targetDbName = `openhelm_e2e_${uniqueIdentifier(prefix).replace(/-/g, '_')}`;
  const adminPgUrl = replacePgDatabase(getTargetBasePgUrl(), 'postgres');
  const targetPgUrl = replacePgDatabase(getTargetBasePgUrl(), targetDbName);
  const tmpDir = await fsp.mkdtemp(path.join(os.tmpdir(), `openhelm-e2e-${prefix}-`));
  const targetFilesDir = path.join(tmpDir, 'target-files');
  const reportPath = path.join(tmpDir, 'report.json');
  await fsp.mkdir(targetFilesDir, { recursive: true });

  const adminPg = new PgHelper(adminPgUrl);
  await adminPg.connect();
  try {
    await adminPg.query(`CREATE DATABASE "${targetDbName}"`);
    return await fn({ targetDbName, targetPgUrl, tmpDir, targetFilesDir, reportPath });
  } finally {
    await adminPg
      .query(`DROP DATABASE IF EXISTS "${targetDbName}" WITH (FORCE)`)
      .catch(() => undefined);
    await adminPg.close().catch(() => undefined);
    await fsp.rm(tmpDir, { recursive: true, force: true }).catch(() => undefined);
  }
}

async function withEphemeralServer<T>(
  targetPgUrl: string,
  targetFilesDir: string,
  fn: (baseUrl: string) => Promise<T>,
): Promise<T> {
  const port = await getFreePort();
  const baseUrl = `http://127.0.0.1:${port}`;
  const serverBin = resolveServerBin();
  const child = spawn(serverBin, [], {
    cwd: WORKSPACE_ROOT,
    env: {
      ...process.env,
      DATABASE_URL: targetPgUrl,
      OPENHELM_LISTEN_ADDR: `127.0.0.1:${port}`,
      OPENHELM_BASE_URL: baseUrl,
      OPENHELM_FILES_DIR: targetFilesDir,
      OPENHELM_JWT_SECRET: 'e2e_ephemeral_migrator_jwt_secret_32_bytes_min',
      RUST_LOG: 'warn',
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  let stderr = '';
  child.stderr.on('data', (chunk: Buffer) => {
    stderr += chunk.toString('utf8');
  });

  try {
    const deadline = Date.now() + 25_000;
    let healthy = false;
    while (Date.now() < deadline) {
      if (child.exitCode !== null) {
        throw new Error(`Ephemeral openhelm-server exited early (${child.exitCode}): ${stderr}`);
      }
      try {
        const res = await fetch(`${baseUrl}/healthz`, { signal: AbortSignal.timeout(1_500) });
        if (res.ok) {
          healthy = true;
          break;
        }
      } catch {
        // retry
      }
      await new Promise((r) => setTimeout(r, 200));
    }
    if (!healthy) {
      throw new Error(`Timed out waiting for ephemeral openhelm-server at ${baseUrl}: ${stderr}`);
    }
    return await fn(baseUrl);
  } finally {
    if (child.exitCode === null) {
      child.kill('SIGTERM');
      await new Promise<void>((resolve) => {
        const timer = setTimeout(() => {
          if (child.exitCode === null) {
            child.kill('SIGKILL');
          }
          resolve();
        }, 2_500);
        child.once('close', () => {
          clearTimeout(timer);
          resolve();
        });
      });
    }
  }
}

async function copyDirRecursive(src: string, dst: string): Promise<void> {
  await fsp.mkdir(dst, { recursive: true });
  const entries = await fsp.readdir(src, { withFileTypes: true });
  for (const entry of entries) {
    const srcPath = path.join(src, entry.name);
    const dstPath = path.join(dst, entry.name);
    if (entry.isDirectory()) {
      await copyDirRecursive(srcPath, dstPath);
    } else if (entry.isFile()) {
      await fsp.copyFile(srcPath, dstPath);
    }
  }
}

test.describe('F25: openhelm-migrate CLI (Direct PG + files/ Parity, Rollback & Skip Audit)', () => {
  // =========================================================================
  // @tier1 (6 tests)
  // =========================================================================

  test('--dry-run --report-json emits exact preflight counts and out-of-scope skips with ZERO target writes @tier1 @F25', async () => {
    await withEphemeralTargetEnv('f25dry', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const result = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          dryRun: true,
          reportJsonPath: reportPath,
        },
        { binPath },
      );

      expect(result.exitCode).toBe(0);
      expect(result.report).not.toBeNull();
      const report = result.report as MigrationReportDto;
      expect(report.mode).toBe('dry_run');
      expect(report.status).toBe('dry_run_ok');
      expect(report.org_id).toBe(1);
      expect(report.attachments_audit.checked).toBe(4);
      expect(report.attachments_audit.missing_on_disk).toBe(0);

      expect(report.tables['work_packages']?.source_count).toBe(6);
      expect(report.tables['work_packages']?.migrated_count).toBe(6);
      expect(report.tables['boards']?.migrated_count).toBe(2);
      expect(report.tables['sprints']?.migrated_count).toBe(3);

      const oosMap = new Map(report.out_of_scope_skipped_tables.map((t) => [t.table, t.row_count]));
      expect(oosMap.get('meetings')).toBe(2);
      expect(oosMap.get('news')).toBe(2);
      expect(oosMap.get('forums')).toBe(1);
      expect(oosMap.get('documents')).toBe(2);
      expect(oosMap.get('budgets')).toBe(1);

      // Verify zero target tables/rows and zero copied files
      const targetPg = new PgHelper(targetPgUrl);
      await targetPg.connect();
      try {
        const tblRes = await targetPg.query<{ cnt: string }>(
          `SELECT COUNT(*)::bigint AS cnt FROM information_schema.tables WHERE table_schema = 'public'`,
        );
        expect(Number(tblRes.rows[0]?.cnt ?? -1)).toBe(0);
      } finally {
        await targetPg.close().catch(() => undefined);
      }
      const filesAfter = await fsp.readdir(targetFilesDir);
      expect(filesAfter).toEqual([]);
    });
  });

  test('Live migration preserves explicit Work Package #id (#101..#1250) and calibrates all 46 sequences so next WP gets #1251 @tier1 @F25', async () => {
    test.setTimeout(90_000);
    await withEphemeralTargetEnv('f25ids', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const result = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: reportPath,
        },
        { binPath },
      );

      expect(result.exitCode).toBe(0);
      const report = result.report as MigrationReportDto;
      expect(report.mode).toBe('live');
      expect(report.status).toBe('live_ok');
      expect(report.sequences_calibrated.length).toBeGreaterThanOrEqual(46);

      const targetPg = new PgHelper(targetPgUrl);
      await targetPg.connect();
      try {
        const wpRes = await targetPg.query<{ id: string }>(
          'SELECT id::bigint AS id FROM work_packages ORDER BY id ASC',
        );
        expect(wpRes.rows.map((r) => Number(r.id))).toEqual([101, 102, 1234, 1240, 1245, 1250]);

        const seqName = await targetPg.getSerialSequenceName('work_packages', 'id');
        expect(seqName).toBeTruthy();
        const seqState = await targetPg.getSequenceState('work_packages_id_seq');
        expect(seqState.lastValue).toBe(1250);
        expect(seqState.isCalled).toBe(true);
      } finally {
        await targetPg.close().catch(() => undefined);
      }

      await withEphemeralServer(targetPgUrl, targetFilesDir, async (baseUrl) => {
        const client = new OpenHelmApiClient({ baseUrl });
        await loginViaApi(client, { login: 'legacy_alice', password: 'LegacyPass123!' });
        const wp1234 = await client.getWorkPackage(1234);
        expect(Number(wp1234.id)).toBe(1234);

        const nextWp = await client.createWorkPackage({
          project_id: wp1234.project_id,
          type_id: wp1234.type_id,
          subject: 'Post-Migration Sequence #1251',
        });
        expect(Number(nextWp.id)).toBe(1251);
      });
    });
  });

  test('Migrated legacy $2b$/$2a$ bcrypt users (legacy_alice & legacy_bob) log in directly via HTTP API while legacy_locked stays blocked @tier1 @F25', async () => {
    test.setTimeout(90_000);
    await withEphemeralTargetEnv('f25bcrypt', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const result = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: reportPath,
        },
        { binPath },
      );
      expect(result.exitCode).toBe(0);

      await withEphemeralServer(targetPgUrl, targetFilesDir, async (baseUrl) => {
        const aliceClient = new OpenHelmApiClient({ baseUrl });
        await loginViaApi(aliceClient, { login: 'legacy_alice', password: 'LegacyPass123!' });
        const aliceMe = await aliceClient.me();
        expect(aliceMe.login).toBe('legacy_alice');

        const bobClient = new OpenHelmApiClient({ baseUrl });
        await loginViaApi(bobClient, { login: 'legacy_bob', password: 'LegacyPass123!' });
        const bobMe = await bobClient.me();
        expect(bobMe.login).toBe('legacy_bob');

        const lockedClient = new OpenHelmApiClient({ baseUrl });
        const lockedRes = await lockedClient.rawRequest('POST', '/api/v1/auth/login', {
          skipAuth: true,
          body: { login: 'legacy_locked', password: 'LegacyPass123!' },
        });
        expect([401, 403]).toContain(lockedRes.status);
      });
    });
  });

  test('ltree hierarchy paths, JSONB custom_data, all 8 relation types, and Journals (incl. Internal Comments -> Markdown) preserve parity @tier1 @F25', async () => {
    test.setTimeout(90_000);
    await withEphemeralTargetEnv('f25core', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const result = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: reportPath,
        },
        { binPath },
      );
      expect(result.exitCode).toBe(0);

      await withEphemeralServer(targetPgUrl, targetFilesDir, async (baseUrl) => {
        const client = new OpenHelmApiClient({ baseUrl });
        await loginViaApi(client, { login: 'legacy_alice', password: 'LegacyPass123!' });

        const wp1234 = await client.getWorkPackage(1234);
        expect(wp1234.hierarchy_path).toBe('101.102.1234');
        expect(wp1234.custom_data?.['ref_code']).toBe('LEG-1234');

        const wp101 = await client.getWorkPackage(101);
        expect(wp101.custom_data?.['ref_code']).toBe('LEG-101');
        expect(Number(wp101.custom_data?.['story_weight'])).toBe(13);

        const journals101 = await client.listJournals(101);
        expect(journals101.length).toBe(3);
        const internal101 = journals101.find((j) => j.is_internal === true);
        expect(internal101?.notes).toContain('security signoff');
        const htmlToMd101 = journals101.find((j) => (j.notes ?? '').includes('risk'));
        expect(htmlToMd101?.notes).not.toContain('<p>');
        expect(htmlToMd101?.notes).not.toContain('<strong>');

        const rels1234 = await client.listRelations(1234);
        const rels102 = await client.listRelations(102);
        expect(rels1234.length).toBeGreaterThanOrEqual(2);
        expect(rels102.length).toBeGreaterThanOrEqual(2);
      });

      // Verify all 8 semantic relation types across all migrated projects in target DB
      const targetPg = new PgHelper(targetPgUrl);
      await targetPg.connect();
      try {
        const relRes = await targetPg.query<{ relation_type: string }>(
          'SELECT DISTINCT relation_type FROM work_package_relations',
        );
        const allTypes = new Set(relRes.rows.map((r) => r.relation_type));
        for (const expectedType of [
          'relates',
          'follows',
          'precedes',
          'blocks',
          'duplicates',
          'includes',
          'partof',
          'requires',
        ]) {
          expect(allTypes.has(expectedType)).toBe(true);
        }
      } finally {
        await targetPg.close().catch(() => undefined);
      }
    });
  });

  test('Boards, multi-active Sprints, Wiki (with redirects), and Time & Costs preserve exact post-migration counts and calculations @tier1 @F25', async () => {
    test.setTimeout(90_000);
    await withEphemeralTargetEnv('f25r4', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const result = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: reportPath,
        },
        { binPath },
      );
      expect(result.exitCode).toBe(0);

      const report = result.report as MigrationReportDto;
      expect(report.tables['boards']?.migrated_count).toBe(2);
      expect(report.tables['board_cards']?.migrated_count).toBe(5);
      expect(report.tables['sprints']?.migrated_count).toBe(3);
      expect(report.tables['wikis']?.migrated_count).toBe(1);
      expect(report.tables['wiki_pages']?.migrated_count).toBe(2);
      expect(report.tables['time_entries']?.migrated_count).toBe(2);
      expect(report.tables['cost_entries']?.migrated_count).toBe(2);

      await withEphemeralServer(targetPgUrl, targetFilesDir, async (baseUrl) => {
        const client = new OpenHelmApiClient({ baseUrl });
        await loginViaApi(client, { login: 'legacy_alice', password: 'LegacyPass123!' });
        const wp1234 = await client.getWorkPackage(1234);

        const boards = await client.listBoards(wp1234.project_id);
        expect(boards.length).toBe(2);

        const sprints = await client.listSprints(wp1234.project_id);
        expect(sprints.length).toBe(3);
        expect(sprints.filter((s) => s.status === 'active').length).toBe(2);

        const wikiPages = await client.listWikiPages(wp1234.project_id);
        expect(wikiPages.length).toBe(2);
        const redirected = await client.getWikiPage(wp1234.project_id, 'old-arch');
        expect(redirected.slug).toBe('architecture-guide');

        const tcReport = await client.getTimeCostsReport({ project_id: wp1234.project_id });
        const entries = tcReport['entries'] as unknown[];
        const totals = tcReport['totals'] as { total_cost?: number };
        expect(entries.length).toBe(4);
        expect(totals.total_cost).toBe(894);
      });
    });
  });

  test('Physical attachment files copied to target-files match source SHA-256 digests and serve identically over HTTP @tier1 @F25', async () => {
    test.setTimeout(90_000);
    await withEphemeralTargetEnv('f25sha', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const srcFilesDir = getLegacyFilesDir();
      const result = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: srcFilesDir,
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: reportPath,
        },
        { binPath },
      );

      expect(result.exitCode).toBe(0);
      const report = result.report as MigrationReportDto;
      expect(report.attachments_audit.checked).toBe(4);
      expect(report.attachments_audit.copied_and_verified).toBe(4);
      expect(report.attachments_audit.missing_on_disk).toBe(0);
      expect(report.attachments_audit.sha256_mismatches).toBe(0);

      const expectedSha1234 = await sha256File(
        path.join(srcFilesDir, 'attachment/file/2/release-checklist.md'),
      );
      const expectedShaWiki = await sha256File(
        path.join(srcFilesDir, 'attachment/file/6/wiki-diagram.txt'),
      );

      await withEphemeralServer(targetPgUrl, targetFilesDir, async (baseUrl) => {
        const client = new OpenHelmApiClient({ baseUrl });
        await loginViaApi(client, { login: 'legacy_alice', password: 'LegacyPass123!' });

        const wpAtts = await client.listAttachments(1234);
        expect(wpAtts.length).toBe(1);
        const wpAttId = wpAtts[0]?.id;
        expect(wpAttId).toBeDefined();
        if (wpAttId !== undefined) {
          const dl = await client.downloadAttachment(wpAttId);
          expect(dl.status).toBe(200);
          expect(sha256Buffer(dl.buffer)).toBe(expectedSha1234);
        }

        const wp1234 = await client.getWorkPackage(1234);
        const wikiPages = await client.listWikiPages(wp1234.project_id);
        const archPage = wikiPages.find((p) => p.slug === 'architecture-guide');
        expect(archPage).toBeDefined();
        if (archPage) {
          const wikiAtts = await client.listWikiAttachments(archPage.id);
          expect(wikiAtts.length).toBe(1);
          const wAttId = wikiAtts[0]?.id;
          if (wAttId !== undefined) {
            const wDl = await client.downloadAttachment(wAttId);
            expect(wDl.status).toBe(200);
            expect(sha256Buffer(wDl.buffer)).toBe(expectedShaWiki);
          }
        }
      });
    });
  });

  // =========================================================================
  // @tier2 (6 tests)
  // =========================================================================

  test('Missing attachment file in temp --source-files triggers dry_run_warnings and causes live atomic rollback (0 DB rows, 0 copied files) @tier2 @F25', async () => {
    await withEphemeralTargetEnv('f25miss', async ({ targetPgUrl, tmpDir, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const tempSourceFiles = path.join(tmpDir, 'temp-source-files');
      await copyDirRecursive(getLegacyFilesDir(), tempSourceFiles);
      await fsp.rm(path.join(tempSourceFiles, 'attachment/file/2/release-checklist.md'));

      const dryReportPath = path.join(tmpDir, 'dry-missing.json');
      const dryRes = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: tempSourceFiles,
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          dryRun: true,
          reportJsonPath: dryReportPath,
        },
        { binPath },
      );

      expect(dryRes.exitCode).toBe(0);
      expect(dryRes.report?.status).toBe('dry_run_warnings');
      expect(dryRes.report?.attachments_audit.missing_on_disk).toBe(1);
      expect(dryRes.report?.attachments_audit.missing_files?.[0]?.filename).toBe('release-checklist.md');

      const liveRes = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: tempSourceFiles,
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: reportPath,
        },
        { binPath },
      );

      expect(liveRes.exitCode).not.toBe(0);

      // Verify atomic DB rollback (0 work_packages rows) and 0 lingering files
      const targetPg = new PgHelper(targetPgUrl);
      await targetPg.connect();
      try {
        const hasWp = await targetPg.tableExists('work_packages');
        if (hasWp) {
          expect(await targetPg.getRowCount('work_packages')).toBe(0);
          expect(await targetPg.getRowCount('projects')).toBe(0);
          expect(await targetPg.getRowCount('attachments')).toBe(0);
        }
      } finally {
        await targetPg.close().catch(() => undefined);
      }

      const filesAfterRollback = await fsp.readdir(targetFilesDir);
      expect(filesAfterRollback).toEqual([]);
    });
  });

  test('Invalid or unreachable --source-pg connection URL fails non-zero cleanly without modifying target @tier2 @F25', async () => {
    test.setTimeout(60_000);
    await withEphemeralTargetEnv('f25badpg', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const malformedRes = await runOpenHelmMigrate(
        {
          sourcePg: 'not-a-valid-postgres-url',
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          dryRun: true,
          reportJsonPath: reportPath,
        },
        { binPath, timeoutMs: 15_000 },
      );
      expect(malformedRes.exitCode).not.toBe(0);
      expect(malformedRes.timedOut).toBe(false);

      const unreachableRes = await runOpenHelmMigrate(
        {
          sourcePg: 'postgres://invalid:invalid@127.0.0.1:59999/nonexistent_legacy',
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          dryRun: true,
          reportJsonPath: reportPath,
        },
        { binPath, timeoutMs: 45_000 },
      );

      expect(unreachableRes.exitCode).not.toBe(0);
      expect(unreachableRes.timedOut).toBe(false);
    });
  });

  test('Schema-drift detection handles entity_type/entity_id time_entries and classic version_settings sprints in ephemeral legacy DB @tier2 @F25', async () => {
    test.setTimeout(90_000);
    await withEphemeralTargetEnv('f25drift', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const legacyAdminUrl = replacePgDatabase(getLegacyPgUrl(), 'postgres');
      const driftSourceDb = `openhelm_e2e_drift_${uniqueIdentifier('src').replace(/-/g, '_')}`;
      const driftSourceUrl = replacePgDatabase(getLegacyPgUrl(), driftSourceDb);

      const legacyAdmin = new PgHelper(legacyAdminUrl);
      await legacyAdmin.connect();
      try {
        await legacyAdmin.query(`CREATE DATABASE "${driftSourceDb}"`);

        const driftPg = new PgHelper(driftSourceUrl);
        await driftPg.connect();
        try {
          const schemaSql = await fsp.readFile(
            path.join(WORKSPACE_ROOT, 'fixtures/legacy_openproject/schema.sql'),
            'utf8',
          );
          const seedSql = await fsp.readFile(
            path.join(WORKSPACE_ROOT, 'fixtures/legacy_openproject/seed.sql'),
            'utf8',
          );
          await driftPg.query(schemaSql);
          await driftPg.query(seedSql);

          // Mutate ephemeral source DB to simulate schema-drift:
          // 1) Move time_entries/cost_entries from work_package_id -> entity_type/entity_id
          await driftPg.query(
            `UPDATE time_entries SET entity_type = 'WorkPackage', entity_id = work_package_id, work_package_id = NULL`,
          );
          await driftPg.query(
            `UPDATE cost_entries SET entity_type = 'WorkPackage', entity_id = work_package_id, work_package_id = NULL`,
          );
          // 2) Clear sprints and populate classic version_settings fallback
          await driftPg.query(`UPDATE work_packages SET sprint_id = NULL`);
          await driftPg.query(`UPDATE work_package_journals SET sprint_id = NULL`);
          await driftPg.query(`DELETE FROM sprint_goals`);
          await driftPg.query(`UPDATE grids SET linked_type = NULL, linked_id = NULL`);
          await driftPg.query(`DELETE FROM sprints`);
          await driftPg.query(
            `CREATE TABLE IF NOT EXISTS version_settings (
               id BIGSERIAL PRIMARY KEY,
               project_id BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
               version_id BIGINT NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
               display INTEGER NOT NULL
             )`,
          );
          await driftPg.query(
            `INSERT INTO version_settings (project_id, version_id, display) VALUES (1, 1, 2), (1, 2, 3)`,
          );
        } finally {
          await driftPg.close().catch(() => undefined);
        }

        const res = await runOpenHelmMigrate<MigrationReportDto>(
          {
            sourcePg: driftSourceUrl,
            sourceFiles: getLegacyFilesDir(),
            targetPg: targetPgUrl,
            targetFiles: targetFilesDir,
            orgId: 1,
            reportJsonPath: reportPath,
          },
          { binPath },
        );

        expect(res.exitCode).toBe(0);
        const report = res.report as MigrationReportDto;
        expect(report.status).toBe('live_ok');
        expect(report.tables['time_entries']?.migrated_count).toBe(2);
        expect(report.tables['cost_entries']?.migrated_count).toBe(2);
        expect(report.tables['sprints']?.migrated_count).toBe(2);

        const targetPg = new PgHelper(targetPgUrl);
        await targetPg.connect();
        try {
          const teRes = await targetPg.query<{ work_package_id: string | null }>(
            'SELECT work_package_id FROM time_entries ORDER BY id ASC',
          );
          expect(teRes.rows.every((r) => r.work_package_id !== null)).toBe(true);
        } finally {
          await targetPg.close().catch(() => undefined);
        }
      } finally {
        await legacyAdmin
          .query(`DROP DATABASE IF EXISTS "${driftSourceDb}" WITH (FORCE)`)
          .catch(() => undefined);
        await legacyAdmin.close().catch(() => undefined);
      }
    });
  });

  test('Out-of-Scope legacy tables (meetings, news, forums, documents, budgets) produce ZERO target rows and zero OOS attachments @tier2 @F25', async () => {
    test.setTimeout(90_000);
    await withEphemeralTargetEnv('f25oos', async ({ targetPgUrl, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const res = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: reportPath,
        },
        { binPath },
      );

      expect(res.exitCode).toBe(0);
      const report = res.report as MigrationReportDto;
      const oosMap = new Map(report.out_of_scope_skipped_tables.map((t) => [t.table, t.row_count]));
      expect(oosMap.get('meetings')).toBe(2);
      expect(oosMap.get('news')).toBe(2);
      expect(oosMap.get('forums')).toBe(1);
      expect(oosMap.get('documents')).toBe(2);
      expect(oosMap.get('budgets')).toBe(1);

      const targetPg = new PgHelper(targetPgUrl);
      await targetPg.connect();
      try {
        // Out-of-scope tables must not even exist in OpenHelm target schema
        for (const oosTable of ['meetings', 'news', 'forums', 'documents', 'budgets']) {
          expect(await targetPg.tableExists(oosTable)).toBe(false);
        }
        // Only the 4 in-scope attachments should exist (Document & Meeting attachments skipped)
        expect(await targetPg.getRowCount('attachments')).toBe(4);
        const attRes = await targetPg.query<{ filename: string }>(
          'SELECT filename FROM attachments',
        );
        const names = attRes.rows.map((r) => r.filename);
        expect(names).not.toContain('legacy-doc.txt');
        expect(names).not.toContain('meeting-notes.txt');
      } finally {
        await targetPg.close().catch(() => undefined);
      }
    });
  });

  test('Invalid --org-id, missing --source-files dir, and missing required CLI arguments fail non-zero cleanly @tier2 @F25', async () => {
    const binPath = resolveMigrateBin();

    const missingFlags = await runOpenHelmMigrate(['--dry-run'], { binPath });
    expect(missingFlags.exitCode).not.toBe(0);

    await withEphemeralTargetEnv('f25badorg', async ({ targetPgUrl, tmpDir, targetFilesDir, reportPath }) => {
      const argsNonNumericOrg = [
        ...buildMigrateArgs({
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          dryRun: true,
          reportJsonPath: reportPath,
        }).filter((v, idx, arr) => v !== '--org-id' && arr[idx - 1] !== '--org-id'),
        '--org-id',
        'not-an-int',
      ];
      const badOrgSyntax = await runOpenHelmMigrate(argsNonNumericOrg, { binPath });
      expect(badOrgSyntax.exitCode).not.toBe(0);

      const missingSourceFiles = await runOpenHelmMigrate(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: path.join(tmpDir, 'nonexistent-source-files'),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          dryRun: true,
          reportJsonPath: reportPath,
        },
        { binPath },
      );
      expect(missingSourceFiles.exitCode).not.toBe(0);
    });
  });

  test('Re-running live openhelm-migrate against an already-migrated target DB fails cleanly without corrupting existing rows @tier2 @F25', async () => {
    test.setTimeout(90_000);
    await withEphemeralTargetEnv('f25rerun', async ({ targetPgUrl, tmpDir, targetFilesDir, reportPath }) => {
      const binPath = resolveMigrateBin();
      const firstRun = await runOpenHelmMigrate<MigrationReportDto>(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: reportPath,
        },
        { binPath },
      );
      expect(firstRun.exitCode).toBe(0);

      const secondReport = path.join(tmpDir, 'second.json');
      const secondRun = await runOpenHelmMigrate(
        {
          sourcePg: getLegacyPgUrl(),
          sourceFiles: getLegacyFilesDir(),
          targetPg: targetPgUrl,
          targetFiles: targetFilesDir,
          orgId: 1,
          reportJsonPath: secondReport,
        },
        { binPath },
      );
      expect(secondRun.exitCode).not.toBe(0);

      // Verify first migration's rows remain intact (transaction rolled back cleanly)
      const targetPg = new PgHelper(targetPgUrl);
      await targetPg.connect();
      try {
        expect(await targetPg.getRowCount('work_packages')).toBe(6);
        expect(await targetPg.getRowCount('attachments')).toBe(4);
      } finally {
        await targetPg.close().catch(() => undefined);
      }
    });
  });
});
