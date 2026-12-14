import { CdkDragHandle } from '@angular/cdk/drag-drop';
import { CommonModule } from '@angular/common';
import { Component, input, output } from '@angular/core';
import { FormsModule, NgModel } from '@angular/forms';
import { TranslocoPipe } from '@jsverse/transloco';
import { WorkPackageDto } from '../../../core/models/shell.models';

export interface StoryPointsCommitEvent {
  wp: WorkPackageDto;
  rawValue: string;
  resetDom: () => void;
}

@Component({
  selector: 'oh-backlog-wp-row',
  standalone: true,
  imports: [CommonModule, FormsModule, TranslocoPipe, CdkDragHandle],
  host: {
    class:
      'flex flex-wrap items-center justify-between gap-3 bg-white px-4 py-2.5 hover:bg-slate-50',
  },
  template: `
    <div class="flex min-w-0 flex-1 items-center gap-2.5">
      <span cdkDragHandle class="cursor-grab text-slate-400 hover:text-slate-600">
        <i class="pi pi-bars text-xs" aria-hidden="true"></i>
      </span>
      <span
        class="h-2.5 w-2.5 shrink-0 rounded-full"
        [style.backgroundColor]="wp().type_color || '#1A67A3'"
      ></span>
      <button
        type="button"
        (click)="openDetail.emit(wp().id)"
        class="min-w-0 truncate text-left text-sm font-medium text-slate-900 hover:text-[#1A67A3] cursor-pointer"
      >
        <span class="mr-1.5 font-mono text-xs text-slate-500">#{{ wp().id }}</span>
        <span>{{ wp().subject }}</span>
      </button>
    </div>

    <div class="flex items-center gap-3">
      <span
        class="rounded px-2 py-0.5 text-[11px] font-medium"
        [style.backgroundColor]="wp().status_color + '20'"
        [style.color]="wp().status_color"
      >
        {{ wp().status_name }}
      </span>
      @if (wp().assigned_to_name) {
        <span class="max-w-[120px] truncate text-xs text-slate-500">
          {{ wp().assigned_to_name }}
        </span>
      }
      <div class="flex items-center gap-1">
        <input
          #spInput
          #spModel="ngModel"
          type="number"
          min="0"
          [attr.data-testid]="'story-points-input-' + wp().id"
          [ngModel]="wp().story_points"
          (blur)="onBlurPoints(spInput, spModel)"
          (keydown.enter)="onEnterPoints(spInput, spModel)"
          [disabled]="!canEdit()"
          class="w-16 rounded border border-slate-200 px-2 py-1 text-right text-xs"
          [attr.aria-label]="'WP.STORY_POINTS' | transloco"
        />
        <span class="text-[11px] text-slate-400">{{ 'BACKLOGS.PTS' | transloco }}</span>
      </div>
    </div>
  `,
})
export class BacklogWpRowComponent {
  readonly wp = input.required<WorkPackageDto>();
  readonly canEdit = input<boolean>(false);

  readonly openDetail = output<number>();
  readonly storyPointsCommit = output<StoryPointsCommitEvent>();

  private skipNextBlur = false;

  onEnterPoints(spInput: HTMLInputElement, spModel: NgModel): void {
    this.skipNextBlur = true;
    this.commitPoints(spInput, spModel);
    spInput.blur();
    queueMicrotask(() => {
      this.skipNextBlur = false;
    });
  }

  onBlurPoints(spInput: HTMLInputElement, spModel: NgModel): void {
    if (this.skipNextBlur) {
      this.skipNextBlur = false;
      return;
    }
    this.commitPoints(spInput, spModel);
  }

  private commitPoints(spInput: HTMLInputElement, spModel: NgModel): void {
    this.storyPointsCommit.emit({
      wp: this.wp(),
      rawValue: spInput.value,
      resetDom: () => this.resetInput(spInput, spModel),
    });
  }

  private resetInput(spInput: HTMLInputElement, spModel: NgModel): void {
    const val = this.wp().story_points ?? null;
    spModel.control.setValue(val, { emitEvent: false, emitViewToModelChange: false });
    spModel.viewModel = val;
    spInput.value = val === null ? '' : String(val);
  }
}
