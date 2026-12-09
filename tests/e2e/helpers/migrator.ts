import { spawn } from 'node:child_process';
import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as fsp from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { pipeline } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';
import { Client, type QueryResult, type QueryResultRow } from 'pg';

export interface MigrateCliOptions {
  sourcePg: string;
  sourceFiles: string;
  targetPg: string;
  targetFiles: string;
  orgId?: number;
  dryRun?: boolean;
  reportJsonPath?: string;
  extraArgs?: string[];
}

export interface RunMigrateOptions {
  cwd?: string;
  binPath?: string;
  env?: Record<string, string | undefined>;
  timeoutMs?: number;
  reportJsonPath?: string;
}

export interface MigrateRunResult<TReport = Record<string, unknown>> {
  exitCode: number | null;
  signal: NodeJS.Signals | null;
  stdout: string;
  stderr: string;
  durationMs: number;
  command: string;
  args: string[];
  timedOut: boolean;
  report: TReport | null;
  reportPath: string | null;
  reportParseError?: string;
}

export interface SequenceState {
  lastValue: number;
  isCalled: boolean;
}

const HELPERS_DIR = path.dirname(fileURLToPath(import.meta.url));
const DEFAULT_WORKSPACE_ROOT = path.resolve(HELPERS_DIR, '../../..');
const PG_IDENT_REGEX = /^[A-Za-z_][A-Za-z0-9_]*$/;

export function buildMigrateArgs(opts: MigrateCliOptions): string[] {
  const args: string[] = [
    '--source-pg',
    opts.sourcePg,
    '--source-files',
    opts.sourceFiles,
    '--target-pg',
    opts.targetPg,
    '--target-files',
    opts.targetFiles,
    '--org-id',
    String(opts.orgId ?? 1),
  ];

  if (opts.dryRun) {
    args.push('--dry-run');
  }
  if (opts.reportJsonPath) {
    args.push('--report-json', opts.reportJsonPath);
  }
  if (opts.extraArgs && opts.extraArgs.length > 0) {
    args.push(...opts.extraArgs);
  }

  return args;
}

