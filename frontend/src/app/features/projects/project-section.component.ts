import { CommonModule } from '@angular/common';
import { Component, inject, Input, OnChanges, signal } from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';
import { catchError, firstValueFrom, of } from 'rxjs';
import { ProjectDto } from '../../core/models/shell.models';
import { ApiClientService } from '../../core/services/api-client.service';

@Component({
  selector: 'oh-project-section',
  standalone: true,
  imports: [CommonModule, TranslocoPipe],
  template: `
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h1 class="text-2xl font-bold text-slate-900">
          {{ project()?.name || identifier }} — {{ titleKey | transloco }}
        </h1>
      </div>
      @if (project()?.description) {
        <p class="text-sm text-slate-600">{{ project()!.description }}</p>
      }
      <div class="rounded-lg border border-slate-200 bg-white p-5 text-sm text-slate-600">
        {{ 'PROJECTS.MODULE_PLACEHOLDER' | transloco }}
      </div>
    </div>
  `,
})
export class ProjectSectionComponent implements OnChanges {
  private readonly api = inject(ApiClientService);

  @Input() identifier = '';
  @Input() titleKey = 'PROJECTS.OVERVIEW_TITLE';

  readonly project = signal<ProjectDto | null>(null);

  ngOnChanges(): void {
    if (this.identifier) {
      void this.loadProject(this.identifier);
    }
  }

  private async loadProject(ident: string): Promise<void> {
    const p = await firstValueFrom(
      this.api.get<ProjectDto | null>(`/projects/${encodeURIComponent(ident)}`).pipe(catchError(() => of(null))),
    );
    this.project.set(p);
  }
}
