import { CommonModule } from '@angular/common';
import { Component, inject, OnInit, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { TableModule } from 'primeng/table';
import { TagModule } from 'primeng/tag';
import { catchError, firstValueFrom, of } from 'rxjs';
import { ProjectDto } from '../../core/models/shell.models';
import { ApiClientService } from '../../core/services/api-client.service';

@Component({
  selector: 'oh-projects-list',
  standalone: true,
  imports: [CommonModule, RouterLink, TranslocoPipe, TableModule, TagModule],
  template: `
    <div class="space-y-4">
      <h1 class="text-2xl font-bold text-slate-900">{{ 'PROJECTS.TITLE' | transloco }}</h1>

      <div class="rounded-lg border border-slate-200 bg-white overflow-x-auto">
        <p-table [value]="projects()" [loading]="loading()" styleClass="p-datatable-sm">
          <ng-template #header>
            <tr>
              <th>{{ 'COMMON.NAME' | transloco }}</th>
              <th>{{ 'PROJECTS.IDENTIFIER' | transloco }}</th>
              <th>{{ 'COMMON.STATUS' | transloco }}</th>
            </tr>
          </ng-template>
          <ng-template #body let-p>
            <tr>
              <td>
                <a
                  [routerLink]="['/projects', p.identifier, 'overview']"
                  [style.padding-left.px]="depth(p) * 16"
                  class="font-medium text-[#1A67A3] hover:underline"
                >
                  {{ p.name }}
                </a>
              </td>
              <td class="font-mono text-xs text-slate-600">{{ p.identifier }}</td>
              <td>
                <p-tag
                  [value]="p.active ? ('COMMON.ACTIVE' | transloco) : ('COMMON.INACTIVE' | transloco)"
                  [severity]="p.active ? 'success' : 'secondary'"
                />
              </td>
            </tr>
          </ng-template>
          <ng-template #emptymessage>
            <tr>
              <td colspan="3" class="py-6 text-center text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</td>
            </tr>
          </ng-template>
        </p-table>
      </div>
    </div>
  `,
})
export class ProjectsListComponent implements OnInit {
  private readonly api = inject(ApiClientService);
  readonly projects = signal<ProjectDto[]>([]);
  readonly loading = signal(false);

  ngOnInit(): void {
    void this.load();
  }

  depth(p: ProjectDto): number {
    return p.path ? Math.max(0, p.path.split('.').length - 1) : 0;
  }

  private async load(): Promise<void> {
    this.loading.set(true);
    try {
      const list = await firstValueFrom(
        this.api.get<ProjectDto[]>('/projects').pipe(catchError(() => of([]))),
      );
      this.projects.set(list);
    } finally {
      this.loading.set(false);
    }
  }
}
