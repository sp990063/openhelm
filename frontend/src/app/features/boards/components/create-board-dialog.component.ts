import { CommonModule } from '@angular/common';
import { Component, computed, effect, EventEmitter, inject, Input, OnChanges, Output, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { ButtonModule } from '@openng/optimus-ui/button';
import { DialogModule } from '@openng/optimus-ui/dialog';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { ALL_BOARD_MODES, BoardMode, BoardSummaryDto } from '../../../core/models/board.models';
import { MetadataService } from '../../../core/services/metadata.service';
import { ProjectContextService } from '../../../core/services/project-context.service';
import { BoardsApiService } from '../services/boards-api.service';

const COMPATIBLE_CF_FORMATS = new Set(['list', 'user', 'version', 'bool', 'int', 'string']);

@Component({
  selector: 'oh-create-board-dialog',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    DialogModule,
    InputTextModule,
    SelectModule,
    ButtonModule,
  ],
  template: `
    <p-dialog
      [visible]="visible"
      (visibleChange)="onVisibleChange($event)"
      [modal]="true"
      [style]="{ width: '32rem' }"
      [header]="'BOARDS.NEW_BOARD' | transloco"
    >
      <form class="space-y-4" (ngSubmit)="submit()">
        @if (errorMsg(); as err) {
          <div class="rounded border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700" role="alert">
            {{ err }}
          </div>
        }

        @if (!fixedProjectId) {
          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">
              {{ 'COMMON.PROJECT' | transloco }} *
            </label>
            <p-select
              data-testid="board-project-select"
              [options]="projectOptions()"
              [ngModel]="selectedProjectId()"
              (ngModelChange)="onProjectChange($event)"
              name="project_id"
              optionLabel="label"
              optionValue="value"
              styleClass="w-full"
              [placeholder]="'COMMON.SELECT_PROJECT' | transloco"
            />
          </div>
        }

        <div>
          <label class="mb-1 block text-xs font-semibold text-slate-600">
            {{ 'BOARDS.NAME' | transloco }} *
          </label>
          <input
            pInputText
            type="text"
            data-testid="board-name-input"
            [ngModel]="name()"
            (ngModelChange)="name.set($event)"
            name="name"
            class="w-full"
            required
          />
        </div>

        <div>
          <label class="mb-1 block text-xs font-semibold text-slate-600">
            {{ 'BOARDS.MODE' | transloco }} *
          </label>
          <p-select
            data-testid="board-type-select"
            [options]="modeOptions()"
            [ngModel]="boardMode()"
            (ngModelChange)="onModeChange($event)"
            name="board_mode"
            optionLabel="label"
            optionValue="value"
            styleClass="w-full"
          />
        </div>

        @if (boardMode() === 'custom_field') {
          <div>
            <label class="mb-1 block text-xs font-semibold text-slate-600">
              {{ 'BOARDS.CUSTOM_FIELD' | transloco }} *
            </label>
            <p-select
              data-testid="board-custom-field-select"
              [options]="customFieldOptions()"
              [ngModel]="customFieldId()"
              (ngModelChange)="customFieldId.set($event)"
              name="custom_field_id"
              optionLabel="label"
              optionValue="value"
              styleClass="w-full"
              [placeholder]="'BOARDS.SELECT_CUSTOM_FIELD' | transloco"
            />
          </div>
        }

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
            data-testid="board-create-submit"
            [disabled]="!canSubmit()"
            class="inline-flex items-center gap-1.5 rounded bg-[#1A67A3] px-4 py-2 text-sm font-medium text-white hover:bg-[#155689] disabled:opacity-50 cursor-pointer"
          >
            @if (saving()) {
              <i class="pi pi-spin pi-spinner text-xs" aria-hidden="true"></i>
            }
            <span>{{ 'COMMON.CREATE' | transloco }}</span>
          </button>
        </div>
      </form>
    </p-dialog>
  `,
})
export class CreateBoardDialogComponent implements OnChanges {
  private readonly boardsApi = inject(BoardsApiService);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly metadata = inject(MetadataService);
  private readonly auth = inject(AuthStore);
  private readonly transloco = inject(TranslocoService);

  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });
  private readonly _fixedProjectId = signal<number | null>(null);

  @Input() visible = false;
  @Input() set fixedProjectId(val: number | null) {
    this._fixedProjectId.set(val);
  }
  get fixedProjectId(): number | null {
    return this._fixedProjectId();
  }
  @Output() visibleChange = new EventEmitter<boolean>();
  @Output() created = new EventEmitter<BoardSummaryDto>();

  readonly name = signal('');
  readonly boardMode = signal<BoardMode>('status');
  readonly customFieldId = signal<number | null>(null);
  readonly selectedProjectId = signal<number | null>(null);
  readonly saving = signal(false);
  readonly errorMsg = signal<string | null>(null);
  private lastEffectiveProjectId: number | null = null;

  constructor() {
    effect(() => {
      const pid = this._fixedProjectId() ?? this.selectedProjectId();
      if (pid !== this.lastEffectiveProjectId) {
        this.lastEffectiveProjectId = pid;
        const cfId = this.customFieldId();
        if (cfId !== null && !this.customFieldOptions().some((o) => o.value === cfId)) {
          this.customFieldId.set(null);
        }
      }
    });
  }

  readonly projectOptions = computed(() =>
    this.projectCtx
      .activeProjects()
      .filter(
        (p) =>
          p.enabled_modules.includes('boards') &&
          (this.auth.isAdmin() || this.projectCtx.hasPermissionForProject(p.id, 'manage_boards')),
      )
      .map((p) => ({ label: p.name, value: p.id })),
  );

  readonly modeOptions = computed(() => {
    this.activeTranslations();
    return ALL_BOARD_MODES.map((m) => ({
      value: m,
      label: this.modeLabelKey(m),
    }));
  });

  readonly customFieldOptions = computed(() => {
    const pid = this._fixedProjectId() ?? this.selectedProjectId();
    return this.metadata
      .wpCustomFields()
      .filter(
        (cf) =>
          !cf.multi_value &&
          COMPATIBLE_CF_FORMATS.has(cf.field_format) &&
          (cf.is_for_all || !pid || cf.project_ids.includes(pid)),
      )
      .map((cf) => ({ label: `${cf.name} (${cf.field_format})`, value: cf.id }));
  });

  readonly canSubmit = computed(() => {
    if (this.saving()) {
      return false;
    }
    const pid = this._fixedProjectId() ?? this.selectedProjectId();
    if (!pid || !this.name().trim()) {
      return false;
    }
    if (this.boardMode() === 'custom_field') {
      const cfId = this.customFieldId();
      if (!cfId) {
        return false;
      }
      if (
        this.metadata.wpCustomFields().length > 0 &&
        !this.customFieldOptions().some((o) => o.value === cfId)
      ) {
        return false;
      }
    }
    return true;
  });

  ngOnChanges(): void {
    if (this.visible) {
      this.name.set('');
      this.boardMode.set('status');
      this.customFieldId.set(null);
      this.errorMsg.set(null);
      const initialPid = this._fixedProjectId() ?? this.projectOptions()[0]?.value ?? null;
      this.selectedProjectId.set(initialPid);
      this.lastEffectiveProjectId = initialPid;
      void this.metadata.ensureLoaded();
    }
  }

  modeLabelKey(mode: BoardMode): string {
    switch (mode) {
      case 'free':
        return this.transloco.translate('BOARDS.MODE_FREE');
      case 'status':
        return this.transloco.translate('BOARDS.MODE_STATUS');
      case 'assignee':
        return this.transloco.translate('BOARDS.MODE_ASSIGNEE');
      case 'version':
        return this.transloco.translate('BOARDS.MODE_VERSION');
      case 'subproject':
        return this.transloco.translate('BOARDS.MODE_SUBPROJECT');
      case 'parent_child':
        return this.transloco.translate('BOARDS.MODE_PARENT_CHILD');
      case 'custom_field':
        return this.transloco.translate('BOARDS.MODE_CUSTOM_FIELD');
    }
  }

  onProjectChange(projectId: number | null): void {
    this.selectedProjectId.set(projectId);
    const cfId = this.customFieldId();
    if (cfId !== null && !this.customFieldOptions().some((o) => o.value === cfId)) {
      this.customFieldId.set(null);
    }
  }

  onModeChange(mode: BoardMode): void {
    this.boardMode.set(mode);
    if (mode !== 'custom_field') {
      this.customFieldId.set(null);
    }
  }

  onVisibleChange(v: boolean): void {
    if (!v) {
      this.close();
    }
  }

  close(): void {
    this.visibleChange.emit(false);
  }

  async submit(): Promise<void> {
    const pid = this._fixedProjectId() ?? this.selectedProjectId();
    if (!pid || !this.canSubmit()) {
      return;
    }
    this.saving.set(true);
    this.errorMsg.set(null);
    try {
      const created = await firstValueFrom(
        this.boardsApi.createBoard(pid, {
          name: this.name().trim(),
          board_mode: this.boardMode(),
          custom_field_id: this.boardMode() === 'custom_field' ? this.customFieldId() : null,
        }),
      );
      this.created.emit(created);
      this.close();
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    } finally {
      this.saving.set(false);
    }
  }
}
