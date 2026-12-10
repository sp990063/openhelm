import { Injectable, signal } from '@angular/core';
import { Subject } from 'rxjs';
import { WorkPackageDto } from '../models/shell.models';

export interface QuickCreateWpOptions {
  projectId?: number | null;
  parentId?: number | null;
}

@Injectable({ providedIn: 'root' })
export class QuickCreateWpService {
  readonly dialogVisible = signal(false);
  readonly defaultProjectId = signal<number | null>(null);
  readonly defaultParentId = signal<number | null>(null);

  private readonly createdSubject = new Subject<WorkPackageDto>();
  readonly created$ = this.createdSubject.asObservable();

  open(options: QuickCreateWpOptions = {}): void {
    this.defaultProjectId.set(options.projectId ?? null);
    this.defaultParentId.set(options.parentId ?? null);
    this.dialogVisible.set(true);
  }

  close(): void {
    this.dialogVisible.set(false);
  }

  notifyCreated(wp: WorkPackageDto): void {
    this.createdSubject.next(wp);
  }
}