function isExecutableFile(candidate: string): boolean {
  try {
    const stat = fs.statSync(candidate);
    if (!stat.isFile()) {
      return false;
    }
    fs.accessSync(candidate, fs.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function buildAugmentedPath(existingPath: string | undefined): string {
  const required = [
    path.join(os.homedir(), '.cargo', 'bin'),
    '/usr/local/bin',
    '/opt/homebrew/bin',
    path.join(os.homedir(), '.docker', 'bin'),
    '/Applications/Docker.app/Contents/Resources/bin',
  ];
  const current = (existingPath ?? '').split(path.delimiter).filter((p) => p.length > 0);
  const seen = new Set<string>();
  const ordered: string[] = [];

  for (const segment of [...required, ...current]) {
    if (!seen.has(segment)) {
      seen.add(segment);
      ordered.push(segment);
    }
  }
  return ordered.join(path.delimiter);
}

function extractReportPathFromArgs(args: string[]): string | null {
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (!arg) {
      continue;
    }
    if (arg === '--report-json') {
      const next = args[i + 1];
      return next ?? null;
    }
    if (arg.startsWith('--report-json=')) {
      return arg.slice('--report-json='.length) || null;
    }
  }
  return null;
}

export async function runOpenHelmMigrate<TReport = Record<string, unknown>>(
  args: string[] | MigrateCliOptions,
  options?: RunMigrateOptions,
): Promise<MigrateRunResult<TReport>> {
  const cliArgs = Array.isArray(args) ? [...args] : buildMigrateArgs(args);
  const cwd =
    options?.cwd ?? process.env.OPENHELM_WORKSPACE_ROOT ?? DEFAULT_WORKSPACE_ROOT;
  const binCandidate = (options?.binPath ?? process.env.OPENHELM_MIGRATE_BIN ?? '').trim();

  if (binCandidate.length > 0 && !isExecutableFile(binCandidate)) {
    throw new Error(
      `Configured openhelm-migrate binary is missing or not executable: ${binCandidate}`,
    );
  }

  const useDirectBin = binCandidate.length > 0;
  const command = useDirectBin ? binCandidate : 'cargo';
  const spawnArgs = useDirectBin
    ? cliArgs
    : ['run', '-p', 'openhelm-migrate', '--', ...cliArgs];

  const mergedEnv: NodeJS.ProcessEnv = {
    ...process.env,
    ...(options?.env ?? {}),
  };
  mergedEnv.PATH = buildAugmentedPath(mergedEnv.PATH);

  const timeoutMs = options?.timeoutMs ?? 180_000;
  const reportPath =
    options?.reportJsonPath ??
    extractReportPathFromArgs(cliArgs) ??
    (!Array.isArray(args) ? args.reportJsonPath ?? null : null);

  const startMs = Date.now();
  let stdout = '';
  let stderr = '';
  let timedOut = false;

  const { exitCode, signal } = await new Promise<{
    exitCode: number | null;
    signal: NodeJS.Signals | null;
  }>((resolve, reject) => {
    const child = spawn(command, spawnArgs, {
      cwd,
      env: mergedEnv,
      stdio: ['ignore', 'pipe', 'pipe'],
    });

    let closed = false;

    child.stdout.on('data', (chunk: Buffer) => {
      stdout += chunk.toString('utf8');
    });
    child.stderr.on('data', (chunk: Buffer) => {
      stderr += chunk.toString('utf8');
    });

    let killTimer: ReturnType<typeof setTimeout> | undefined;
    const timeoutTimer = setTimeout(() => {
      timedOut = true;
      child.kill('SIGTERM');
      killTimer = setTimeout(() => {
        if (!closed && child.exitCode === null && child.signalCode === null) {
          child.kill('SIGKILL');
        }
      }, 3_000);
    }, timeoutMs);

    child.on('error', (err) => {
      closed = true;
      clearTimeout(timeoutTimer);
      if (killTimer) clearTimeout(killTimer);
      reject(err);
    });

    child.on('close', (code, sig) => {
      closed = true;
      clearTimeout(timeoutTimer);
      if (killTimer) clearTimeout(killTimer);
      resolve({ exitCode: code, signal: sig });
    });
  });

  const durationMs = Date.now() - startMs;
  let report: TReport | null = null;
  let reportParseError: string | undefined;

  if (reportPath && fs.existsSync(reportPath)) {
    try {
      const raw = await fsp.readFile(reportPath, 'utf8');
      report = JSON.parse(raw) as TReport;
    } catch (err) {
      reportParseError = err instanceof Error ? err.message : String(err);
    }
  } else if (!reportPath && stdout.trim().startsWith('{')) {
    try {
      report = JSON.parse(stdout) as TReport;
    } catch {
      report = null;
    }
  }

  return {
    exitCode,
    signal,
    stdout,
    stderr,
    durationMs,
    command,
    args: spawnArgs,
    timedOut,
    report,
    reportPath,
    reportParseError,
  };
}

export function sha256Buffer(buf: Buffer | Uint8Array): string {
  return crypto.createHash('sha256').update(buf).digest('hex');
}

export async function sha256File(filePath: string): Promise<string> {
  const stat = await fsp.stat(filePath);
  if (!stat.isFile()) {
    throw new Error(`sha256File target is not a regular file: ${filePath}`);
  }
  const hash = crypto.createHash('sha256');
  await pipeline(fs.createReadStream(filePath), hash);
  return hash.digest('hex');
}

function parseQualifiedIdentifier(
  rawName: string,
  defaultSchema = 'public',
): { schema: string; ident: string; quoted: string } {
  const trimmed = rawName.trim();
  const parts = trimmed.split('.');
  let schema = defaultSchema;
  let ident = trimmed;

  if (parts.length === 2) {
    schema = parts[0] ?? '';
    ident = parts[1] ?? '';
  } else if (parts.length !== 1) {
    throw new Error(`Invalid SQL identifier: '${rawName}'`);
  }

  if (!PG_IDENT_REGEX.test(schema) || !PG_IDENT_REGEX.test(ident)) {
    throw new Error(`Unsafe or invalid SQL identifier: '${rawName}'`);
  }

  return {
    schema,
    ident,
    quoted: `"${schema}"."${ident}"`,
  };
}

export class PgHelper {
  private readonly connectionString: string;
  private client: Client | null = null;
  private connected = false;

  constructor(connectionString: string) {
    this.connectionString = connectionString;
  }

  get isConnected(): boolean {
    return this.connected;
  }

  async connect(): Promise<void> {
    if (this.connected && this.client) {
      return;
    }
    const client = new Client({ connectionString: this.connectionString });
    await client.connect();
    this.client = client;
    this.connected = true;
  }

  async close(): Promise<void> {
    if (!this.client || !this.connected) {
      this.client = null;
      this.connected = false;
      return;
    }
    const activeClient = this.client;
    this.client = null;
    this.connected = false;
    await activeClient.end();
  }

  private ensureClient(): Client {
    if (!this.client || !this.connected) {
      throw new Error('PgHelper is not connected; call connect() first');
    }
    return this.client;
  }

  async query<T extends QueryResultRow = QueryResultRow>(
    sql: string,
    params?: unknown[],
  ): Promise<QueryResult<T>> {
    const client = this.ensureClient();
    return client.query<T>(sql, params);
  }

  async tableExists(table: string, schema = 'public'): Promise<boolean> {
    const parsed = parseQualifiedIdentifier(table, schema);
    const res = await this.query<{ exists: boolean }>(
      `SELECT EXISTS (
         SELECT 1
         FROM information_schema.tables
         WHERE table_schema = $1 AND table_name = $2
       ) AS exists`,
      [parsed.schema, parsed.ident],
    );
    return Boolean(res.rows[0]?.exists);
  }

  async getRowCount(table: string, schema = 'public'): Promise<number> {
    const parsed = parseQualifiedIdentifier(table, schema);
    const res = await this.query<{ cnt: string }>(
      `SELECT COUNT(*)::bigint AS cnt FROM ${parsed.quoted}`,
    );
    return Number(res.rows[0]?.cnt ?? 0);
  }

  async getSequenceState(seqName: string, schema = 'public'): Promise<SequenceState> {
    const parsed = parseQualifiedIdentifier(seqName, schema);
    const res = await this.query<{ last_value: string; is_called: boolean }>(
      `SELECT last_value::bigint AS last_value, is_called FROM ${parsed.quoted}`,
    );
    const row = res.rows[0];
    if (!row) {
      throw new Error(`Sequence ${parsed.quoted} returned no rows`);
    }
    return {
      lastValue: Number(row.last_value),
      isCalled: Boolean(row.is_called),
    };
  }

  async getSequenceLastValue(seqName: string, schema = 'public'): Promise<number> {
    const state = await this.getSequenceState(seqName, schema);
    return state.lastValue;
  }

  async getSerialSequenceName(table: string, column = 'id'): Promise<string | null> {
    const parsedTable = parseQualifiedIdentifier(table, 'public');
    if (!PG_IDENT_REGEX.test(column)) {
      throw new Error(`Invalid SQL column identifier: '${column}'`);
    }
    const res = await this.query<{ seq: string | null }>(
      `SELECT pg_get_serial_sequence($1, $2) AS seq`,
      [`${parsedTable.schema}.${parsedTable.ident}`, column],
    );
    return res.rows[0]?.seq ?? null;
  }
}
