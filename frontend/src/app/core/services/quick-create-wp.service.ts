import { Injectable, signal } from '@angular/core';
import { Subject } from 'rxjs';
import { WorkPackageDto } from '../models/shell.models';

export interface QuickCreateWpOptions {
  projectId?: number | null;
  parentId?: number | null;
  statusId?: number | null;
  versionId?: number | null;
  sprintId?: number | null;
  storyPoints?: number | null;
  startDate?: string | null;
  dueDate?: string | null;
  assignedToId?: number | null;
  skipNavigate?: boolean;
}

@Injectable({ providedIn: 'root' })
export class QuickCreateWpService {
  readonly dialogVisible = signal(false);
  readonly defaultProjectId = signal<number | null>(null);
  readonly defaultParentId = signal<number | null>(null);
  readonly defaultStatusId = signal<number | null>(null);
  readonly defaultVersionId = signal<number | null>(null);
  readonly defaultSprintId = signal<number | null>(null);
  readonly defaultStoryPoints = signal<number | null>(null);
  readonly defaultStartDate = signal<string | null>(null);
  readonly defaultDueDate = signal<string | null>(null);
  readonly defaultAssignedToId = signal<number | null>(null);
  readonly skipNavigate = signal(false);

  private readonly createdSubject = new Subject<WorkPackageDto>();
  readonly created$ = this.createdSubject.asObservable();

  open(options: QuickCreateWpOptions = {}): void {
    this.defaultProjectId.set(options.projectId ?? null);
    this.defaultParentId.set(options.parentId ?? null);
    this.defaultStatusId.set(options.statusId ?? null);
    this.defaultVersionId.set(options.versionId ?? null);
    this.defaultSprintId.set(options.sprintId ?? null);
    this.defaultStoryPoints.set(options.storyPoints ?? null);
    this.defaultStartDate.set(options.startDate ?? null);
    this.defaultDueDate.set(options.dueDate ?? null);
    this.defaultAssignedToId.set(options.assignedToId ?? null);
    this.skipNavigate.set(options.skipNavigate ?? false);
    this.dialogVisible.set(true);
  }

  close(): void {
    this.dialogVisible.set(false);
  }

  notifyCreated(wp: WorkPackageDto): void {
    this.createdSubject.next(wp);
  }
}
