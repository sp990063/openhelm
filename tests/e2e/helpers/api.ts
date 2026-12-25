export type IdParam = number | string;
export type HttpMethod = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE' | 'HEAD' | 'OPTIONS';
export type JsonObject = Record<string, unknown>;
export type QueryParams = Record<
  string,
  string | number | boolean | string[] | number[] | JsonObject[] | undefined | null
>;

export interface RawRequestOptions {
  query?: QueryParams;
  headers?: Record<string, string>;
  body?: unknown;
  rawBody?: string | Buffer | Uint8Array | FormData;
  contentType?: string;
  skipAuth?: boolean;
  redirect?: 'follow' | 'manual' | 'error';
  timeoutMs?: number;
}

export interface RawResponse {
  status: number;
  ok: boolean;
  headers: Headers;
  bodyText: string;
  json: unknown | null;
}

export interface BinaryResponse {
  status: number;
  headers: Headers;
  buffer: Buffer;
  contentType: string | null;
  contentDisposition: string | null;
}

export class ApiError extends Error {
  readonly status: number;
  readonly method: HttpMethod;
  readonly path: string;
  readonly bodyText: string;
  readonly json: unknown | null;

  constructor(method: HttpMethod, path: string, response: RawResponse) {
    const preview =
      response.bodyText.length > 300
        ? `${response.bodyText.slice(0, 300)}...`
        : response.bodyText;
    super(`API ${method} ${path} failed with status ${response.status}: ${preview}`);
    this.name = 'ApiError';
    this.status = response.status;
    this.method = method;
    this.path = path;
    this.bodyText = response.bodyText;
    this.json = response.json;
  }
}

export interface HealthzResponse {
  status: string;
  db: string;
  [key: string]: unknown;
}

export interface LoginRequest {
  login: string;
  password: string;
  totp_code?: string;
}

export interface LdapLoginRequest {
  login: string;
  password: string;
  provider_slug?: string;
}

export interface AuthMeResponse {
  id: IdParam;
  login?: string;
  username?: string;
  email?: string;
  name?: string;
  display_name?: string;
  org_id?: IdParam;
  admin?: boolean;
  is_admin?: boolean;
  totp_enabled?: boolean;
  active?: boolean;
  [key: string]: unknown;
}

export interface LoginResponse {
  token?: string;
  access_token?: string;
  session_token?: string;
  totp_required?: boolean;
  user?: AuthMeResponse;
  [key: string]: unknown;
}

export interface TotpSetupResponse {
  secret_base32: string;
  otpauth_url?: string;
  qr_base64_png?: string;
  secret: string;
  otpauth_uri?: string;
  qr_svg?: string;
  [key: string]: unknown;
}

export interface PatTokenDto {
  id: IdParam;
  name: string;
  token?: string;
  plaintext_token?: string;
  token_prefix?: string;
  scopes?: string[];
  expires_at?: string | null;
  revoked_at?: string | null;
  last_used_at?: string | null;
  created_at?: string;
  [key: string]: unknown;
}

export interface CreatePatResponse {
  token: PatTokenDto;
  plaintext_token: string;
}

export interface CreatePatRequest {
  name: string;
  scopes?: string[];
  expires_at?: string;
}

export interface AdminUserDto {
  id: IdParam;
  login: string;
  email: string;
  firstname?: string;
  lastname?: string;
  first_name?: string;
  last_name?: string;
  display_name?: string;
  is_admin?: boolean;
  admin?: boolean;
  status?: string;
  active?: boolean;
  locked?: boolean;
  language?: 'zh-HK' | 'en' | string;
  [key: string]: unknown;
}

export interface CreateUserRequest {
  login: string;
  email: string;
  password?: string;
  firstname?: string;
  lastname?: string;
  first_name?: string;
  last_name?: string;
  display_name?: string;
  is_admin?: boolean;
  admin?: boolean;
  status?: string;
  active?: boolean;
  language?: 'zh-HK' | 'en' | string;
  [key: string]: unknown;
}

export interface GroupDto {
  id: IdParam;
  name: string;
  [key: string]: unknown;
}

export interface OrgMembershipDto {
  id?: IdParam;
  user_id: IdParam;
  org_id?: IdParam;
  department?: string | null;
  job_title?: string | null;
  title?: string | null;
  supervisor_user_id?: IdParam | null;
  [key: string]: unknown;
}

export interface ApprovalDelegationDto {
  id: IdParam;
  delegator_id: IdParam;
  delegate_id: IdParam;
  valid_from: string;
  valid_until: string;
  reason?: string;
  [key: string]: unknown;
}

export interface RoleDto {
  id: IdParam;
  name: string;
  permissions: string[];
  [key: string]: unknown;
}

export interface WpTypeDto {
  id: IdParam;
  name: string;
  color?: string;
  is_default?: boolean;
  is_milestone?: boolean;
  [key: string]: unknown;
}

export interface WpStatusDto {
  id: IdParam;
  name: string;
  is_closed?: boolean;
  is_default?: boolean;
  color?: string;
  [key: string]: unknown;
}

export interface PriorityDto {
  id: IdParam;
  name: string;
  is_default?: boolean;
  position?: number;
  [key: string]: unknown;
}

export interface CustomFieldOptionInput {
  id?: IdParam;
  value: string;
  position?: number;
  default_value?: boolean;
}

export interface CustomFieldDto {
  id: IdParam;
  name: string;
  field_format: string;
  is_required?: boolean;
  is_for_all?: boolean;
  options?: CustomFieldOptionInput[];
  [key: string]: unknown;
}

export interface BatchOrgMembershipResultDto {
  total_rows: number;
  created: number;
  updated: number;
  errors: Array<{
    row: number;
    column: string;
    message: string;
  }>;
  [key: string]: unknown;
}

export interface WorkflowDto {
  id: IdParam;
  type_id: IdParam;
  role_id: IdParam;
  old_status_id: IdParam;
  new_status_id: IdParam;
  [key: string]: unknown;
}

export type ApprovalStepTargetType =
  | 'submitter_supervisor'
  | 'assignee_supervisor'
  | 'project_supervisor'
  | 'project_role'
  | 'specific_user';

export interface WorkflowApprovalStepInput {
  step_order: number;
  approver_type: ApprovalStepTargetType;
  role_id?: IdParam | null;
  specific_user_id?: IdParam | null;
}

export interface WorkflowApprovalGateDto {
  id: IdParam;
  type_id: IdParam;
  from_status_id: IdParam;
  to_status_id: IdParam;
  reject_to_status_id: IdParam;
  steps: WorkflowApprovalStepInput[];
  [key: string]: unknown;
}

export interface AuthProviderDto {
  id: IdParam;
  display_name?: string;
  name?: string;
  slug: string;
  provider_type: 'oidc' | 'ldap' | 'saml' | 'scim' | string;
  enabled?: boolean;
  limit_self_registration?: boolean;
  options?: JsonObject;
  config?: JsonObject;
  [key: string]: unknown;
}

export interface WorkingDaysConfigDto {
  working_days: number[];
  [key: string]: unknown;
}

export interface NonWorkingDayDto {
  id: IdParam;
  name: string;
  date: string;
  [key: string]: unknown;
}

export interface CustomActionDto {
  id: IdParam;
  name: string;
  description?: string;
  conditions?: JsonObject;
  actions: JsonObject | JsonObject[];
  [key: string]: unknown;
}

export const CANONICAL_PROJECT_MODULES = [
  'work_package_tracking',
  'gantt',
  'boards',
  'backlogs',
  'calendar',
  'team_planner',
  'wiki',
  'time_and_costs',
] as const;

export type EnabledModule = (typeof CANONICAL_PROJECT_MODULES)[number];

export interface ProjectDto {
  id: IdParam;
  identifier: string;
  name: string;
  description?: string;
  parent_id?: IdParam | null;
  path?: string;
  public?: boolean;
  active?: boolean;
  enabled_modules?: EnabledModule[];
  custom_data?: JsonObject;
  [key: string]: unknown;
}

export interface ProjectMembershipRoleDto {
  role_id: IdParam;
  role_name?: string;
}

export interface ProjectMembershipDto {
  id: IdParam;
  project_id?: IdParam;
  user_id?: IdParam | null;
  group_id?: IdParam | null;
  role_ids: IdParam[];
  roles?: ProjectMembershipRoleDto[];
  [key: string]: unknown;
}

export interface SupervisorOverrideDto {
  id: IdParam;
  project_id?: IdParam;
  user_id: IdParam;
  supervisor_user_id: IdParam;
  [key: string]: unknown;
}

export interface VersionDto {
  id: IdParam;
  project_id?: IdParam;
  name: string;
  description?: string;
  status?: 'open' | 'locked' | 'closed' | string;
  effective_date?: string | null;
  [key: string]: unknown;
}

export interface CategoryDto {
  id: IdParam;
  project_id?: IdParam;
  name: string;
  assigned_to_id?: IdParam | null;
  [key: string]: unknown;
}

export type WpRelationType =
  | 'blocks'
  | 'precedes'
  | 'follows'
  | 'relates'
  | 'duplicates'
  | 'includes'
  | 'requires'
  | 'partof';

export interface WorkPackageDto {
  id: IdParam;
  project_id: IdParam;
  type_id: IdParam;
  status_id: IdParam;
  priority_id?: IdParam;
  subject: string;
  description?: string;
  author_id?: IdParam;
  assigned_to_id?: IdParam | null;
  parent_id?: IdParam | null;
  version_id?: IdParam | null;
  category_id?: IdParam | null;
  sprint_id?: IdParam | null;
  story_points?: number | null;
  estimated_hours?: number | null;
  start_date?: string | null;
  due_date?: string | null;
  schedule_manually?: boolean;
  done_ratio?: number;
  position?: number;
  custom_data?: JsonObject;
  lock_version?: number;
  [key: string]: unknown;
}

export interface WorkPackageQueryParams {
  project_id?: IdParam;
  filters?: string | JsonObject[];
  sort_by?: string;
  group_by?: string;
  show_hierarchies?: boolean;
  show_sums?: boolean;
  timestamps?: string;
  cursor?: string;
  offset?: number;
  limit?: number;
  [key: string]:
    | string
    | number
    | boolean
    | string[]
    | number[]
    | JsonObject[]
    | undefined
    | null;
}

