import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { DrawerModule } from '@openng/optimus-ui/drawer';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TableModule } from '@openng/optimus-ui/table';
import { TabsModule } from '@openng/optimus-ui/tabs';
import { TagModule } from '@openng/optimus-ui/tag';
import { firstValueFrom } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import {
  AdminUserDto,
  ApprovalStepInput,
  ApproverType,
  RoleDto,
  WorkflowApprovalGateDto,
  WorkflowTransitionInput,
  WpStatusDto,
  WpTypeDto,
} from '../../../core/models/admin.models';
import { AdminApiService } from '../services/admin-api.service';

interface MatrixCell {
  allowed: boolean;
  assignee_only: boolean;
  author_only: boolean;
}

@Component({
  selector: 'oh-admin-workflows',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    ButtonModule,
    CheckboxModule,
    DrawerModule,
    InputTextModule,
    SelectModule,
    TableModule,
    TabsModule,
    TagModule,
  ],
  templateUrl: './admin-workflows.component.html',
})
export class AdminWorkflowsComponent implements OnInit {
  private readonly adminApi = inject(AdminApiService);
  private readonly messages = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly activeTab = signal<string>('matrix');
  readonly types = signal<WpTypeDto[]>([]);
  readonly statuses = signal<WpStatusDto[]>([]);
  readonly roles = signal<RoleDto[]>([]);
  readonly users = signal<AdminUserDto[]>([]);

  readonly selectedTypeId = signal<number | null>(null);
  readonly selectedRoleId = signal<number | null>(null);
  readonly matrix = signal<Record<string, MatrixCell>>({});
  readonly savingMatrix = signal(false);

  readonly gates = signal<WorkflowApprovalGateDto[]>([]);
  readonly gateDrawerOpen = signal(false);
  readonly editingGateId = signal<number | null>(null);
  readonly gateTypeId = signal<number | null>(null);
  readonly gateFromStatusId = signal<number | null>(null);
  readonly gateToStatusId = signal<number | null>(null);
  readonly gateRejectStatusId = signal<number | null>(null);
  readonly gateName = signal('');
  readonly gateEnabled = signal(true);
  readonly gateRequireComment = signal(false);
  readonly gateSteps = signal<ApprovalStepInput[]>([]);

  readonly approverTypes: { value: ApproverType; labelKey: string }[] = [
    { value: 'submitter_supervisor', labelKey: 'ADMIN.GATE_TYPE_SUBMITTER_SUP' },
    { value: 'assignee_supervisor', labelKey: 'ADMIN.GATE_TYPE_ASSIGNEE_SUP' },
    { value: 'project_supervisor', labelKey: 'ADMIN.GATE_TYPE_PROJECT_SUP' },
    { value: 'project_role', labelKey: 'ADMIN.GATE_TYPE_PROJECT_ROLE' },
    { value: 'specific_user', labelKey: 'ADMIN.GATE_TYPE_SPECIFIC_USER' },
  ];

  readonly rejectStatusOptions = computed(() => {
    const toId = this.gateToStatusId();
    return this.statuses().filter((s) => s.id !== toId);
  });

  ngOnInit(): void {
    void this.loadMetadata();
  }

  private async loadMetadata(): Promise<void> {
    const [tp, st, rl, us] = await Promise.all([
      firstValueFrom(this.adminApi.listTypes()),
      firstValueFrom(this.adminApi.listStatuses()),
      firstValueFrom(this.adminApi.listRoles()),
      firstValueFrom(this.adminApi.listUsers({ status: 'active', page_size: 200 })),
    ]);
    this.types.set([...tp].sort((a, b) => a.position - b.position));
    this.statuses.set([...st].sort((a, b) => a.position - b.position));
    this.roles.set([...rl].sort((a, b) => a.position - b.position));
    this.users.set(us.items);

    if (this.types().length > 0) this.selectedTypeId.set(this.types()[0].id);
    if (this.roles().length > 0) this.selectedRoleId.set(this.roles()[0].id);

    await Promise.all([this.loadMatrix(), this.loadGates()]);
  }

  private cellKey(oldId: number, newId: number): string {
    return `${oldId}:${newId}`;
  }

  getCell(oldId: number, newId: number): MatrixCell {
    return this.matrix()[this.cellKey(oldId, newId)] ?? { allowed: false, assignee_only: false, author_only: false };
  }

  toggleCell(oldId: number, newId: number, allowed: boolean): void {
    const k = this.cellKey(oldId, newId);
    const prev = this.getCell(oldId, newId);
    this.matrix.update((m) => ({
      ...m,
      [k]: allowed
        ? { ...prev, allowed: true }
        : { allowed: false, assignee_only: false, author_only: false },
    }));
  }

  toggleCellConstraint(
    oldId: number,
    newId: number,
    field: 'assignee_only' | 'author_only',
    value: boolean,
  ): void {
    const k = this.cellKey(oldId, newId);
    const prev = this.getCell(oldId, newId);
    this.matrix.update((m) => ({
      ...m,
      [k]: { ...prev, allowed: true, [field]: value },
    }));
  }

  async loadMatrix(): Promise<void> {
    const typeId = this.selectedTypeId();
    const roleId = this.selectedRoleId();
    if (!typeId || !roleId) {
      return;
    }
    const rows = await firstValueFrom(this.adminApi.listWorkflows(typeId, roleId));
    const map: Record<string, MatrixCell> = {};
    for (const w of rows) {
      map[this.cellKey(w.old_status_id, w.new_status_id)] = {
        allowed: true,
        assignee_only: w.assignee,
        author_only: w.author,
      };
    }
    this.matrix.set(map);
  }

