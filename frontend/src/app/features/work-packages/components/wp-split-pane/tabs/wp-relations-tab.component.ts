import { CommonModule } from '@angular/common';
import { Component, computed, inject, Input, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TagModule } from '@openng/optimus-ui/tag';
import { catchError, firstValueFrom, of } from 'rxjs';
import { AuthStore } from '../../../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../../../core/interceptors/error.interceptor';
import { WorkPackageDto } from '../../../../../core/models/shell.models';
import {
  RELATION_TYPES,
  RelationType,
  WorkPackageDetailResponse,
  WorkPackageRelationDto,
} from '../../../../../core/models/work-package.models';
import { ApiClientService } from '../../../../../core/services/api-client.service';
import { ProjectContextService } from '../../../../../core/services/project-context.service';
import { WpApiService } from '../../../services/wp-api.service';
import { WpWorkspaceStore } from '../../../state/wp-workspace.store';

@Component({
  selector: 'oh-wp-relations-tab',
  standalone: true,
  imports: [CommonModule, FormsModule, RouterLink, TranslocoPipe, ButtonModule, InputTextModule, SelectModule, TagModule],
  template: `
    @if (wp) {
      <div class="space-y-4">
        @if (canManage()) {
          <form (ngSubmit)="addRelation()" class="grid grid-cols-1 gap-2 rounded-lg border border-slate-200 bg-slate-50 p-3 sm:grid-cols-12 items-end">
            <div class="sm:col-span-4">
              <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.RELATION_TYPE' | transloco }}</label>
              <p-select
                [options]="relationTypeOptions()"
                optionLabel="label"
                optionValue="value"
                [ngModel]="relType()"
                (ngModelChange)="relType.set($event)"
                name="relation_type"
                styleClass="w-full text-xs"
              />
            </div>
            <div class="sm:col-span-3">
              <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.TARGET_WP_ID' | transloco }}</label>
              <input
                type="number"
                pInputText
                name="to_id"
                [ngModel]="toId()"
                (ngModelChange)="toId.set($event === '' || $event === null ? null : +$event)"
                placeholder="#ID"
                class="w-full text-sm"
              />
            </div>
            <div class="sm:col-span-2">
              <label class="mb-1 block text-xs font-semibold text-slate-600">{{ 'WP.LAG_DAYS' | transloco }}</label>
              <input
                type="number"
                pInputText
                name="lag"
                [ngModel]="lag()"
                (ngModelChange)="lag.set($event === '' || $event === null ? null : +$event)"
                class="w-full text-sm"
              />
            </div>
            <div class="sm:col-span-3">
              <p-button
                type="submit"
                [label]="'WP.ADD_RELATION' | transloco"
                icon="pi pi-plus"
                size="small"
                [loading]="saving()"
                [disabled]="!toId()"
                styleClass="w-full"
              />
            </div>
          </form>
        }

        <div class="space-y-2">
          @for (r of wp.relations; track r.id) {
            <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white p-3 text-sm">
              <div class="flex flex-wrap items-center gap-2 min-w-0">
                <p-tag [value]="('WP.REL_' + r.relation_type.toUpperCase()) | transloco" severity="info" />
                @if (targetSummary(r); as target) {
                  <a
                    [routerLink]="['/projects', target.project_identifier, 'work-packages', 'details', target.id, 'overview']"
                    class="font-medium text-[#1A67A3] hover:underline truncate"
                  >
                    #{{ target.id }} {{ target.subject }}
                  </a>
                } @else {
                  <span class="font-mono text-xs text-slate-700">#{{ otherWpId(r) }}</span>
                }
                @if (r.lag !== null && r.lag !== undefined) {
                  <span class="rounded bg-slate-100 px-1.5 py-0.5 text-xs text-slate-600">
                    {{ 'WP.LAG_DAYS' | transloco }}: {{ r.lag }}
                  </span>
                }
              </div>
              @if (canManage()) {
                <p-button
                  icon="pi pi-trash"
                  [text]="true"
                  severity="danger"
                  size="small"
                  (onClick)="deleteRelation(r)"
                />
              }
            </div>
          } @empty {
            <p class="text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
          }
        </div>
      </div>
    }
  `,
})
export class WpRelationsTabComponent {
  private readonly wpApi = inject(WpApiService);
  private readonly api = inject(ApiClientService);
  private readonly store = inject(WpWorkspaceStore);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  @Input() set wp(value: WorkPackageDetailResponse | null) {
    this._wp.set(value);
    if (value) {
      void this.resolveTargets(value);
    }
  }
  get wp(): WorkPackageDetailResponse | null {
    return this._wp();
  }

  private readonly _wp = signal<WorkPackageDetailResponse | null>(null);
  private readonly resolvedMap = signal<Record<number, WorkPackageDto>>({});

  readonly relType = signal<RelationType>('relates');
  readonly toId = signal<number | null>(null);
  readonly lag = signal<number | null>(null);
  readonly saving = signal(false);

  readonly canManage = computed(
    () => this.auth.isAdmin() || this.projectCtx.hasPermission('manage_work_package_relations'),
  );

  readonly relationTypeOptions = computed(() => {
    this.activeTranslations();
    return RELATION_TYPES.map((rt) => ({
      label: this.transloco.translate(`WP.REL_${rt.toUpperCase()}`),
      value: rt,
    }));
  });

  otherWpId(r: WorkPackageRelationDto): number {
    return r.from_id === this._wp()?.id ? r.to_id : r.from_id;
  }

  targetSummary(r: WorkPackageRelationDto): WorkPackageDto | null {
    const id = this.otherWpId(r);
    return (
      this.resolvedMap()[id] ??
      this.store.items().find((x) => x.id === id) ??
      null
    );
  }

  private async resolveTargets(wp: WorkPackageDetailResponse): Promise<void> {
    const missingIds = wp.relations
      .map((r) => (r.from_id === wp.id ? r.to_id : r.from_id))
      .filter((id) => !this.resolvedMap()[id] && !this.store.items().some((x) => x.id === id));

    const unique = Array.from(new Set(missingIds));
    if (unique.length === 0) {
      return;
    }
    const fetched = await Promise.all(
      unique.map((id) =>
        firstValueFrom(this.api.get<WorkPackageDto>(`/work-packages/${id}`).pipe(catchError(() => of(null)))),
      ),
    );
    this.resolvedMap.update((curr) => {
      const next = { ...curr };
      for (const item of fetched) {
        if (item) {
          next[item.id] = item;
        }
      }
      return next;
    });
  }

  async addRelation(): Promise<void> {
    const wp = this._wp();
    const tid = this.toId();
    if (!wp || !tid || this.saving()) {
      return;
    }
    this.saving.set(true);
    try {
      await firstValueFrom(
        this.wpApi.createRelation(wp.id, {
          to_id: tid,
          relation_type: this.relType(),
          lag: this.lag(),
        }),
      );
      this.toId.set(null);
      this.lag.set(null);
      await this.store.loadDetail(wp.id);
      this.store.notifyMutation();
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail: extractApiErrorMessage(err),
      });
    } finally {
      this.saving.set(false);
    }
  }

  async deleteRelation(r: WorkPackageRelationDto): Promise<void> {
    const wp = this._wp();
    if (!wp) {
      return;
    }
    try {
      await firstValueFrom(this.wpApi.deleteRelation(wp.id, r.id));
      await this.store.loadDetail(wp.id);
      this.store.notifyMutation();
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: this.transloco.translate('ERRORS.UNEXPECTED'),
        detail: extractApiErrorMessage(err),
      });
    }
  }
}