export interface CreateWorkPackageRequest {
  project_id: IdParam;
  type_id?: IdParam;
  status_id?: IdParam;
  priority_id?: IdParam;
  subject: string;
  description?: string;
  assigned_to_id?: IdParam | null;
  parent_id?: IdParam | null;
  version_id?: IdParam | null;
  category_id?: IdParam | null;
  sprint_id?: IdParam | null;
  story_points?: number | null;
  estimated_hours?: number | null;
  start_date?: string | null;
  due_date?: string | null;
  schedule_manually?: boolean;
  custom_data?: JsonObject;
  [key: string]: unknown;
}

export interface BulkWorkPackagesRequest {
  action: 'edit' | 'move' | 'delete';
  work_package_ids: IdParam[];
  updates?: Partial<CreateWorkPackageRequest>;
  target_project_id?: IdParam;
  [key: string]: unknown;
}

export interface WorkPackageRelationDto {
  id: IdParam;
  from_id: IdParam;
  to_id: IdParam;
  relation_type: WpRelationType;
  lag?: number | null;
  description?: string | null;
  [key: string]: unknown;
}

export interface JournalDto {
  id: IdParam;
  notes?: string | null;
  is_internal?: boolean;
  user_id?: IdParam;
  created_at?: string;
  changes?: JsonObject[];
  details?: JsonObject[];
  [key: string]: unknown;
}

export interface AttachmentDto {
  id: IdParam;
  filename: string;
  content_type?: string;
  filesize?: number;
  digest?: string;
  sha256?: string;
  [key: string]: unknown;
}

export interface SavedQueryDto {
  id: IdParam;
  name: string;
  project_id?: IdParam | null;
  filters?: JsonObject[];
  sort_by?: string | string[];
  group_by?: string | null;
  columns?: string[];
  show_hierarchies?: boolean;
  display_sums?: boolean;
  is_public?: boolean;
  show_sums?: boolean;
  public?: boolean;
  [key: string]: unknown;
}

export interface NotificationDto {
  id: IdParam;
  reason?: string;
  read_at?: string | null;
  read_ian?: boolean;
  read?: boolean;
  resource_id?: IdParam;
  subject?: string;
  message?: string;
  created_at?: string;
  [key: string]: unknown;
}

export interface PendingApprovalDto {
  id: IdParam;
  request_id?: IdParam;
  work_package_id: IdParam;
  current_step?: number;
  current_step_order?: number;
  total_steps?: number;
  target_status_id?: IdParam;
  approver_type?: string;
  expected_approver_id?: IdParam;
  delegated_from_user_id?: IdParam | null;
  delegated_for_user_id?: IdParam | null;
  delegated_for_login?: string | null;
  [key: string]: unknown;
}

export interface DashboardDto {
  id?: IdParam;
  widgets: JsonObject[];
  [key: string]: unknown;
}

export type BoardMode =
  | 'free'
  | 'status'
  | 'assignee'
  | 'version'
  | 'subproject'
  | 'parent_child'
  | 'custom_field';

export interface CreateBoardColumnInput {
  name: string;
  match_value?: unknown;
  color?: string;
  position?: number;
  wip_limit?: number;
  [key: string]: unknown;
}

export interface BoardDto {
  id: IdParam;
  project_id?: IdParam;
  name: string;
  board_mode: BoardMode;
  custom_field_id?: IdParam | null;
  sprint_id?: IdParam | null;
  columns?: Array<CreateBoardColumnInput | JsonObject>;
  [key: string]: unknown;
}

export interface SprintDto {
  id: IdParam;
  project_id?: IdParam;
  name: string;
  status?: 'planned' | 'future' | 'active' | 'completed' | 'closed' | string;
  goal?: string;
  start_date?: string | null;
  finish_date?: string | null;
  end_date?: string | null;
  [key: string]: unknown;
}

export interface BacklogOverviewResponse {
  sprints: SprintDto[];
  buckets: JsonObject[];
  backlog_items: WorkPackageDto[];
  sprint_items: Record<string, WorkPackageDto[]>;
  [key: string]: unknown;
}

export interface WikiPageDto {
  id: IdParam;
  project_id?: IdParam;
  title: string;
  slug: string;
  content: string;
  parent_id?: IdParam | null;
  version?: number;
  [key: string]: unknown;
}

export interface TimeEntryDto {
  id: IdParam;
  project_id: IdParam;
  work_package_id?: IdParam | null;
  user_id?: IdParam;
  activity_id?: IdParam;
  hours: number;
  spent_on: string;
  comments?: string;
  [key: string]: unknown;
}

export interface CostEntryDto {
  id: IdParam;
  project_id: IdParam;
  work_package_id?: IdParam | null;
  cost_type_id: IdParam;
  units: number;
  spent_on: string;
  cost?: number | string;
  comments?: string;
  [key: string]: unknown;
}

export interface NotificationsWsOptions {
  token?: string;
  queryTokenParam?: string;
  timeoutMs?: number;
}

export interface NotificationWsSession {
  readonly ws: WebSocket;
  readonly receivedMessages: unknown[];
  waitForMessage<T = JsonObject>(
    predicate?: (msg: unknown) => boolean,
    timeoutMs?: number,
  ): Promise<T>;
  close(code?: number, reason?: string): Promise<void>;
}

export interface OpenHelmApiClientOptions {
  baseUrl?: string;
  bearerToken?: string;
  cookies?: Record<string, string>;
  defaultHeaders?: Record<string, string>;
  timeoutMs?: number;
}

export type ListEnvelope<T> = T[] | { items?: T[]; data?: T[]; results?: T[] };

export function unwrapList<T>(payload: ListEnvelope<T>): T[] {
  if (Array.isArray(payload)) {
    return payload;
  }
  if (Array.isArray(payload.items)) {
    return payload.items;
  }
  if (Array.isArray(payload.data)) {
    return payload.data;
  }
  if (Array.isArray(payload.results)) {
    return payload.results;
  }
  return [];
}

function normalizeBaseUrl(raw?: string): string {
  const chosen = raw ?? process.env.OPENHELM_BASE_URL ?? 'http://localhost:8080';
  return chosen.replace(/\/+$/, '');
}

function normalizeUserPayload(
  body: Partial<CreateUserRequest>,
  isCreate: boolean,
): JsonObject {
  const payload: JsonObject = {};
  if (body.login !== undefined) {
    payload['login'] = body.login;
  }
  if (body.email !== undefined) {
    payload['email'] = body.email;
  }
  const firstname = body.firstname ?? body.first_name;
  if (firstname !== undefined) {
    payload['firstname'] = firstname;
  } else if (isCreate) {
    payload['firstname'] = 'E2E';
  }
  const lastname = body.lastname ?? body.last_name;
  if (lastname !== undefined) {
    payload['lastname'] = lastname;
  } else if (isCreate) {
    payload['lastname'] = 'User';
  }
  if (body.password !== undefined) {
    payload['password'] = body.password;
  }
  const isAdmin = body.is_admin ?? body.admin;
  if (isAdmin !== undefined) {
    payload['is_admin'] = isAdmin;
  }
  const status =
    body.status ??
    (body.active === undefined ? undefined : body.active ? 'active' : 'locked');
  if (status !== undefined) {
    payload['status'] = status;
  }
  if (body.language !== undefined) {
    payload['language'] = body.language;
  }
  return payload;
}

function normalizeAdminUserDto(dto: AdminUserDto): AdminUserDto {
  const firstname = dto.firstname ?? dto.first_name;
  const lastname = dto.lastname ?? dto.last_name;
  const isAdmin = dto.is_admin ?? dto.admin;
  const active =
    dto.active ?? (dto.status !== undefined ? dto.status === 'active' : undefined);
  const fullName = [firstname, lastname].filter(Boolean).join(' ');
  const resolvedId = dto.id ?? (dto['user_id'] as IdParam | undefined) ?? dto.id;
  return {
    ...dto,
    id: resolvedId,
    firstname,
    lastname,
    first_name: dto.first_name ?? firstname,
    last_name: dto.last_name ?? lastname,
    is_admin: isAdmin,
    admin: dto.admin ?? isAdmin,
    active,
    locked: dto.locked ?? (dto.status !== undefined ? dto.status === 'locked' : undefined),
    display_name: dto.display_name ?? (fullName || dto.login),
  };
}

function normalizeOrgMembershipItem(item: OrgMembershipDto): JsonObject {
  const payload: JsonObject = { ...item };
  if (payload['job_title'] === undefined && item.title !== undefined) {
    payload['job_title'] = item.title;
  }
  delete payload['title'];
  return payload;
}

function normalizeOrgMembershipDto(dto: OrgMembershipDto): OrgMembershipDto {
  return {
    ...dto,
    job_title: dto.job_title ?? dto.title ?? null,
    title: dto.title ?? dto.job_title ?? null,
  };
}

function normalizeApprovalStepsPayload(steps: WorkflowApprovalStepInput[]): WorkflowApprovalStepInput[] {
  return steps.map((s) => {
    const out: WorkflowApprovalStepInput = {
      step_order: s.step_order,
      approver_type: s.approver_type,
    };
    if (s.role_id !== undefined) {
      out.role_id = s.role_id;
    }
    if (s.specific_user_id !== undefined) {
      out.specific_user_id = s.specific_user_id;
    }
    return out;
  });
}

function normalizeAuthProviderPayload(body: Partial<Omit<AuthProviderDto, 'id'>>): JsonObject {
  const payload: JsonObject = { ...body };
  if (payload['display_name'] === undefined && body.name !== undefined) {
    payload['display_name'] = body.name;
  }
  if (payload['options'] === undefined && body.config !== undefined) {
    payload['options'] = body.config;
  }
  delete payload['name'];
  delete payload['config'];
  return payload;
}

function normalizeAuthProviderDto(dto: AuthProviderDto): AuthProviderDto {
  return {
    ...dto,
    display_name: dto.display_name ?? dto.name,
    name: dto.name ?? dto.display_name ?? dto.slug,
    options: dto.options ?? dto.config,
    config: dto.config ?? dto.options,
  };
}

function normalizeCustomFieldPayload(body: Partial<Omit<CustomFieldDto, 'id'>>): JsonObject {
  return { ...body };
}

function normalizeCustomFieldDto(dto: CustomFieldDto): CustomFieldDto {
  return dto;
}

