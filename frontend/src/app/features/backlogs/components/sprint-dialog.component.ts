import { CommonModule } from '@angular/common';
import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { CompleteSprintRequest, SprintDto } from '../../../core/models/backlog.models';

@Component({
  selector: 'oh-sprint-dialog',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    DialogModule,
    InputTextModule,
    TextareaModule,
    SelectModule,
    ButtonModule,
  ],
  template: `
    <p-dialog
      [visible]="visible()"
      (visibleChange)="onVisibleChange($event)"
      [modal]="true"
      [style]="{ width: '32rem' }"
      [header]="sprint() ? ('SPRINTS.EDIT_SPRINT' | transloco) : ('SPRINTS.NEW_SPRINT' | transloco)"
    >
      <form class="space-y-4" (ngSubmit)="submit()">
        <div>
          <label class="mb-1 block text-xs font-semibold text-slate-600">
            {{ 'COMMON.NAME' | transloco }} *
          </label>
          <input
            pInputText
            type="text"
            data-testid="sprint-name-input"
            [ngModel]="name()"
            (ngModelChange)="name.set($event)"
            name="name"
            class="w-full"
            required
          />
        </div>

        <div>
          <label class="mb-1 block text-xs font-semibold text-slate-600">
            {{ 'SPRINTS.SPRINT_GOAL' | transloco }}
          </label>
          <textarea
            pTextarea
            rows="2"
            data-testid="sprint-goal-input"
            [ngModel]="goal()"
            (ngModelChange)="goal.set($event)"
            name="goal"
            [placeholder]="'SPRINTS.SPRINT_GOAL_PLACEHOLDER' | transloco"
            class="w-full"
          ></textarea>
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">
              {{ 'SPRINTS.START_DATE' | transloco }}
            </label>
            <input
              pInputText
              type="date"
              data-testid="sprint-start-date-input"
              [ngModel]="startDate()"
              (ngModelChange)="startDate.set($event)"
              name="start_date"
              class="w-full"
            />
          </div>
          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">
              {{ 'SPRINTS.END_DATE' | transloco }}
            </label>
            <input
              pInputText
              type="date"
              data-testid="sprint-finish-date-input"
              [ngModel]="finishDate()"
              (ngModelChange)="finishDate.set($event)"
              name="finish_date"
              class="w-full"
            />
          </div>
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <p-button
            type="button"
            [label]="'COMMON.CANCEL' | transloco"
            severity="secondary"
            [text]="true"
            (onClick)="close()"
          />
          <button
            type="submit"
            data-testid="sprint-save-submit"
            [disabled]="saving() || !name().trim()"
            class="inline-flex items-center gap-1.5 rounded bg-[#1A67A3] px-4 py-2 text-sm font-medium text-white hover:bg-[#155689] disabled:opacity-50 cursor-pointer"
          >
            @if (saving()) {
              <i class="pi pi-spin pi-spinner text-xs" aria-hidden="true"></i>
            }
            <span>{{ 'COMMON.SAVE' | transloco }}</span>
          </button>
        </div>
      </form>
    </p-dialog>
  `,
})
export class SprintDialogComponent {
  readonly visible = input<boolean>(false);
  readonly sprint = input<SprintDto | null>(null);
  readonly saving = input<boolean>(false);
  readonly visibleChange = output<boolean>();
  readonly saved = output<{
    name: string;
    goal: string | null;
    start_date: string | null;
    finish_date: string | null;
  }>();

  readonly name = signal('');
  readonly goal = signal('');
  readonly startDate = signal('');
  readonly finishDate = signal('');

  constructor() {
    effect(() => {
      if (this.visible()) {
        const s = this.sprint();
        this.name.set(s?.name ?? '');
        this.goal.set(s?.goal ?? '');
        this.startDate.set(s?.start_date ?? '');
        this.finishDate.set(s?.finish_date ?? '');
      }
    });
  }

