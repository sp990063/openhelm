import { CommonModule } from '@angular/common';
import {
  Component,
  effect,
  EventEmitter,
  inject,
  Input,
  OnChanges,
  Output,
  SimpleChanges,
} from '@angular/core';
import { Router } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { DrawerModule } from '@openng/optimus-ui/drawer';
import { WpSplitPaneComponent } from '../../features/work-packages/components/wp-split-pane/wp-split-pane.component';
import { WpWorkspaceStore } from '../../features/work-packages/state/wp-workspace.store';

@Component({
  selector: 'oh-wp-detail-drawer',
  standalone: true,
  imports: [CommonModule, DrawerModule, TranslocoPipe, WpSplitPaneComponent],
  providers: [WpWorkspaceStore],
  template: `
    <p-drawer
      [visible]="wpId !== null"
      (visibleChange)="onVisibleChange($event)"
      position="right"
      styleClass="w-full md:w-[700px]"
      [header]="wpId ? ('#' + wpId) : ''"
    >
      @if (store.detail(); as wp) {
        <div class="mb-2 flex items-center justify-end border-b border-slate-100 pb-2">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded border border-slate-200 px-2.5 py-1 text-xs font-medium text-[#1A67A3] hover:bg-slate-50 cursor-pointer"
            (click)="openFullPage(wp.project_identifier, wp.id)"
          >
            <i class="pi pi-external-link text-[11px]" aria-hidden="true"></i>
            <span>{{ 'SCHEDULING.OPEN_FULL_DETAIL' | transloco }}</span>
          </button>
        </div>
      }
      <div class="h-[calc(100vh-140px)] overflow-hidden">
        <oh-wp-split-pane
          (tabChange)="store.selectedTab.set($event)"
          (closePane)="closeDrawer()"
        />
      </div>
    </p-drawer>
  `,
})
export class WpDetailDrawerComponent implements OnChanges {
  readonly store = inject(WpWorkspaceStore);
  private readonly router = inject(Router);

  @Input() wpId: number | null = null;
  @Output() closed = new EventEmitter<void>();
  @Output() wpUpdated = new EventEmitter<number>();

  private lastObservedLock: number | null = null;
  private lastObservedMutationSeq = 0;

  constructor() {
    effect(() => {
      const detail = this.store.detail();
      const mutSeq = this.store.mutationSeq();
      if (detail && this.wpId === detail.id) {
        const lockChanged =
          this.lastObservedLock !== null && detail.lock_version !== this.lastObservedLock;
        const mutChanged = mutSeq !== this.lastObservedMutationSeq;
        if (lockChanged || mutChanged) {
          this.wpUpdated.emit(detail.id);
        }
        this.lastObservedLock = detail.lock_version;
        this.lastObservedMutationSeq = mutSeq;
      }
    });
  }

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['wpId']) {
      this.lastObservedLock = null;
      this.lastObservedMutationSeq = this.store.mutationSeq();
      if (this.wpId !== null) {
        this.store.selectedTab.set('overview');
        void this.store.loadDetail(this.wpId);
      } else {
        this.store.clearDetail();
      }
    }
  }

  onVisibleChange(visible: boolean): void {
    if (!visible) {
      this.closeDrawer();
    }
  }

  closeDrawer(): void {
    this.store.clearDetail();
    this.closed.emit();
  }

  openFullPage(projectIdentifier: string, id: number): void {
    this.closeDrawer();
    void this.router.navigate([
      '/projects',
      projectIdentifier,
      'work-packages',
      'details',
      id,
      'overview',
    ]);
  }
}