function normalizeSavedQueryPayload(body: Partial<SavedQueryDto>): JsonObject {
  const payload: JsonObject = { ...body };
  if (payload['is_public'] === undefined && body.public !== undefined) {
    payload['is_public'] = body.public;
  }
  if (payload['display_sums'] === undefined && body.show_sums !== undefined) {
    payload['display_sums'] = body.show_sums;
  }
  delete payload['public'];
  delete payload['show_sums'];
  return payload;
}

function normalizeSavedQueryDto(dto: SavedQueryDto): SavedQueryDto {
  const isPublic = dto.is_public ?? dto.public;
  const displaySums = dto.display_sums ?? dto.show_sums;
  return {
    ...dto,
    ...(isPublic !== undefined ? { is_public: isPublic, public: isPublic } : {}),
    ...(displaySums !== undefined ? { display_sums: displaySums, show_sums: displaySums } : {}),
  };
}

function normalizeProjectMembershipDto(dto: ProjectMembershipDto): ProjectMembershipDto {
  const roleIds =
    dto.role_ids ??
    (Array.isArray(dto.roles) ? dto.roles.map((r) => r.role_id) : []);
  return {
    ...dto,
    role_ids: roleIds,
  };
}

function encId(id: IdParam): string {
  return encodeURIComponent(String(id));
}

function buildUrl(baseUrl: string, path: string, query?: QueryParams): string {
  const normalizedPath = path.startsWith('/') ? path : `/${path}`;
  const url = new URL(`${baseUrl}${normalizedPath}`);
  if (query) {
    for (const [key, value] of Object.entries(query)) {
      if (value === undefined || value === null) {
        continue;
      }
      if (Array.isArray(value)) {
        const hasObjects = value.some((item) => typeof item === 'object' && item !== null);
        if (hasObjects) {
          url.searchParams.set(key, JSON.stringify(value));
        } else {
          for (const item of value) {
            url.searchParams.append(key, String(item));
          }
        }
      } else {
        url.searchParams.set(key, String(value));
      }
    }
  }
  return url.toString();
}

function extractSetCookieHeaders(headers: Headers): string[] {
  const headersWithGetSetCookie = headers as Headers & { getSetCookie?: () => string[] };
  if (typeof headersWithGetSetCookie.getSetCookie === 'function') {
    return headersWithGetSetCookie.getSetCookie();
  }
  const combined = headers.get('set-cookie');
  if (!combined) {
    return [];
  }
  return combined.split(/,(?=\s*[A-Za-z0-9_.-]+=)/);
}

function toUint8Array(data: Buffer | Uint8Array): Uint8Array<ArrayBuffer> {
  const copy = new Uint8Array(data.byteLength);
  copy.set(data);
  return copy;
}

type NodeWebSocketConstructor = new (
  url: string,
  init?: { headers?: Record<string, string> },
) => WebSocket;

export class OpenHelmApiClient {
  readonly baseUrl: string;
  private bearerToken: string | null;
  private readonly cookies: Map<string, string>;
  private readonly defaultHeaders: Record<string, string>;
  private readonly timeoutMs: number;

  constructor(options?: OpenHelmApiClientOptions) {
    this.baseUrl = normalizeBaseUrl(options?.baseUrl);
    this.bearerToken = options?.bearerToken ?? null;
    this.cookies = new Map<string, string>(
      options?.cookies ? Object.entries(options.cookies) : [],
    );
    this.defaultHeaders = { ...(options?.defaultHeaders ?? {}) };
    this.timeoutMs = options?.timeoutMs ?? 30_000;
  }

  setBearerToken(token: string | null): void {
    this.bearerToken = token;
  }

  getBearerToken(): string | null {
    return this.bearerToken;
  }

  setCookie(name: string, value: string): void {
    this.cookies.set(name, value);
  }

  getCookies(): Record<string, string> {
    return Object.fromEntries(this.cookies.entries());
  }

  clearAuth(): void {
    this.bearerToken = null;
    this.cookies.clear();
  }

  withBearerToken(token: string): OpenHelmApiClient {
    return new OpenHelmApiClient({
      baseUrl: this.baseUrl,
      bearerToken: token,
      cookies: this.getCookies(),
      defaultHeaders: this.defaultHeaders,
      timeoutMs: this.timeoutMs,
    });
  }

  clone(): OpenHelmApiClient {
    return new OpenHelmApiClient({
      baseUrl: this.baseUrl,
      bearerToken: this.bearerToken ?? undefined,
      cookies: this.getCookies(),
      defaultHeaders: this.defaultHeaders,
      timeoutMs: this.timeoutMs,
    });
  }

  private buildHeaders(options?: RawRequestOptions): Record<string, string> {
    const headers: Record<string, string> = {
      Accept: 'application/json',
      ...this.defaultHeaders,
      ...(options?.headers ?? {}),
    };

    if (!options?.skipAuth) {
      if (this.bearerToken && !headers['Authorization'] && !headers['authorization']) {
        headers['Authorization'] = `Bearer ${this.bearerToken}`;
      }
      if (this.cookies.size > 0 && !headers['Cookie'] && !headers['cookie']) {
        headers['Cookie'] = Array.from(this.cookies.entries())
          .map(([name, val]) => `${name}=${val}`)
          .join('; ');
      }
    }

    if (options?.contentType) {
      headers['Content-Type'] = options.contentType;
    } else if (
      options?.body !== undefined &&
      options?.rawBody === undefined &&
      !headers['Content-Type'] &&
      !headers['content-type']
    ) {
      headers['Content-Type'] = 'application/json';
    }

    return headers;
  }

  private storeCookies(headers: Headers): void {
    for (const rawCookie of extractSetCookieHeaders(headers)) {
      const firstPart = rawCookie.split(';', 1)[0]?.trim();
      if (!firstPart) {
        continue;
      }
      const eqIdx = firstPart.indexOf('=');
      if (eqIdx <= 0) {
        continue;
      }
      const name = firstPart.slice(0, eqIdx).trim();
      const value = firstPart.slice(eqIdx + 1).trim();
      const semiIdx = rawCookie.indexOf(';');
      const attributes = semiIdx >= 0 ? rawCookie.slice(semiIdx + 1) : '';
      const maxAgeMatch = attributes.match(/(?:^|;)\s*Max-Age\s*=\s*(-?\d+)(?:\s*;|\s*$)/i);
      const isExpiredMaxAge =
        maxAgeMatch?.[1] !== undefined && Number.parseInt(maxAgeMatch[1], 10) <= 0;
      if (value === '' || isExpiredMaxAge) {
        this.cookies.delete(name);
      } else {
        this.cookies.set(name, value);
      }
    }
  }

  private encodeBody(options?: RawRequestOptions): BodyInit | undefined {
    if (!options) {
      return undefined;
    }
    if (options.rawBody !== undefined) {
      if (typeof options.rawBody === 'string' || options.rawBody instanceof FormData) {
        return options.rawBody;
      }
      return toUint8Array(options.rawBody);
    }
    if (options.body !== undefined) {
      return JSON.stringify(options.body);
    }
    return undefined;
  }

  async rawRequest(
    method: HttpMethod,
    path: string,
    options?: RawRequestOptions,
  ): Promise<RawResponse> {
    const url = buildUrl(this.baseUrl, path, options?.query);
    const headers = this.buildHeaders(options);
    const body = this.encodeBody(options);
    const timeout = options?.timeoutMs ?? this.timeoutMs;

    const response = await fetch(url, {
      method,
      headers,
      body,
      redirect: options?.redirect ?? 'follow',
      signal: AbortSignal.timeout(timeout),
    });

    this.storeCookies(response.headers);
    const bodyText = await response.text();

    let json: unknown | null = null;
    if (bodyText.trim().length > 0) {
      try {
        json = JSON.parse(bodyText) as unknown;
      } catch {
        json = null;
      }
    }

    return {
      status: response.status,
      ok: response.ok,
      headers: response.headers,
      bodyText,
      json,
    };
  }

  async requestJson<T = unknown>(
    method: HttpMethod,
    path: string,
    options?: RawRequestOptions,
  ): Promise<T> {
    const response = await this.rawRequest(method, path, options);
    if (!response.ok) {
      throw new ApiError(method, path, response);
    }
    if (response.status === 204 || response.bodyText.trim() === '') {
      return undefined as T;
    }
    if (response.json !== null) {
      return response.json as T;
    }
    return response.bodyText as unknown as T;
  }

  async downloadBinary(path: string, query?: QueryParams): Promise<BinaryResponse> {
    const url = buildUrl(this.baseUrl, path, query);
    const headers = this.buildHeaders({ headers: { Accept: '*/*' } });
    const response = await fetch(url, {
      method: 'GET',
      headers,
      signal: AbortSignal.timeout(this.timeoutMs),
    });

    this.storeCookies(response.headers);
    const arrayBuf = await response.arrayBuffer();
    const buffer = Buffer.from(arrayBuf);

    if (!response.ok) {
      const bodyText = buffer.toString('utf8');
      let json: unknown | null = null;
      try {
        json = JSON.parse(bodyText) as unknown;
      } catch {
        json = null;
      }
      throw new ApiError('GET', path, {
        status: response.status,
        ok: response.ok,
        headers: response.headers,
        bodyText,
        json,
      });
    }

    return {
      status: response.status,
      headers: response.headers,
      buffer,
      contentType: response.headers.get('content-type'),
      contentDisposition: response.headers.get('content-disposition'),
    };
  }