  onVisibleChange(v: boolean): void {
    if (!v) {
      this.close();
    }
  }

  close(): void {
    this.visibleChange.emit(false);
  }

  submit(): void {
    if (!this.name().trim() || this.saving()) {
      return;
    }
    this.saved.emit({
      name: this.name().trim(),
      goal: this.goal().trim() || null,
      start_date: this.startDate() || null,
      finish_date: this.finishDate() || null,
    });
  }
}

@Component({
  selector: 'oh-complete-sprint-dialog',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    DialogModule,
    SelectModule,
    ButtonModule,
  ],
  template: `
    <p-dialog
      [visible]="visible()"
      (visibleChange)="onVisibleChange($event)"
      [modal]="true"
      [style]="{ width: '30rem' }"
      [header]="'SPRINTS.COMPLETE_SPRINT' | transloco"
    >
      <div class="space-y-4">
        <p class="text-sm text-slate-600">
          {{ 'SPRINTS.COMPLETE_SPRINT_HINT' | transloco }}
        </p>

        <div>
          <label class="mb-1 block text-xs font-semibold text-slate-600">
            {{ 'SPRINTS.MOVE_INCOMPLETE_TO' | transloco }}
          </label>
          <p-select
            data-testid="complete-sprint-target-select"
            [options]="targetOptions()"
            [ngModel]="selectedTarget()"
            (ngModelChange)="selectedTarget.set($event)"
            optionLabel="label"
            optionValue="value"
            styleClass="w-full"
          />
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <p-button
            type="button"
            [label]="'COMMON.CANCEL' | transloco"
            severity="secondary"
            [text]="true"
            (onClick)="close()"
          />
          <button
            type="button"
            data-testid="confirm-complete-sprint-btn"
            [disabled]="saving()"
            (click)="confirm()"
            class="inline-flex items-center gap-1.5 rounded bg-[#1A67A3] px-4 py-2 text-sm font-medium text-white hover:bg-[#155689] disabled:opacity-50 cursor-pointer"
          >
            <span>{{ 'SPRINTS.COMPLETE_SPRINT' | transloco }}</span>
          </button>
        </div>
      </div>
    </p-dialog>
  `,
})
export class CompleteSprintDialogComponent {
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly visible = input<boolean>(false);
  readonly completingSprint = input<SprintDto | null>(null);
  readonly availableTargets = input<SprintDto[]>([]);
  readonly saving = input<boolean>(false);
  readonly visibleChange = output<boolean>();
  readonly confirmed = output<CompleteSprintRequest>();

  readonly selectedTarget = signal<string>('top');

  readonly targetOptions = computed(() => {
    this.activeTranslations();
    const completing = this.completingSprint();
    const targets = this.availableTargets();
    const opts: { label: string; value: string }[] = [
      { label: this.transloco.translate('SPRINTS.BACKLOG_TOP'), value: 'top' },
      { label: this.transloco.translate('SPRINTS.BACKLOG_BOTTOM'), value: 'bottom' },
    ];
    for (const s of targets) {
      if (completing && s.id !== completing.id && s.status !== 'completed') {
        opts.push({ label: s.name, value: `sprint:${s.id}` });
      }
    }
    return opts;
  });

  constructor() {
    effect(() => {
      if (this.visible()) {
        this.selectedTarget.set('top');
      }
    });
  }

  onVisibleChange(v: boolean): void {
    if (!v) {
      this.close();
    }
  }

  close(): void {
    this.visibleChange.emit(false);
  }

  confirm(): void {
    const sel = this.selectedTarget();
    if (sel.startsWith('sprint:')) {
      this.confirmed.emit({ move_incomplete_to_sprint_id: Number(sel.slice('sprint:'.length)) });
    } else if (sel === 'bottom') {
      this.confirmed.emit({ unfinished_action: 'move_to_bottom_of_backlog' });
    } else {
      this.confirmed.emit({ unfinished_action: 'move_to_top_of_backlog' });
    }
  }
}
