import { CommonModule } from '@angular/common';
import { Component, inject, input, OnChanges, signal, SimpleChanges } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { TableModule } from '@openng/optimus-ui/table';
import { TagModule } from '@openng/optimus-ui/tag';
import { catchError, firstValueFrom, of } from 'rxjs';
import { extractApiErrorMessage } from '../../../core/interceptors/error.interceptor';
import { TimeEntryActivityDto } from '../../../core/models/time-costs.models';
import { TimeCostsApiService } from '../../time-costs/services/time-costs-api.service';

@Component({
  selector: 'oh-project-activities-tab',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    TranslocoPipe,
    TableModule,
    CheckboxModule,
    ButtonModule,
    InputTextModule,
    TagModule,
  ],
  template: `
    <div class="space-y-4 p-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <p class="text-xs text-slate-600">{{ 'TIME_COSTS.ACTIVITIES_HINT' | transloco }}</p>
        @if (canEdit()) {
          <p-button
            [label]="'COMMON.SAVE' | transloco"
            size="small"
            [loading]="saving()"
            data-testid="project-activities-save-btn"
            (onClick)="saveActivities()"
          />
        }
      </div>

      @if (canEdit()) {
        <div class="flex flex-wrap items-center gap-2 rounded border border-slate-200 bg-slate-50 p-3">
          <input
            type="text"
            pInputText
            [ngModel]="newActivityName()"
            (ngModelChange)="newActivityName.set($event)"
            [placeholder]="'TIME_COSTS.NEW_ACTIVITY' | transloco"
            data-testid="project-activity-name-input"
            class="w-64"
          />
          <p-button
            [label]="'COMMON.ADD' | transloco"
            size="small"
            icon="pi pi-plus"
            [disabled]="!newActivityName().trim()"
            [loading]="creating()"
            data-testid="project-activity-add-btn"
            (onClick)="addProjectActivity()"
          />
        </div>
      }

      <p-table [value]="activities()" styleClass="p-datatable-sm">
        <ng-template #header>
          <tr>
            <th>{{ 'COMMON.NAME' | transloco }}</th>
            <th>{{ 'TIME_COSTS.SCOPE' | transloco }}</th>
            <th class="w-28">{{ 'COMMON.ACTIVE' | transloco }}</th>
            <th class="w-28">{{ 'COMMON.DEFAULT' | transloco }}</th>
          </tr>
        </ng-template>
        <ng-template #body let-act>
          <tr>
            <td class="font-medium text-slate-800">{{ act.name }}</td>
            <td>
              <p-tag
                [value]="act.project_id ? ('TIME_COSTS.SCOPE_PROJECT' | transloco) : ('TIME_COSTS.SCOPE_GLOBAL' | transloco)"
                [severity]="act.project_id ? 'info' : 'secondary'"
              />
            </td>
            <td>
              <p-checkbox
                [binary]="true"
                [ngModel]="act.active"
                [disabled]="!canEdit()"
                (ngModelChange)="toggleActive(act.id, $event)"
              />
            </td>
            <td>
              <input
                type="radio"
                name="defaultProjectActivity"
                [checked]="act.is_default"
                [disabled]="!canEdit()"
                (change)="setDefault(act.id)"
              />
            </td>
          </tr>
        </ng-template>
        <ng-template #emptymessage>
          <tr>
            <td colspan="4" class="py-4 text-center text-sm text-slate-500">
              {{ 'COMMON.NO_DATA' | transloco }}
            </td>
          </tr>
        </ng-template>
      </p-table>
    </div>
  `,
})
export class ProjectActivitiesTabComponent implements OnChanges {
  private readonly tcApi = inject(TimeCostsApiService);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  readonly projectId = input.required<number>();
  readonly canEdit = input<boolean>(false);

  readonly activities = signal<TimeEntryActivityDto[]>([]);
  readonly saving = signal(false);
  readonly creating = signal(false);
  readonly newActivityName = signal('');

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['projectId'] && this.projectId()) {
      void this.load();
    }
  }

  async load(): Promise<void> {
    const pid = this.projectId();
    if (!pid) {
      return;
    }
    const rows = await firstValueFrom(
      this.tcApi.listProjectActivities(pid).pipe(catchError(() => of<TimeEntryActivityDto[]>([]))),
    );
    this.activities.set(rows);
  }

  toggleActive(activityId: number, active: boolean): void {
    this.activities.update((list) =>
      list.map((a) => (a.id === activityId ? { ...a, active } : a)),
    );
  }

  setDefault(activityId: number): void {
    this.activities.update((list) =>
      list.map((a) => ({ ...a, is_default: a.id === activityId })),
    );
  }

  async saveActivities(): Promise<void> {
    this.saving.set(true);
    try {
      const payload = this.activities().map((a) => ({
        activity_id: a.id,
        active: a.active,
        is_default: a.is_default,
      }));
      const updated = await firstValueFrom(
        this.tcApi.updateProjectActivities(this.projectId(), payload),
      );
      this.activities.set(updated);
      this.messageService.add({
        severity: 'success',
        summary: this.transloco.translate('COMMON.SAVED'),
      });
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: extractApiErrorMessage(err),
      });
    } finally {
      this.saving.set(false);
    }
  }

  async addProjectActivity(): Promise<void> {
    const name = this.newActivityName().trim();
    if (!name) {
      return;
    }
    this.creating.set(true);
    try {
      await firstValueFrom(
        this.tcApi.createProjectActivity(this.projectId(), { name, active: true }),
      );
      this.newActivityName.set('');
      await this.load();
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: extractApiErrorMessage(err),
      });
    } finally {
      this.creating.set(false);
    }
  }
}
