import { inject, Injectable } from '@angular/core';
import { Observable } from 'rxjs';
import {
  AdminUserDto,
  ApprovalDelegationDto,
  AuthProviderDto,
  BatchOrgMembershipResultDto,
  CreateAdminUserRequest,
  CreateApprovalDelegationRequest,
  CreateAuthProviderRequest,
  CreateApprovalGateRequest,
  CreateCustomActionRequest,
  CreateCustomFieldRequest,
  CreateGroupRequest,
  CreatePriorityRequest,
  CreateRoleRequest,
  CreateScimClientRequest,
  CreateScimClientResponse,
  CreateWpStatusRequest,
  CreateWpTypeRequest,
  CustomActionDto,
  CustomFieldDto,
  GroupDto,
  GroupMemberDto,
  OrgMembershipDto,
  OrgMembershipItemRequest,
  PriorityDto,
  RoleDto,
  ScimClientDto,
  UpdateAdminUserRequest,
  UpdateApprovalGateRequest,
  UpdateAuthProviderRequest,
  UpdateCustomActionRequest,
  UpdateCustomFieldRequest,
  UpdateGroupRequest,
  UpdatePriorityRequest,
  UpdateRoleRequest,
  UpdateScimClientRequest,
  UpdateWpStatusRequest,
  UpdateWpTypeRequest,
  WorkflowApprovalGateDto,
  WorkflowDto,
  WorkflowTransitionInput,
  WpStatusDto,
  WpTypeDto,
} from '../../../core/models/admin.models';
import { PagedResult } from '../../../core/models/api.models';
import { ProjectDto } from '../../../core/models/shell.models';
import {
  CreateNonWorkingDayRequest,
  NonWorkingDayDto,
  NonWorkingDayMutationResponse,
  UpdateWorkingDaysResponse,
  WorkingDaysConfigDto,
} from '../../../core/models/working-days.models';
import { ApiClientService } from '../../../core/services/api-client.service';

@Injectable({ providedIn: 'root' })
export class AdminApiService {
  private readonly api = inject(ApiClientService);

  // Users
  listUsers(params?: { q?: string; status?: string; page?: number; page_size?: number }): Observable<PagedResult<AdminUserDto>> {
    return this.api.get('/admin/users', params);
  }
  createUser(body: CreateAdminUserRequest): Observable<AdminUserDto> {
    return this.api.post('/admin/users', body);
  }
  updateUser(id: number, body: UpdateAdminUserRequest): Observable<AdminUserDto> {
    return this.api.patch(`/admin/users/${id}`, body);
  }
  deleteUser(id: number): Observable<void> {
    return this.api.delete(`/admin/users/${id}`);
  }

  // Groups
  listGroups(params?: { q?: string; page?: number; page_size?: number }): Observable<PagedResult<GroupDto>> {
    return this.api.get('/admin/groups', params);
  }
  createGroup(body: CreateGroupRequest): Observable<GroupDto> {
    return this.api.post('/admin/groups', body);
  }
  updateGroup(id: number, body: UpdateGroupRequest): Observable<GroupDto> {
    return this.api.patch(`/admin/groups/${id}`, body);
  }
  deleteGroup(id: number): Observable<void> {
    return this.api.delete(`/admin/groups/${id}`);
  }
  listGroupMembers(groupId: number): Observable<GroupMemberDto[]> {
    return this.api.get(`/admin/groups/${groupId}/members`);
  }
  addGroupMembers(groupId: number, userIds: number[]): Observable<GroupMemberDto[]> {
    return this.api.post(`/admin/groups/${groupId}/members`, { user_ids: userIds });
  }
  removeGroupMember(groupId: number, userId: number): Observable<void> {
    return this.api.delete(`/admin/groups/${groupId}/members/${userId}`);
  }