  async saveMatrix(): Promise<void> {
    const typeId = this.selectedTypeId();
    const roleId = this.selectedRoleId();
    if (!typeId || !roleId) {
      return;
    }
    const transitions: WorkflowTransitionInput[] = [];
    for (const [k, cell] of Object.entries(this.matrix())) {
      if (cell.allowed) {
        const [oldStr, newStr] = k.split(':');
        transitions.push({
          old_status_id: Number(oldStr),
          new_status_id: Number(newStr),
          assignee_only: cell.assignee_only,
          author_only: cell.author_only,
        });
      }
    }
    this.savingMatrix.set(true);
    try {
      await firstValueFrom(this.adminApi.replaceWorkflowMatrix(typeId, roleId, transitions));
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    } finally {
      this.savingMatrix.set(false);
    }
  }

  async loadGates(): Promise<void> {
    const list = await firstValueFrom(this.adminApi.listApprovalGates(this.selectedTypeId() ?? undefined));
    this.gates.set(list);
  }

  statusName(id: number): string {
    return this.statuses().find((s) => s.id === id)?.name ?? `#${id}`;
  }

  typeName(id: number): string {
    return this.types().find((t) => t.id === id)?.name ?? `#${id}`;
  }

  openCreateGate(): void {
    const sts = this.statuses();
    this.editingGateId.set(null);
    this.gateTypeId.set(this.selectedTypeId() ?? this.types()[0]?.id ?? null);
    this.gateFromStatusId.set(sts[0]?.id ?? null);
    this.gateToStatusId.set(sts[1]?.id ?? null);
    this.gateRejectStatusId.set(sts[0]?.id ?? null);
    this.gateName.set('');
    this.gateEnabled.set(true);
    this.gateRequireComment.set(false);
    this.gateSteps.set([{ step_order: 1, approver_type: 'submitter_supervisor' }]);
    this.gateDrawerOpen.set(true);
  }

  openEditGate(g: WorkflowApprovalGateDto): void {
    this.editingGateId.set(g.id);
    this.gateTypeId.set(g.type_id);
    this.gateFromStatusId.set(g.from_status_id);
    this.gateToStatusId.set(g.to_status_id);
    this.gateRejectStatusId.set(g.reject_to_status_id);
    this.gateName.set(g.name);
    this.gateEnabled.set(g.enabled);
    this.gateRequireComment.set(g.require_comment_on_approve);
    this.gateSteps.set(
      g.steps.map((s) => ({
        step_order: s.step_order,
        approver_type: s.approver_type,
        role_id: s.role_id,
        specific_user_id: s.specific_user_id,
        name: s.name,
      })),
    );
    this.gateDrawerOpen.set(true);
  }

  addGateStep(): void {
    this.gateSteps.update((list) => [
      ...list,
      { step_order: list.length + 1, approver_type: 'submitter_supervisor' },
    ]);
  }

  removeGateStep(idx: number): void {
    this.gateSteps.update((list) =>
      list.filter((_, i) => i !== idx).map((s, i) => ({ ...s, step_order: i + 1 })),
    );
  }

  updateStepType(idx: number, approverType: ApproverType): void {
    this.gateSteps.update((list) =>
      list.map((s, i) =>
        i === idx
          ? {
              ...s,
              approver_type: approverType,
              role_id: approverType === 'project_role' ? s.role_id ?? null : null,
              specific_user_id: approverType === 'specific_user' ? s.specific_user_id ?? null : null,
            }
          : s,
      ),
    );
  }

  updateStepField(idx: number, field: 'role_id' | 'specific_user_id' | 'name', val: unknown): void {
    this.gateSteps.update((list) =>
      list.map((s, i) => (i === idx ? { ...s, [field]: val } : s)),
    );
  }

  async saveGate(): Promise<void> {
    const steps: ApprovalStepInput[] = this.gateSteps().map((s, idx) => ({
      step_order: idx + 1,
      approver_type: s.approver_type,
      role_id: s.approver_type === 'project_role' ? s.role_id ?? null : null,
      specific_user_id: s.approver_type === 'specific_user' ? s.specific_user_id ?? null : null,
      name: s.name?.trim() || null,
    }));

    const id = this.editingGateId();
    try {
      if (id === null) {
        await firstValueFrom(
          this.adminApi.createApprovalGate({
            type_id: this.gateTypeId()!,
            from_status_id: this.gateFromStatusId()!,
            to_status_id: this.gateToStatusId()!,
            reject_to_status_id: this.gateRejectStatusId()!,
            name: this.gateName().trim() || undefined,
            enabled: this.gateEnabled(),
            require_comment_on_approve: this.gateRequireComment(),
            steps,
          }),
        );
      } else {
        await firstValueFrom(
          this.adminApi.updateApprovalGate(id, {
            reject_to_status_id: this.gateRejectStatusId()!,
            name: this.gateName().trim() || undefined,
            enabled: this.gateEnabled(),
            require_comment_on_approve: this.gateRequireComment(),
            steps,
          }),
        );
      }
      this.gateDrawerOpen.set(false);
      await this.loadGates();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.SAVED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }

  async deleteGate(id: number): Promise<void> {
    try {
      await firstValueFrom(this.adminApi.deleteApprovalGate(id));
      await this.loadGates();
      this.messages.add({ severity: 'success', summary: this.transloco.translate('COMMON.DELETED_SUCCESS') });
    } catch (err) {
      this.messages.add({ severity: 'error', summary: 'Error', detail: extractApiErrorMessage(err) });
    }
  }
}
