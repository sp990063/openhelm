import { computed, inject, Injectable, signal } from '@angular/core';
import { catchError, firstValueFrom, of } from 'rxjs';
import {
  CustomFieldDto,
  PriorityDto,
  RoleDto,
  WorkflowApprovalGateDto,
  WorkflowDto,
  WpStatusDto,
  WpTypeDto,
} from '../models/admin.models';
import {
  GroupSummaryDto,
  PagedGroupSummariesDto,
  PagedUserSummariesDto,
  UserSummaryDto,
} from '../models/project.models';
import { ApiClientService } from './api-client.service';

@Injectable({ providedIn: 'root' })
export class MetadataService {
  private readonly api = inject(ApiClientService);

  readonly types = signal<WpTypeDto[]>([]);
  readonly statuses = signal<WpStatusDto[]>([]);
  readonly priorities = signal<PriorityDto[]>([]);
  readonly customFields = signal<CustomFieldDto[]>([]);
  readonly roles = signal<RoleDto[]>([]);
  readonly workflows = signal<WorkflowDto[]>([]);
  readonly approvalGates = signal<WorkflowApprovalGateDto[]>([]);
  readonly users = signal<UserSummaryDto[]>([]);
  readonly groups = signal<GroupSummaryDto[]>([]);
  readonly loaded = signal(false);
  readonly loading = signal(false);

  readonly activeUsers = computed(() => this.users().filter((u) => u.status === 'active'));
  readonly wpCustomFields = computed(() =>
    this.customFields()
      .filter((cf) => cf.customized_type === 'WorkPackage')
      .sort((a, b) => a.position - b.position || a.id - b.id),
  );

  private inflight: Promise<void> | null = null;

  async ensureLoaded(force = false): Promise<void> {
    if (this.loaded() && !force) {
      return;
    }
    if (this.inflight && !force) {
      return this.inflight;
    }
    this.loading.set(true);
    this.inflight = (async () => {
      try {
        const [types, statuses, priorities, customFields, roles, workflows, gates, usersRes, groupsRes] =
          await Promise.all([
            firstValueFrom(this.api.get<WpTypeDto[]>('/types').pipe(catchError(() => of([])))),
            firstValueFrom(this.api.get<WpStatusDto[]>('/statuses').pipe(catchError(() => of([])))),
            firstValueFrom(this.api.get<PriorityDto[]>('/priorities').pipe(catchError(() => of([])))),
            firstValueFrom(this.api.get<CustomFieldDto[]>('/custom-fields').pipe(catchError(() => of([])))),
            firstValueFrom(this.api.get<RoleDto[]>('/roles').pipe(catchError(() => of([])))),
            firstValueFrom(this.api.get<WorkflowDto[]>('/workflows').pipe(catchError(() => of([])))),
            firstValueFrom(
              this.api.get<WorkflowApprovalGateDto[]>('/workflow-approval-gates').pipe(catchError(() => of([]))),
            ),
            firstValueFrom(
              this.api
                .get<PagedUserSummariesDto>('/users', { page_size: 200 })
                .pipe(catchError(() => of<PagedUserSummariesDto>({ items: [], total: 0, page: 1, page_size: 200 }))),
            ),
            firstValueFrom(
              this.api
                .get<PagedGroupSummariesDto>('/groups', { page_size: 200 })
                .pipe(catchError(() => of<PagedGroupSummariesDto>({ items: [], total: 0, page: 1, page_size: 200 }))),
            ),
          ]);
        this.types.set(types);
        this.statuses.set(statuses);
        this.priorities.set(priorities);
        this.customFields.set(customFields);
        this.roles.set(roles);
        this.workflows.set(workflows);
        this.approvalGates.set(gates);
        this.users.set(usersRes.items);
        this.groups.set(groupsRes.items);
        this.loaded.set(true);
      } finally {
        this.loading.set(false);
        this.inflight = null;
      }
    })();
    return this.inflight;
  }

  userDisplayName(u: UserSummaryDto): string {
    const full = `${u.firstname} ${u.lastname}`.trim();
    return full ? `${full} (${u.login})` : u.login;
  }

  findStatus(id: number | null | undefined): WpStatusDto | undefined {
    return id ? this.statuses().find((s) => s.id === id) : undefined;
  }

  findType(id: number | null | undefined): WpTypeDto | undefined {
    return id ? this.types().find((t) => t.id === id) : undefined;
  }

  findPriority(id: number | null | undefined): PriorityDto | undefined {
    return id ? this.priorities().find((p) => p.id === id) : undefined;
  }

  findUser(id: number | null | undefined): UserSummaryDto | undefined {
    return id ? this.users().find((u) => u.id === id) : undefined;
  }

  customFieldsFor(projectId: number | null | undefined, typeId: number | null | undefined): CustomFieldDto[] {
    return this.wpCustomFields().filter((cf) => {
      if (!cf.is_for_all && projectId != null && !cf.project_ids.includes(projectId)) {
        return false;
      }
      if (cf.type_ids.length > 0 && typeId != null && !cf.type_ids.includes(typeId)) {
        return false;
      }
      return true;
    });
  }

  clear(): void {
    this.types.set([]);
    this.statuses.set([]);
    this.priorities.set([]);
    this.customFields.set([]);
    this.roles.set([]);
    this.workflows.set([]);
    this.approvalGates.set([]);
    this.users.set([]);
    this.groups.set([]);
    this.loaded.set(false);
  }
}