  // Org Memberships & CSV Import
  listOrgMemberships(params?: { department?: string; q?: string; page?: number; page_size?: number }): Observable<PagedResult<OrgMembershipDto>> {
    return this.api.get('/admin/org-memberships', params);
  }
  upsertOrgMemberships(items: OrgMembershipItemRequest[]): Observable<BatchOrgMembershipResultDto> {
    return this.api.put('/admin/org-memberships', { items });
  }
  importOrgCsvFile(file: File): Observable<BatchOrgMembershipResultDto> {
    const fd = new FormData();
    fd.append('file', file);
    return this.api.postFormData('/admin/org-memberships/import-csv', fd);
  }
  importOrgCsvText(csvText: string): Observable<BatchOrgMembershipResultDto> {
    return this.api.postText('/admin/org-memberships/import-csv', csvText, 'text/csv');
  }

  // Approval Delegations
  listDelegations(params?: { delegator_id?: number; active_only?: boolean }): Observable<ApprovalDelegationDto[]> {
    return this.api.get('/admin/approval-delegations', params);
  }
  createDelegation(body: CreateApprovalDelegationRequest): Observable<ApprovalDelegationDto> {
    return this.api.post('/admin/approval-delegations', body);
  }
  deleteDelegation(id: number): Observable<void> {
    return this.api.delete(`/admin/approval-delegations/${id}`);
  }

  // Roles
  listRoles(): Observable<RoleDto[]> {
    return this.api.get('/admin/roles');
  }
  createRole(body: CreateRoleRequest): Observable<RoleDto> {
    return this.api.post('/admin/roles', body);
  }
  updateRole(id: number, body: UpdateRoleRequest): Observable<RoleDto> {
    return this.api.patch(`/admin/roles/${id}`, body);
  }
  deleteRole(id: number): Observable<void> {
    return this.api.delete(`/admin/roles/${id}`);
  }

  // Types
  listTypes(): Observable<WpTypeDto[]> {
    return this.api.get('/admin/types');
  }
  createType(body: CreateWpTypeRequest): Observable<WpTypeDto> {
    return this.api.post('/admin/types', body);
  }
  updateType(id: number, body: UpdateWpTypeRequest): Observable<WpTypeDto> {
    return this.api.patch(`/admin/types/${id}`, body);
  }
  deleteType(id: number): Observable<void> {
    return this.api.delete(`/admin/types/${id}`);
  }

  // Statuses
  listStatuses(): Observable<WpStatusDto[]> {
    return this.api.get('/admin/statuses');
  }
  createStatus(body: CreateWpStatusRequest): Observable<WpStatusDto> {
    return this.api.post('/admin/statuses', body);
  }
  updateStatus(id: number, body: UpdateWpStatusRequest): Observable<WpStatusDto> {
    return this.api.patch(`/admin/statuses/${id}`, body);
  }
  deleteStatus(id: number): Observable<void> {
    return this.api.delete(`/admin/statuses/${id}`);
  }

  // Priorities
  listPriorities(): Observable<PriorityDto[]> {
    return this.api.get('/admin/priorities');
  }
  createPriority(body: CreatePriorityRequest): Observable<PriorityDto> {
    return this.api.post('/admin/priorities', body);
  }
  updatePriority(id: number, body: UpdatePriorityRequest): Observable<PriorityDto> {
    return this.api.patch(`/admin/priorities/${id}`, body);
  }
  deletePriority(id: number): Observable<void> {
    return this.api.delete(`/admin/priorities/${id}`);
  }

  // Custom Fields
  listCustomFields(): Observable<CustomFieldDto[]> {
    return this.api.get('/admin/custom-fields');
  }
  createCustomField(body: CreateCustomFieldRequest): Observable<CustomFieldDto> {
    return this.api.post('/admin/custom-fields', body);
  }
  updateCustomField(id: number, body: UpdateCustomFieldRequest): Observable<CustomFieldDto> {
    return this.api.patch(`/admin/custom-fields/${id}`, body);
  }
  deleteCustomField(id: number): Observable<void> {
    return this.api.delete(`/admin/custom-fields/${id}`);
  }