  async connectNotificationsWs(options?: NotificationsWsOptions): Promise<NotificationWsSession> {
    const wsBase = this.baseUrl.replace(/^http:\/\//i, 'ws://').replace(/^https:\/\//i, 'wss://');
    const wsUrl = new URL(`${wsBase}/api/v1/ws/notifications`);
    const token = options?.token ?? this.bearerToken;
    if (token && options?.queryTokenParam) {
      wsUrl.searchParams.set(options.queryTokenParam, token);
    }

    const headers: Record<string, string> = {};
    if (token) {
      headers['Authorization'] = `Bearer ${token}`;
    }
    if (this.cookies.size > 0) {
      headers['Cookie'] = Array.from(this.cookies.entries())
        .map(([k, v]) => `${k}=${v}`)
        .join('; ');
    }

    const WsCtor = WebSocket as unknown as NodeWebSocketConstructor;
    const ws = new WsCtor(wsUrl.toString(), { headers });
    const receivedMessages: unknown[] = [];
    const waiters: Array<{
      predicate?: (msg: unknown) => boolean;
      resolve: (msg: unknown) => void;
      reject: (err: Error) => void;
      timer: ReturnType<typeof setTimeout>;
    }> = [];

    ws.addEventListener('message', (event) => {
      let parsed: unknown = event.data;
      if (typeof event.data === 'string') {
        try {
          parsed = JSON.parse(event.data) as unknown;
        } catch {
          parsed = event.data;
        }
      }
      receivedMessages.push(parsed);

      for (let i = waiters.length - 1; i >= 0; i -= 1) {
        const waiter = waiters[i];
        if (!waiter) {
          continue;
        }
        if (!waiter.predicate || waiter.predicate(parsed)) {
          clearTimeout(waiter.timer);
          waiters.splice(i, 1);
          waiter.resolve(parsed);
        }
      }
    });

    const connectTimeoutMs = options?.timeoutMs ?? 10_000;
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new Error(`WebSocket connection to ${wsUrl.toString()} timed out after ${connectTimeoutMs}ms`));
      }, connectTimeoutMs);

      ws.addEventListener(
        'open',
        () => {
          clearTimeout(timer);
          resolve();
        },
        { once: true },
      );

      ws.addEventListener(
        'error',
        () => {
          clearTimeout(timer);
          reject(new Error(`WebSocket connection to ${wsUrl.toString()} failed`));
        },
        { once: true },
      );
    });

    return {
      ws,
      receivedMessages,
      waitForMessage<T = JsonObject>(
        predicate?: (msg: unknown) => boolean,
        timeoutMs = 10_000,
      ): Promise<T> {
        for (const existing of receivedMessages) {
          if (!predicate || predicate(existing)) {
            return Promise.resolve(existing as T);
          }
        }
        return new Promise<T>((resolve, reject) => {
          const timer = setTimeout(() => {
            const idx = waiters.findIndex((w) => w.timer === timer);
            if (idx >= 0) {
              waiters.splice(idx, 1);
            }
            reject(new Error(`Timed out waiting for WebSocket notification after ${timeoutMs}ms`));
          }, timeoutMs);

          waiters.push({
            predicate,
            resolve: (msg) => resolve(msg as T),
            reject,
            timer,
          });
        });
      },
      async close(code = 1000, reason = 'test done'): Promise<void> {
        if (ws.readyState === WebSocket.CLOSED) {
          return;
        }
        await new Promise<void>((resolve) => {
          const timer = setTimeout(() => resolve(), 2_000);
          ws.addEventListener(
            'close',
            () => {
              clearTimeout(timer);
              resolve();
            },
            { once: true },
          );
          ws.close(code, reason);
        });
      },
    };
  }

  // Health
  async healthz(): Promise<HealthzResponse> {
    return this.requestJson<HealthzResponse>('GET', '/healthz', { skipAuth: true });
  }

  // Auth (/api/v1/auth/*)
  async login(body: LoginRequest): Promise<LoginResponse> {
    const res = await this.requestJson<LoginResponse>('POST', '/api/v1/auth/login', {
      body,
      skipAuth: true,
    });
    const token = res.token ?? res.access_token ?? res.session_token;
    if (typeof token === 'string' && token.length > 0 && !res.totp_required) {
      this.setBearerToken(token);
    }
    return res;
  }

  async logout(): Promise<void> {
    try {
      await this.requestJson<void>('POST', '/api/v1/auth/logout');
    } finally {
      this.clearAuth();
    }
  }

  async me(): Promise<AuthMeResponse> {
    return this.requestJson<AuthMeResponse>('GET', '/api/v1/auth/me');
  }

  async setupTotp(): Promise<TotpSetupResponse> {
    const raw = await this.requestJson<Partial<TotpSetupResponse>>(
      'POST',
      '/api/v1/auth/totp/setup',
    );
    const secret = raw.secret_base32 ?? raw.secret ?? '';
    const otpauthUrl = raw.otpauth_url ?? raw.otpauth_uri;
    const qr = raw.qr_base64_png ?? raw.qr_svg;
    return {
      ...raw,
      secret_base32: secret,
      secret,
      ...(otpauthUrl !== undefined ? { otpauth_url: otpauthUrl, otpauth_uri: otpauthUrl } : {}),
      ...(qr !== undefined ? { qr_base64_png: qr, qr_svg: qr } : {}),
    };
  }

  async verifyTotp(body: { code: string }): Promise<JsonObject> {
    return this.requestJson<JsonObject>('POST', '/api/v1/auth/totp/verify', { body });
  }

  async disableTotp(body?: { current_password?: string; code?: string }): Promise<void> {
    await this.requestJson<void>('DELETE', '/api/v1/auth/totp', body ? { body } : undefined);
  }

  async listTokens(): Promise<PatTokenDto[]> {
    const res = await this.requestJson<ListEnvelope<PatTokenDto>>('GET', '/api/v1/auth/tokens');
    return unwrapList(res);
  }

  async createToken(body: CreatePatRequest): Promise<PatTokenDto> {
    const raw = await this.requestJson<CreatePatResponse | PatTokenDto>(
      'POST',
      '/api/v1/auth/tokens',
      { body },
    );
    if (
      raw &&
      typeof raw === 'object' &&
      'plaintext_token' in raw &&
      raw.token &&
      typeof raw.token === 'object'
    ) {
      return {
        ...raw.token,
        token: raw.plaintext_token,
        plaintext_token: raw.plaintext_token,
      };
    }
    return raw as PatTokenDto;
  }

  async revokeToken(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/auth/tokens/${encId(id)}`);
  }

  async oidcLogin(slug: string, query?: QueryParams): Promise<RawResponse> {
    return this.rawRequest('GET', `/api/v1/auth/oidc/${encodeURIComponent(slug)}/login`, {
      query,
      redirect: 'manual',
    });
  }

  async oidcCallback(slug: string, query: QueryParams): Promise<RawResponse> {
    return this.rawRequest('GET', `/api/v1/auth/oidc/${encodeURIComponent(slug)}/callback`, {
      query,
      redirect: 'manual',
    });
  }

  async ldapLogin(body: LdapLoginRequest): Promise<LoginResponse> {
    const res = await this.requestJson<LoginResponse>('POST', '/api/v1/auth/ldap/login', {
      body,
      skipAuth: true,
    });
    const token = res.token ?? res.access_token ?? res.session_token;
    if (typeof token === 'string' && token.length > 0 && !res.totp_required) {
      this.setBearerToken(token);
    }
    return res;
  }

  async samlMetadata(slug: string): Promise<RawResponse> {
    return this.rawRequest('GET', `/api/v1/auth/saml/${encodeURIComponent(slug)}/metadata`, {
      headers: { Accept: 'application/samlmetadata+xml, application/xml, text/xml' },
      skipAuth: true,
    });
  }

  async samlLogin(slug: string, query?: QueryParams): Promise<RawResponse> {
    return this.rawRequest('GET', `/api/v1/auth/saml/${encodeURIComponent(slug)}/login`, {
      query,
      redirect: 'manual',
    });
  }

  async samlAcs(slug: string, formBody: Record<string, string>): Promise<RawResponse> {
    const encoded = new URLSearchParams(formBody).toString();
    return this.rawRequest('POST', `/api/v1/auth/saml/${encodeURIComponent(slug)}/acs`, {
      rawBody: encoded,
      contentType: 'application/x-www-form-urlencoded',
      redirect: 'manual',
    });
  }

  // Admin (/api/v1/admin/*)
  async listUsers(query?: QueryParams): Promise<AdminUserDto[]> {
    if (query?.page !== undefined || query?.page_size !== undefined) {
      const res = await this.requestJson<ListEnvelope<AdminUserDto>>('GET', '/api/v1/admin/users', {
        query,
      });
      return unwrapList(res).map(normalizeAdminUserDto);
    }
    const collected: AdminUserDto[] = [];
    for (let page = 1; page <= 50; page++) {
      const res = await this.requestJson<ListEnvelope<AdminUserDto>>('GET', '/api/v1/admin/users', {
        query: { ...(query ?? {}), page, page_size: 200 },
      });
      const batch = unwrapList(res).map(normalizeAdminUserDto);
      collected.push(...batch);
      const totalRaw = !Array.isArray(res) ? (res as { total?: unknown }).total : undefined;
      const total = typeof totalRaw === 'number' ? totalRaw : batch.length;
      if (collected.length >= total || batch.length === 0) {
        break;
      }
    }
    return collected;
  }

  async createUser(body: CreateUserRequest): Promise<AdminUserDto> {
    const created = await this.requestJson<AdminUserDto>('POST', '/api/v1/admin/users', {
      body: normalizeUserPayload(body, true),
    });
    return normalizeAdminUserDto(created);
  }

  async getUser(id: IdParam): Promise<AdminUserDto> {
    const users = await this.listUsers({ page_size: 200 });
    const found = users.find((u) => String(u.id) === String(id));
    if (!found) {
      throw new Error(`User ${id} not found via GET /api/v1/admin/users`);
    }
    return found;
  }

  async updateUser(id: IdParam, body: Partial<CreateUserRequest>): Promise<AdminUserDto> {
    const updated = await this.requestJson<AdminUserDto>(
      'PATCH',
      `/api/v1/admin/users/${encId(id)}`,
      { body: normalizeUserPayload(body, false) },
    );
    return normalizeAdminUserDto(updated);
  }

  async deleteUser(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/users/${encId(id)}`);
  }

  async listGroups(): Promise<GroupDto[]> {
    const res = await this.requestJson<ListEnvelope<GroupDto>>('GET', '/api/v1/admin/groups');
    return unwrapList(res);
  }

  async createGroup(body: { name: string }): Promise<GroupDto> {
    return this.requestJson<GroupDto>('POST', '/api/v1/admin/groups', { body });
  }

  async updateGroup(id: IdParam, body: { name: string }): Promise<GroupDto> {
    return this.requestJson<GroupDto>('PATCH', `/api/v1/admin/groups/${encId(id)}`, { body });
  }

  async deleteGroup(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/groups/${encId(id)}`);
  }

  async listGroupMembers(groupId: IdParam): Promise<AdminUserDto[]> {
    const res = await this.requestJson<ListEnvelope<AdminUserDto>>(
      'GET',
      `/api/v1/admin/groups/${encId(groupId)}/members`,
    );
    return unwrapList(res).map((m) =>
      normalizeAdminUserDto({
        ...m,
        id: m.id ?? (m['user_id'] as IdParam),
      }),
    );
  }

  async addGroupMember(groupId: IdParam, userId: IdParam): Promise<JsonObject> {
    const numericId = Number(userId);
    const uid = Number.isFinite(numericId) && String(numericId) === String(userId) ? numericId : userId;
    const res = await this.requestJson<JsonObject | AdminUserDto[]>(
      'POST',
      `/api/v1/admin/groups/${encId(groupId)}/members`,
      {
        body: { user_ids: [uid] },
      },
    );
    return Array.isArray(res) ? { items: res } : res;
  }

  async removeGroupMember(groupId: IdParam, userId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/admin/groups/${encId(groupId)}/members/${encId(userId)}`,
    );
  }

  async listOrgMemberships(query?: QueryParams): Promise<OrgMembershipDto[]> {
    if (query?.page !== undefined || query?.page_size !== undefined) {
      const res = await this.requestJson<ListEnvelope<OrgMembershipDto>>(
        'GET',
        '/api/v1/admin/org-memberships',
        { query },
      );
      return unwrapList(res).map(normalizeOrgMembershipDto);
    }
    const collected: OrgMembershipDto[] = [];
    for (let page = 1; page <= 50; page++) {
      const res = await this.requestJson<ListEnvelope<OrgMembershipDto>>(
        'GET',
        '/api/v1/admin/org-memberships',
        { query: { ...(query ?? {}), page, page_size: 200 } },
      );
      const batch = unwrapList(res).map(normalizeOrgMembershipDto);
      collected.push(...batch);
      const totalRaw = !Array.isArray(res) ? (res as { total?: unknown }).total : undefined;
      const total = typeof totalRaw === 'number' ? totalRaw : batch.length;
      if (collected.length >= total || batch.length === 0) {
        break;
      }
    }
    return collected;
  }

  async upsertOrgMemberships(
    body: OrgMembershipDto | OrgMembershipDto[] | { items: OrgMembershipDto[] },
  ): Promise<JsonObject> {
    const payload = Array.isArray(body)
      ? { items: body.map(normalizeOrgMembershipItem) }
      : 'items' in body && Array.isArray((body as { items?: unknown }).items)
        ? { items: ((body as { items: OrgMembershipDto[] }).items).map(normalizeOrgMembershipItem) }
        : normalizeOrgMembershipItem(body as OrgMembershipDto);
    return this.requestJson<JsonObject>('PUT', '/api/v1/admin/org-memberships', {
      body: payload,
    });
  }

  async createOrgMembership(body: OrgMembershipDto): Promise<BatchOrgMembershipResultDto> {
    return this.requestJson<BatchOrgMembershipResultDto>(
      'POST',
      '/api/v1/admin/org-memberships',
      { body: normalizeOrgMembershipItem(body) },
    );
  }

  async importOrgMembershipsCsv(
    csvContent: string | Buffer,
    options?: { filename?: string; contentType?: 'multipart' | 'text/csv' },
  ): Promise<JsonObject> {
    if (options?.contentType === 'text/csv') {
      return this.requestJson<JsonObject>('POST', '/api/v1/admin/org-memberships/import-csv', {
        rawBody: csvContent,
        contentType: 'text/csv',
      });
    }
    const formData = new FormData();
    const bytes = typeof csvContent === 'string' ? Buffer.from(csvContent, 'utf8') : csvContent;
    formData.append(
      'file',
      new Blob([toUint8Array(bytes)], { type: 'text/csv' }),
      options?.filename ?? 'org_memberships.csv',
    );
    return this.requestJson<JsonObject>('POST', '/api/v1/admin/org-memberships/import-csv', {
      rawBody: formData,
    });
  }

  async listApprovalDelegations(): Promise<ApprovalDelegationDto[]> {
    const res = await this.requestJson<ListEnvelope<ApprovalDelegationDto>>(
      'GET',
      '/api/v1/admin/approval-delegations',
    );
    return unwrapList(res);
  }

  async createApprovalDelegation(
    body: Omit<ApprovalDelegationDto, 'id'>,
  ): Promise<ApprovalDelegationDto> {
    return this.requestJson<ApprovalDelegationDto>('POST', '/api/v1/admin/approval-delegations', {
      body,
    });
  }

  async deleteApprovalDelegation(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/approval-delegations/${encId(id)}`);
  }

  async listRoles(): Promise<RoleDto[]> {
    const res = await this.requestJson<ListEnvelope<RoleDto>>('GET', '/api/v1/admin/roles');
    return unwrapList(res);
  }

  async createRole(body: Omit<RoleDto, 'id'>): Promise<RoleDto> {
    return this.requestJson<RoleDto>('POST', '/api/v1/admin/roles', { body });
  }

  async updateRole(id: IdParam, body: Partial<Omit<RoleDto, 'id'>>): Promise<RoleDto> {
    return this.requestJson<RoleDto>('PATCH', `/api/v1/admin/roles/${encId(id)}`, { body });
  }

  async deleteRole(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/roles/${encId(id)}`);
  }

  async listTypes(): Promise<WpTypeDto[]> {
    const res = await this.requestJson<ListEnvelope<WpTypeDto>>('GET', '/api/v1/admin/types');
    return unwrapList(res);
  }

  async createType(body: Omit<WpTypeDto, 'id'>): Promise<WpTypeDto> {
    return this.requestJson<WpTypeDto>('POST', '/api/v1/admin/types', { body });
  }

  async updateType(id: IdParam, body: Partial<Omit<WpTypeDto, 'id'>>): Promise<WpTypeDto> {
    return this.requestJson<WpTypeDto>('PATCH', `/api/v1/admin/types/${encId(id)}`, { body });
  }

  async deleteType(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/types/${encId(id)}`);
  }

  async listStatuses(): Promise<WpStatusDto[]> {
    const res = await this.requestJson<ListEnvelope<WpStatusDto>>('GET', '/api/v1/admin/statuses');
    return unwrapList(res);
  }

  async createStatus(body: Omit<WpStatusDto, 'id'>): Promise<WpStatusDto> {
    return this.requestJson<WpStatusDto>('POST', '/api/v1/admin/statuses', { body });
  }

  async updateStatus(id: IdParam, body: Partial<Omit<WpStatusDto, 'id'>>): Promise<WpStatusDto> {
    return this.requestJson<WpStatusDto>('PATCH', `/api/v1/admin/statuses/${encId(id)}`, { body });
  }

  async deleteStatus(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/statuses/${encId(id)}`);
  }

  async listPriorities(): Promise<PriorityDto[]> {
    const res = await this.requestJson<ListEnvelope<PriorityDto>>(
      'GET',
      '/api/v1/admin/priorities',
    );
    return unwrapList(res);
  }

  async createPriority(body: Omit<PriorityDto, 'id'>): Promise<PriorityDto> {
    return this.requestJson<PriorityDto>('POST', '/api/v1/admin/priorities', { body });
  }

  async updatePriority(id: IdParam, body: Partial<Omit<PriorityDto, 'id'>>): Promise<PriorityDto> {
    return this.requestJson<PriorityDto>('PATCH', `/api/v1/admin/priorities/${encId(id)}`, { body });
  }

  async deletePriority(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/priorities/${encId(id)}`);
  }

  async listCustomFields(): Promise<CustomFieldDto[]> {
    const res = await this.requestJson<ListEnvelope<CustomFieldDto>>(
      'GET',
      '/api/v1/admin/custom-fields',
    );
    return unwrapList(res).map(normalizeCustomFieldDto);
  }

  async createCustomField(body: Omit<CustomFieldDto, 'id'>): Promise<CustomFieldDto> {
    const created = await this.requestJson<CustomFieldDto>('POST', '/api/v1/admin/custom-fields', {
      body: normalizeCustomFieldPayload(body),
    });
    return normalizeCustomFieldDto(created);
  }

  async updateCustomField(
    id: IdParam,
    body: Partial<Omit<CustomFieldDto, 'id'>>,
  ): Promise<CustomFieldDto> {
    const updated = await this.requestJson<CustomFieldDto>(
      'PATCH',
      `/api/v1/admin/custom-fields/${encId(id)}`,
      {
        body: normalizeCustomFieldPayload(body),
      },
    );
    return normalizeCustomFieldDto(updated);
  }

  async deleteCustomField(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/custom-fields/${encId(id)}`);
  }

  async listWorkflows(query?: QueryParams): Promise<WorkflowDto[]> {
    const res = await this.requestJson<ListEnvelope<WorkflowDto>>(
      'GET',
      '/api/v1/admin/workflows',
      { query },
    );
    return unwrapList(res);
  }

  async createWorkflow(body: Omit<WorkflowDto, 'id'>): Promise<WorkflowDto> {
    return this.requestJson<WorkflowDto>('POST', '/api/v1/admin/workflows', { body });
  }

  async updateWorkflow(id: IdParam, body: Partial<Omit<WorkflowDto, 'id'>>): Promise<WorkflowDto> {
    return this.requestJson<WorkflowDto>('PATCH', `/api/v1/admin/workflows/${encId(id)}`, { body });
  }

  async deleteWorkflow(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/workflows/${encId(id)}`);
  }

  async listWorkflowApprovalGates(): Promise<WorkflowApprovalGateDto[]> {
    const res = await this.requestJson<ListEnvelope<WorkflowApprovalGateDto>>(
      'GET',
      '/api/v1/admin/workflow-approval-gates',
    );
    return unwrapList(res);
  }

  async createWorkflowApprovalGate(
    body: Omit<WorkflowApprovalGateDto, 'id'> & { steps: WorkflowApprovalStepInput[] },
  ): Promise<WorkflowApprovalGateDto> {
    return this.requestJson<WorkflowApprovalGateDto>(
      'POST',
      '/api/v1/admin/workflow-approval-gates',
      {
        body: {
          ...body,
          steps: normalizeApprovalStepsPayload(body.steps),
        },
      },
    );
  }

  async updateWorkflowApprovalGate(
    id: IdParam,
    body: Partial<Omit<WorkflowApprovalGateDto, 'id'>> & { steps?: WorkflowApprovalStepInput[] },
  ): Promise<WorkflowApprovalGateDto> {
    return this.requestJson<WorkflowApprovalGateDto>(
      'PATCH',
      `/api/v1/admin/workflow-approval-gates/${encId(id)}`,
      {
        body: {
          ...body,
          ...(Array.isArray(body.steps) ? { steps: normalizeApprovalStepsPayload(body.steps) } : {}),
        },
      },
    );
  }

  async deleteWorkflowApprovalGate(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/workflow-approval-gates/${encId(id)}`);
  }

  async listAuthProviders(): Promise<AuthProviderDto[]> {
    const res = await this.requestJson<ListEnvelope<AuthProviderDto>>(
      'GET',
      '/api/v1/admin/auth-providers',
    );
    return unwrapList(res).map(normalizeAuthProviderDto);
  }

  async createAuthProvider(body: Omit<AuthProviderDto, 'id'>): Promise<AuthProviderDto> {
    const created = await this.requestJson<AuthProviderDto>(
      'POST',
      '/api/v1/admin/auth-providers',
      { body: normalizeAuthProviderPayload(body) },
    );
    return normalizeAuthProviderDto(created);
  }

  async updateAuthProvider(
    id: IdParam,
    body: Partial<Omit<AuthProviderDto, 'id'>>,
  ): Promise<AuthProviderDto> {
    const updated = await this.requestJson<AuthProviderDto>(
      'PATCH',
      `/api/v1/admin/auth-providers/${encId(id)}`,
      {
        body: normalizeAuthProviderPayload(body),
      },
    );
    return normalizeAuthProviderDto(updated);
  }

  async deleteAuthProvider(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/auth-providers/${encId(id)}`);
  }

  async getWorkingDays(): Promise<WorkingDaysConfigDto> {
    return this.requestJson<WorkingDaysConfigDto>('GET', '/api/v1/admin/working-days');
  }

  async updateWorkingDays(body: WorkingDaysConfigDto): Promise<WorkingDaysConfigDto> {
    return this.requestJson<WorkingDaysConfigDto>('PUT', '/api/v1/admin/working-days', { body });
  }

  async listNonWorkingDays(): Promise<NonWorkingDayDto[]> {
    const res = await this.requestJson<ListEnvelope<NonWorkingDayDto>>(
      'GET',
      '/api/v1/admin/non-working-days',
    );
    return unwrapList(res);
  }

  async createNonWorkingDay(body: Omit<NonWorkingDayDto, 'id'>): Promise<NonWorkingDayDto> {
    return this.requestJson<NonWorkingDayDto>('POST', '/api/v1/admin/non-working-days', { body });
  }

  async deleteNonWorkingDay(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/non-working-days/${encId(id)}`);
  }

  async listCustomActions(): Promise<CustomActionDto[]> {
    const res = await this.requestJson<ListEnvelope<CustomActionDto>>(
      'GET',
      '/api/v1/admin/custom-actions',
    );
    return unwrapList(res);
  }

  async createCustomAction(body: Omit<CustomActionDto, 'id'>): Promise<CustomActionDto> {
    return this.requestJson<CustomActionDto>('POST', '/api/v1/admin/custom-actions', { body });
  }

  async updateCustomAction(
    id: IdParam,
    body: Partial<Omit<CustomActionDto, 'id'>>,
  ): Promise<CustomActionDto> {
    return this.requestJson<CustomActionDto>('PATCH', `/api/v1/admin/custom-actions/${encId(id)}`, {
      body,
    });
  }

  async deleteCustomAction(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/admin/custom-actions/${encId(id)}`);
  }

  // Projects (/api/v1/projects/*)
  async listProjects(query?: QueryParams): Promise<ProjectDto[]> {
    const res = await this.requestJson<ListEnvelope<ProjectDto>>('GET', '/api/v1/projects', {
      query,
    });
    return unwrapList(res);
  }

  async createProject(body: {
    identifier: string;
    name: string;
    description?: string;
    parent_id?: IdParam | null;
    public?: boolean;
    custom_data?: JsonObject;
  }): Promise<ProjectDto> {
    return this.requestJson<ProjectDto>('POST', '/api/v1/projects', { body });
  }

  async getProject(idOrIdentifier: IdParam): Promise<ProjectDto> {
    return this.requestJson<ProjectDto>('GET', `/api/v1/projects/${encId(idOrIdentifier)}`);
  }

  async updateProject(idOrIdentifier: IdParam, body: Partial<ProjectDto>): Promise<ProjectDto> {
    return this.requestJson<ProjectDto>('PATCH', `/api/v1/projects/${encId(idOrIdentifier)}`, { body });
  }

  async deleteProject(idOrIdentifier: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/projects/${encId(idOrIdentifier)}`);
  }

  async getProjectModules(projectId: IdParam): Promise<string[] | JsonObject> {
    return this.requestJson<string[] | JsonObject>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/modules`,
    );
  }

  async updateProjectModules(
    projectId: IdParam,
    modules: EnabledModule[] | { enabled_modules: EnabledModule[] },
  ): Promise<JsonObject> {
    const body = Array.isArray(modules) ? { enabled_modules: modules } : modules;
    return this.requestJson<JsonObject>('PUT', `/api/v1/projects/${encId(projectId)}/modules`, { body });
  }

  async listProjectMemberships(projectId: IdParam): Promise<ProjectMembershipDto[]> {
    const res = await this.requestJson<ListEnvelope<ProjectMembershipDto>>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/memberships`,
    );
    return unwrapList(res).map(normalizeProjectMembershipDto);
  }

  async createProjectMembership(
    projectId: IdParam,
    body: Omit<ProjectMembershipDto, 'id'>,
  ): Promise<ProjectMembershipDto> {
    const created = await this.requestJson<ProjectMembershipDto>(
      'POST',
      `/api/v1/projects/${encId(projectId)}/memberships`,
      { body },
    );
    return normalizeProjectMembershipDto(created);
  }

  async updateProjectMembership(
    projectId: IdParam,
    membershipId: IdParam,
    body: Partial<ProjectMembershipDto>,
  ): Promise<ProjectMembershipDto> {
    const updated = await this.requestJson<ProjectMembershipDto>(
      'PATCH',
      `/api/v1/projects/${encId(projectId)}/memberships/${encId(membershipId)}`,
      { body },
    );
    return normalizeProjectMembershipDto(updated);
  }

  async deleteProjectMembership(projectId: IdParam, membershipId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/projects/${encId(projectId)}/memberships/${encId(membershipId)}`,
    );
  }

  async listSupervisorOverrides(projectId: IdParam): Promise<SupervisorOverrideDto[]> {
    const res = await this.requestJson<ListEnvelope<SupervisorOverrideDto>>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/supervisor-overrides`,
    );
    return unwrapList(res);
  }

  async createSupervisorOverride(
    projectId: IdParam,
    body: { user_id: IdParam; supervisor_user_id: IdParam },
  ): Promise<SupervisorOverrideDto> {
    return this.requestJson<SupervisorOverrideDto>(
      'PUT',
      `/api/v1/projects/${encId(projectId)}/supervisor-overrides`,
      { body },
    );
  }

  async updateSupervisorOverride(
    projectId: IdParam,
    userId: IdParam,
    body: { user_id?: IdParam; supervisor_user_id: IdParam },
  ): Promise<SupervisorOverrideDto> {
    return this.requestJson<SupervisorOverrideDto>(
      'PUT',
      `/api/v1/projects/${encId(projectId)}/supervisor-overrides`,
      { body: { user_id: body.user_id ?? userId, supervisor_user_id: body.supervisor_user_id } },
    );
  }

  async deleteSupervisorOverride(projectId: IdParam, userId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/projects/${encId(projectId)}/supervisor-overrides/${encId(userId)}`,
    );
  }

  async listVersions(projectId: IdParam): Promise<VersionDto[]> {
    const res = await this.requestJson<ListEnvelope<VersionDto>>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/versions`,
    );
    return unwrapList(res);
  }

  async createVersion(projectId: IdParam, body: Omit<VersionDto, 'id'>): Promise<VersionDto> {
    return this.requestJson<VersionDto>('POST', `/api/v1/projects/${encId(projectId)}/versions`, {
      body,
    });
  }

  async updateVersion(
    projectId: IdParam,
    versionId: IdParam,
    body: Partial<VersionDto>,
  ): Promise<VersionDto> {
    return this.requestJson<VersionDto>(
      'PATCH',
      `/api/v1/projects/${encId(projectId)}/versions/${encId(versionId)}`,
      { body },
    );
  }

  async deleteVersion(projectId: IdParam, versionId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/projects/${encId(projectId)}/versions/${encId(versionId)}`,
    );
  }

  async listCategories(projectId: IdParam): Promise<CategoryDto[]> {
    const res = await this.requestJson<ListEnvelope<CategoryDto>>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/categories`,
    );
    return unwrapList(res);
  }

  async createCategory(projectId: IdParam, body: Omit<CategoryDto, 'id'>): Promise<CategoryDto> {
    return this.requestJson<CategoryDto>('POST', `/api/v1/projects/${encId(projectId)}/categories`, {
      body,
    });
  }

  async updateCategory(
    projectId: IdParam,
    categoryId: IdParam,
    body: Partial<CategoryDto>,
  ): Promise<CategoryDto> {
    return this.requestJson<CategoryDto>(
      'PATCH',
      `/api/v1/projects/${encId(projectId)}/categories/${encId(categoryId)}`,
      { body },
    );
  }

  async deleteCategory(projectId: IdParam, categoryId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/projects/${encId(projectId)}/categories/${encId(categoryId)}`,
    );
  }

  // Work Packages & Queries (/api/v1/work-packages/*, /api/v1/queries/*)
  async listWorkPackages(params?: WorkPackageQueryParams): Promise<WorkPackageDto[]> {
    const res = await this.requestJson<ListEnvelope<WorkPackageDto>>(
      'GET',
      '/api/v1/work-packages',
      { query: params },
    );
    return unwrapList(res);
  }

  async listWorkPackagesRaw(params?: WorkPackageQueryParams): Promise<JsonObject> {
    return this.requestJson<JsonObject>('GET', '/api/v1/work-packages', { query: params });
  }

  async createWorkPackage(body: CreateWorkPackageRequest): Promise<WorkPackageDto> {
    return this.requestJson<WorkPackageDto>('POST', '/api/v1/work-packages', { body });
  }

  async bulkWorkPackages(body: BulkWorkPackagesRequest): Promise<JsonObject> {
    return this.requestJson<JsonObject>('POST', '/api/v1/work-packages/bulk', { body });
  }

  async getWorkPackage(id: IdParam): Promise<WorkPackageDto> {
    return this.requestJson<WorkPackageDto>('GET', `/api/v1/work-packages/${encId(id)}`);
  }

  async updateWorkPackage(
    id: IdParam,
    body: Partial<CreateWorkPackageRequest> & { lock_version?: number },
  ): Promise<WorkPackageDto> {
    return this.requestJson<WorkPackageDto>('PATCH', `/api/v1/work-packages/${encId(id)}`, { body });
  }

  async deleteWorkPackage(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/work-packages/${encId(id)}`);
  }

  async approveWorkPackage(id: IdParam, body?: { comment?: string }): Promise<JsonObject> {
    return this.requestJson<JsonObject>(
      'POST',
      `/api/v1/work-packages/${encId(id)}/approvals/approve`,
      {
        body: body ?? {},
      },
    );
  }

  async rejectWorkPackage(id: IdParam, body: { reason: string }): Promise<JsonObject> {
    return this.requestJson<JsonObject>(
      'POST',
      `/api/v1/work-packages/${encId(id)}/approvals/reject`,
      {
        body,
      },
    );
  }

  async listRelations(wpId: IdParam): Promise<WorkPackageRelationDto[]> {
    const res = await this.requestJson<ListEnvelope<WorkPackageRelationDto>>(
      'GET',
      `/api/v1/work-packages/${encId(wpId)}/relations`,
    );
    return unwrapList(res);
  }

  async createRelation(
    wpId: IdParam,
    body: { to_id: IdParam; relation_type: WpRelationType; lag?: number; description?: string },
  ): Promise<WorkPackageRelationDto> {
    return this.requestJson<WorkPackageRelationDto>(
      'POST',
      `/api/v1/work-packages/${encId(wpId)}/relations`,
      { body },
    );
  }

  async deleteRelation(wpId: IdParam, relationId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/work-packages/${encId(wpId)}/relations/${encId(relationId)}`,
    );
  }

  async listWatchers(wpId: IdParam): Promise<AdminUserDto[]> {
    const res = await this.requestJson<ListEnvelope<AdminUserDto>>(
      'GET',
      `/api/v1/work-packages/${encId(wpId)}/watchers`,
    );
    return unwrapList(res).map((w) =>
      normalizeAdminUserDto({
        ...w,
        id: (w['user_id'] as IdParam | undefined) ?? w.id,
        watcher_id: w.id,
        email: w.email ?? (w['mail'] as string) ?? '',
      }),
    );
  }

  async addWatcher(wpId: IdParam, userId: IdParam): Promise<JsonObject> {
    return this.requestJson<JsonObject>('POST', `/api/v1/work-packages/${encId(wpId)}/watchers`, {
      body: { user_id: userId },
    });
  }

  async removeWatcher(wpId: IdParam, userId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/work-packages/${encId(wpId)}/watchers/${encId(userId)}`,
    );
  }

  async listAttachments(wpId: IdParam): Promise<AttachmentDto[]> {
    const res = await this.requestJson<ListEnvelope<AttachmentDto>>(
      'GET',
      `/api/v1/work-packages/${encId(wpId)}/attachments`,
    );
    return unwrapList(res);
  }

  async uploadAttachment(
    wpId: IdParam,
    file: { filename: string; content: Buffer | Uint8Array; contentType?: string },
  ): Promise<AttachmentDto> {
    const formData = new FormData();
    formData.append(
      'file',
      new Blob([toUint8Array(file.content)], {
        type: file.contentType ?? 'application/octet-stream',
      }),
      file.filename,
    );
    return this.requestJson<AttachmentDto>(
      'POST',
      `/api/v1/work-packages/${encId(wpId)}/attachments`,
      { rawBody: formData },
    );
  }

  async deleteAttachment(wpId: IdParam, attachmentId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/work-packages/${encId(wpId)}/attachments/${encId(attachmentId)}`,
    );
  }

  async downloadAttachment(attachmentId: IdParam): Promise<BinaryResponse> {
    return this.downloadBinary(`/api/v1/attachments/${encId(attachmentId)}/download`);
  }

  async listJournals(wpId: IdParam): Promise<JournalDto[]> {
    const res = await this.requestJson<ListEnvelope<JournalDto>>(
      'GET',
      `/api/v1/work-packages/${encId(wpId)}/journals`,
    );
    return unwrapList(res).map((j) => ({
      ...j,
      changes: j.changes ?? j.details,
      details: j.details ?? j.changes,
    }));
  }

  async createJournal(
    wpId: IdParam,
    body: { notes: string; is_internal?: boolean },
  ): Promise<JournalDto> {
    const created = await this.requestJson<JournalDto>(
      'POST',
      `/api/v1/work-packages/${encId(wpId)}/journals`,
      { body },
    );
    return {
      ...created,
      changes: created.changes ?? created.details,
      details: created.details ?? created.changes,
    };
  }

  async executeCustomAction(wpId: IdParam, actionId: IdParam): Promise<JsonObject> {
    return this.requestJson<JsonObject>(
      'POST',
      `/api/v1/work-packages/${encId(wpId)}/custom-actions/${encId(actionId)}/execute`,
      { body: {} },
    );
  }

  async listQueries(query?: QueryParams): Promise<SavedQueryDto[]> {
    const res = await this.requestJson<ListEnvelope<SavedQueryDto>>('GET', '/api/v1/queries', {
      query,
    });
    return unwrapList(res).map(normalizeSavedQueryDto);
  }

  async createQuery(body: Omit<SavedQueryDto, 'id'>): Promise<SavedQueryDto> {
    const created = await this.requestJson<SavedQueryDto>('POST', '/api/v1/queries', {
      body: normalizeSavedQueryPayload(body),
    });
    return normalizeSavedQueryDto(created);
  }

  async getQuery(id: IdParam): Promise<SavedQueryDto> {
    const q = await this.requestJson<SavedQueryDto>('GET', `/api/v1/queries/${encId(id)}`);
    return normalizeSavedQueryDto(q);
  }

  async updateQuery(id: IdParam, body: Partial<SavedQueryDto>): Promise<SavedQueryDto> {
    const updated = await this.requestJson<SavedQueryDto>('PATCH', `/api/v1/queries/${encId(id)}`, {
      body: normalizeSavedQueryPayload(body),
    });
    return normalizeSavedQueryDto(updated);
  }

  async deleteQuery(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/queries/${encId(id)}`);
  }

  // Notifications, Approvals & Dashboards
  async listNotifications(query?: QueryParams): Promise<NotificationDto[]> {
    const res = await this.requestJson<ListEnvelope<NotificationDto>>(
      'GET',
      '/api/v1/notifications',
      { query },
    );
    return unwrapList(res).map((n) => {
      const isRead = n.read ?? n.read_ian ?? Boolean(n.read_at);
      return {
        ...n,
        read: isRead,
        read_ian: n.read_ian ?? isRead,
      };
    });
  }

  async markNotificationRead(id: IdParam): Promise<JsonObject> {
    return this.requestJson<JsonObject>('POST', `/api/v1/notifications/${encId(id)}/read`, {
      body: {},
    });
  }

  async listPendingApprovals(): Promise<PendingApprovalDto[]> {
    const res = await this.requestJson<ListEnvelope<PendingApprovalDto>>(
      'GET',
      '/api/v1/approvals/pending',
    );
    return unwrapList(res).map((p) => ({
      ...p,
      id: p.id ?? (p.request_id as IdParam),
      request_id: p.request_id ?? p.id,
      current_step: p.current_step ?? p.current_step_order,
      current_step_order: p.current_step_order ?? p.current_step,
      delegated_from_user_id: p.delegated_from_user_id ?? p.delegated_for_user_id ?? null,
      delegated_for_user_id: p.delegated_for_user_id ?? p.delegated_from_user_id ?? null,
    }));
  }

  async getMyPageDashboard(): Promise<DashboardDto> {
    return this.requestJson<DashboardDto>('GET', '/api/v1/dashboards/my-page');
  }

  async updateMyPageDashboard(body: DashboardDto): Promise<DashboardDto> {
    return this.requestJson<DashboardDto>('PUT', '/api/v1/dashboards/my-page', { body });
  }

  async getProjectOverview(projectId: IdParam): Promise<DashboardDto> {
    return this.requestJson<DashboardDto>('GET', `/api/v1/projects/${encId(projectId)}/overview`);
  }

  async updateProjectOverview(projectId: IdParam, body: DashboardDto): Promise<DashboardDto> {
    return this.requestJson<DashboardDto>('PUT', `/api/v1/projects/${encId(projectId)}/overview`, {
      body,
    });
  }

  // R4: Boards, Sprints/Backlogs, Wiki, Time & Costs, Exports
  async listBoards(projectId: IdParam): Promise<BoardDto[]> {
    const res = await this.requestJson<ListEnvelope<BoardDto>>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/boards`,
    );
    return unwrapList(res);
  }

  async createBoard(projectId: IdParam, body: Omit<BoardDto, 'id'>): Promise<BoardDto> {
    return this.requestJson<BoardDto>('POST', `/api/v1/projects/${encId(projectId)}/boards`, {
      body,
    });
  }

  async getBoard(boardId: IdParam): Promise<BoardDto> {
    return this.requestJson<BoardDto>('GET', `/api/v1/boards/${encId(boardId)}`);
  }

  async updateBoard(boardId: IdParam, body: Partial<BoardDto>): Promise<BoardDto> {
    return this.requestJson<BoardDto>('PATCH', `/api/v1/boards/${encId(boardId)}`, { body });
  }

  async deleteBoard(boardId: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/boards/${encId(boardId)}`);
  }

  async moveBoardCard(
    boardId: IdParam,
    body: {
      work_package_id: IdParam;
      target_column_id: IdParam;
      target_position?: number;
      lock_version?: number;
      initiate_approval?: boolean;
    },
  ): Promise<JsonObject> {
    const targetColNum =
      typeof body.target_column_id === 'string' && /^\d+$/.test(body.target_column_id)
        ? Number(body.target_column_id)
        : body.target_column_id;
    const payload: JsonObject = {
      work_package_id: body.work_package_id,
      target_column_id: targetColNum,
      ...(body.target_position !== undefined ? { target_position: body.target_position } : {}),
      ...(body.lock_version !== undefined ? { lock_version: body.lock_version } : {}),
      ...(body.initiate_approval !== undefined ? { initiate_approval: body.initiate_approval } : {}),
    };
    return this.requestJson<JsonObject>('POST', `/api/v1/boards/${encId(boardId)}/cards/move`, {
      body: payload,
    });
  }

  async listSprints(projectId: IdParam): Promise<SprintDto[]> {
    const res = await this.requestJson<ListEnvelope<SprintDto>>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/sprints`,
    );
    return unwrapList(res);
  }

  async createSprint(projectId: IdParam, body: Omit<SprintDto, 'id'>): Promise<SprintDto> {
    return this.requestJson<SprintDto>('POST', `/api/v1/projects/${encId(projectId)}/sprints`, {
      body,
    });
  }

  async updateSprint(sprintId: IdParam, body: Partial<SprintDto>): Promise<SprintDto> {
    return this.requestJson<SprintDto>('PATCH', `/api/v1/sprints/${encId(sprintId)}`, { body });
  }

  async deleteSprint(sprintId: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/sprints/${encId(sprintId)}`);
  }

  async startSprint(sprintId: IdParam): Promise<SprintDto> {
    return this.requestJson<SprintDto>('POST', `/api/v1/sprints/${encId(sprintId)}/start`, {
      body: {},
    });
  }

  async completeSprint(
    sprintId: IdParam,
    body?: { move_incomplete_to_sprint_id?: IdParam | null },
  ): Promise<JsonObject> {
    return this.requestJson<JsonObject>('POST', `/api/v1/sprints/${encId(sprintId)}/complete`, {
      body: body ?? {},
    });
  }

  async getSprintBurndown(sprintId: IdParam): Promise<JsonObject> {
    return this.requestJson<JsonObject>('GET', `/api/v1/sprints/${encId(sprintId)}/burndown`);
  }

  async getBacklogOverview(projectId: IdParam): Promise<BacklogOverviewResponse> {
    return this.requestJson<BacklogOverviewResponse>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/backlog`,
    );
  }

  async getBacklog(projectId: IdParam): Promise<WorkPackageDto[]> {
    const res = await this.requestJson<BacklogOverviewResponse | ListEnvelope<WorkPackageDto>>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/backlog`,
    );
    if (!Array.isArray(res) && res && typeof res === 'object' && 'backlog_items' in res) {
      return Array.isArray(res.backlog_items) ? res.backlog_items : [];
    }
    return unwrapList(res as ListEnvelope<WorkPackageDto>);
  }

  async updateBacklogOrder(
    projectId: IdParam,
    body:
      | IdParam[]
      | {
          work_package_id?: IdParam;
          ordered_ids?: IdParam[];
          work_package_ids?: IdParam[];
          sprint_id?: IdParam | null;
          backlog_bucket_id?: IdParam | null;
          position?: number;
          story_points?: number | null;
          lock_version?: number;
        }
      | JsonObject,
  ): Promise<JsonObject> {
    let payload: JsonObject;
    if (Array.isArray(body)) {
      payload = { work_package_id: body[0], ordered_ids: body };
    } else if ('work_package_ids' in body && Array.isArray(body.work_package_ids)) {
      const ids = body.work_package_ids as IdParam[];
      payload = {
        work_package_id: (body['work_package_id'] as IdParam | undefined) ?? ids[0],
        ordered_ids: ids,
      };
    } else {
      payload = body as JsonObject;
    }
    return this.requestJson<JsonObject>('PUT', `/api/v1/projects/${encId(projectId)}/backlog`, {
      body: payload,
    });
  }

  async listWikiPages(projectId: IdParam): Promise<WikiPageDto[]> {
    const res = await this.requestJson<ListEnvelope<WikiPageDto>>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/wiki/pages`,
    );
    return unwrapList(res);
  }

  async createWikiPage(projectId: IdParam, body: Omit<WikiPageDto, 'id'>): Promise<WikiPageDto> {
    return this.requestJson<WikiPageDto>(
      'POST',
      `/api/v1/projects/${encId(projectId)}/wiki/pages`,
      {
        body,
      },
    );
  }

  async getWikiPage(projectId: IdParam, slugOrId: IdParam): Promise<WikiPageDto> {
    return this.requestJson<WikiPageDto>(
      'GET',
      `/api/v1/projects/${encId(projectId)}/wiki/pages/${encId(slugOrId)}`,
    );
  }

  async updateWikiPage(pageId: IdParam, body: Partial<WikiPageDto>): Promise<WikiPageDto> {
    return this.requestJson<WikiPageDto>('PATCH', `/api/v1/wiki-pages/${encId(pageId)}`, { body });
  }

  async deleteWikiPage(pageId: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/wiki-pages/${encId(pageId)}`);
  }

  async listWikiRevisions(pageId: IdParam): Promise<JsonObject[]> {
    const res = await this.requestJson<ListEnvelope<JsonObject>>(
      'GET',
      `/api/v1/wiki-pages/${encId(pageId)}/revisions`,
    );
    return unwrapList(res);
  }

  async diffWikiRevisions(
    pageId: IdParam,
    params: { from: IdParam; to: IdParam },
  ): Promise<JsonObject> {
    return this.requestJson<JsonObject>('GET', `/api/v1/wiki-pages/${encId(pageId)}/diff`, {
      query: params,
    });
  }

  async listWikiAttachments(pageId: IdParam): Promise<AttachmentDto[]> {
    const res = await this.requestJson<ListEnvelope<AttachmentDto>>(
      'GET',
      `/api/v1/wiki-pages/${encId(pageId)}/attachments`,
    );
    return unwrapList(res);
  }

  async uploadWikiAttachment(
    pageId: IdParam,
    file: { filename: string; content: Buffer | Uint8Array; contentType?: string },
  ): Promise<AttachmentDto> {
    const formData = new FormData();
    formData.append(
      'file',
      new Blob([toUint8Array(file.content)], {
        type: file.contentType ?? 'application/octet-stream',
      }),
      file.filename,
    );
    return this.requestJson<AttachmentDto>(
      'POST',
      `/api/v1/wiki-pages/${encId(pageId)}/attachments`,
      {
        rawBody: formData,
      },
    );
  }

  async listTimeEntries(query?: QueryParams): Promise<TimeEntryDto[]> {
    const res = await this.requestJson<ListEnvelope<TimeEntryDto>>('GET', '/api/v1/time-entries', {
      query,
    });
    return unwrapList(res);
  }

  async createTimeEntry(body: Omit<TimeEntryDto, 'id'>): Promise<TimeEntryDto> {
    return this.requestJson<TimeEntryDto>('POST', '/api/v1/time-entries', { body });
  }

  async updateTimeEntry(id: IdParam, body: Partial<TimeEntryDto>): Promise<TimeEntryDto> {
    return this.requestJson<TimeEntryDto>('PATCH', `/api/v1/time-entries/${encId(id)}`, { body });
  }

  async stopTimeEntryTimer(
    id: IdParam,
    body?: { hours?: number; comments?: string },
  ): Promise<TimeEntryDto> {
    return this.requestJson<TimeEntryDto>('POST', `/api/v1/time-entries/${encId(id)}/stop`, {
      body: body ?? {},
    });
  }

  async deleteTimeEntry(id: IdParam): Promise<void> {
    await this.requestJson<void>('DELETE', `/api/v1/time-entries/${encId(id)}`);
  }

  async listCostTypes(): Promise<JsonObject[]> {
    const res = await this.requestJson<ListEnvelope<JsonObject>>('GET', '/api/v1/cost-types');
    return unwrapList(res);
  }

  async createCostType(body: {
    name: string;
    unit: string;
    unit_plural: string;
    is_default?: boolean;
    rate?: number;
    valid_from?: string;
    currency?: string;
  }): Promise<JsonObject> {
    return this.requestJson<JsonObject>('POST', '/api/v1/cost-types', { body });
  }

  async createCostRate(
    costTypeId: IdParam,
    body: { rate: number; valid_from: string; currency?: string },
  ): Promise<JsonObject> {
    return this.requestJson<JsonObject>('POST', `/api/v1/cost-types/${encId(costTypeId)}/rates`, {
      body,
    });
  }

  async deleteCostRate(costTypeId: IdParam, rateId: IdParam): Promise<void> {
    await this.requestJson<void>(
      'DELETE',
      `/api/v1/cost-types/${encId(costTypeId)}/rates/${encId(rateId)}`,
    );
  }

  async listCostEntries(query?: QueryParams): Promise<CostEntryDto[]> {
    const res = await this.requestJson<ListEnvelope<CostEntryDto>>('GET', '/api/v1/cost-entries', {
      query,
    });
    return unwrapList(res);
  }

  async createCostEntry(body: Omit<CostEntryDto, 'id'>): Promise<CostEntryDto> {
    return this.requestJson<CostEntryDto>('POST', '/api/v1/cost-entries', { body });
  }

  async listHourlyRates(query?: QueryParams): Promise<JsonObject[]> {
    const res = await this.requestJson<ListEnvelope<JsonObject>>('GET', '/api/v1/hourly-rates', {
      query,
    });
    return unwrapList(res);
  }

  async createHourlyRate(body: {
    user_id?: IdParam;
    project_id?: IdParam;
    rate: number;
    valid_from: string;
    currency?: string;
  }): Promise<JsonObject> {
    return this.requestJson<JsonObject>('POST', '/api/v1/hourly-rates', { body });
  }

  async updateHourlyRate(id: IdParam, body: JsonObject): Promise<JsonObject> {
    return this.requestJson<JsonObject>('PATCH', `/api/v1/hourly-rates/${encId(id)}`, { body });
  }

  async getTimeCostsReport(query?: QueryParams): Promise<JsonObject> {
    return this.requestJson<JsonObject>('GET', '/api/v1/reports/time-costs', { query });
  }

  async exportWorkPackages(params: { format: 'csv' | 'xlsx' } & QueryParams): Promise<BinaryResponse> {
    return this.downloadBinary('/api/v1/exports/work-packages', params);
  }

  async exportTimeCosts(params: { format: 'csv' | 'xlsx' } & QueryParams): Promise<BinaryResponse> {
    return this.downloadBinary('/api/v1/exports/time-costs', params);
  }

  async exportGanttPdf(
    params?: { format?: 'pdf'; mode?: 'day' | 'week' | 'month' | 'quarter' } & QueryParams,
  ): Promise<BinaryResponse> {
    return this.downloadBinary('/api/v1/exports/gantt', {
      format: 'pdf',
      ...(params ?? {}),
    });
  }
}