  // Workflows & Approval Gates
  listWorkflows(typeId?: number, roleId?: number): Observable<WorkflowDto[]> {
    return this.api.get('/admin/workflows', { type_id: typeId, role_id: roleId });
  }
  replaceWorkflowMatrix(typeId: number, roleId: number, transitions: WorkflowTransitionInput[]): Observable<WorkflowDto[]> {
    return this.api.post('/admin/workflows', { type_id: typeId, role_id: roleId, transitions });
  }
  listApprovalGates(typeId?: number): Observable<WorkflowApprovalGateDto[]> {
    return this.api.get('/admin/workflow-approval-gates', { type_id: typeId });
  }
  createApprovalGate(body: CreateApprovalGateRequest): Observable<WorkflowApprovalGateDto> {
    return this.api.post('/admin/workflow-approval-gates', body);
  }
  updateApprovalGate(id: number, body: UpdateApprovalGateRequest): Observable<WorkflowApprovalGateDto> {
    return this.api.patch(`/admin/workflow-approval-gates/${id}`, body);
  }
  deleteApprovalGate(id: number): Observable<void> {
    return this.api.delete(`/admin/workflow-approval-gates/${id}`);
  }

  // Auth Providers
  listAuthProviders(): Observable<AuthProviderDto[]> {
    return this.api.get('/admin/auth-providers');
  }
  createAuthProvider(body: CreateAuthProviderRequest): Observable<AuthProviderDto> {
    return this.api.post('/admin/auth-providers', body);
  }
  updateAuthProvider(id: number, body: UpdateAuthProviderRequest): Observable<AuthProviderDto> {
    return this.api.patch(`/admin/auth-providers/${id}`, body);
  }
  deleteAuthProvider(id: number): Observable<void> {
    return this.api.delete(`/admin/auth-providers/${id}`);
  }

  // SCIM 2.0 Clients
  listScimClients(): Observable<ScimClientDto[]> {
    return this.api.get('/admin/scim-clients');
  }
  createScimClient(body: CreateScimClientRequest): Observable<CreateScimClientResponse> {
    return this.api.post('/admin/scim-clients', body);
  }
  updateScimClient(id: number, body: UpdateScimClientRequest): Observable<ScimClientDto> {
    return this.api.patch(`/admin/scim-clients/${id}`, body);
  }
  rotateScimClientToken(id: number): Observable<CreateScimClientResponse> {
    return this.api.post(`/admin/scim-clients/${id}/rotate`, {});
  }
  deleteScimClient(id: number): Observable<void> {
    return this.api.delete(`/admin/scim-clients/${id}`);
  }

  // Custom Actions
  listCustomActions(): Observable<CustomActionDto[]> {
    return this.api.get('/admin/custom-actions');
  }
  createCustomAction(body: CreateCustomActionRequest): Observable<CustomActionDto> {
    return this.api.post('/admin/custom-actions', body);
  }
  updateCustomAction(id: number, body: UpdateCustomActionRequest): Observable<CustomActionDto> {
    return this.api.patch(`/admin/custom-actions/${id}`, body);
  }
  deleteCustomAction(id: number): Observable<void> {
    return this.api.delete(`/admin/custom-actions/${id}`);
  }

  // Working Days & Holidays
  getWorkingDays(): Observable<WorkingDaysConfigDto> {
    return this.api.get('/admin/working-days');
  }
  updateWorkingDays(
    workingDays: number[],
    rescheduleAffected = true,
  ): Observable<UpdateWorkingDaysResponse> {
    return this.api.put('/admin/working-days', {
      working_days: workingDays,
      reschedule_affected: rescheduleAffected,
    });
  }
  listNonWorkingDays(year?: number): Observable<NonWorkingDayDto[]> {
    return this.api.get('/admin/non-working-days', year ? { year } : undefined);
  }
  createNonWorkingDay(body: CreateNonWorkingDayRequest): Observable<NonWorkingDayMutationResponse> {
    return this.api.post('/admin/non-working-days', body);
  }
  deleteNonWorkingDay(id: number, rescheduleAffected = true): Observable<void> {
    return this.api.delete(
      `/admin/non-working-days/${id}?reschedule_affected=${rescheduleAffected}`,
    );
  }

  // Projects helper
  listProjects(): Observable<ProjectDto[]> {
    return this.api.get('/projects');
  }
}
