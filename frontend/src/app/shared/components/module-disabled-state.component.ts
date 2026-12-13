import { CommonModule } from '@angular/common';
import { Component, computed, inject, input } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';
import { AuthStore } from '../../core/auth/auth.store';
import { ProjectDto } from '../../core/models/shell.models';
import { ProjectContextService } from '../../core/services/project-context.service';

@Component({
  selector: 'oh-module-disabled-state',
  standalone: true,
  imports: [CommonModule, RouterLink, TranslocoPipe],
  template: `
    <div
      class="mx-auto my-8 max-w-lg rounded-lg border border-slate-200 bg-white p-6 text-center shadow-sm"
      data-testid="module-disabled-state"
    >
      <div class="mx-auto mb-3 flex h-11 w-11 items-center justify-center rounded-full bg-slate-100 text-slate-500">
        <i class="pi pi-ban text-lg" aria-hidden="true"></i>
      </div>
      <h2 class="text-base font-semibold text-slate-900">
        {{ 'PROJECTS.MODULE_DISABLED_TITLE' | transloco }}
      </h2>
      <p class="mt-1 text-sm text-slate-600">
        {{ 'PROJECTS.MODULE_DISABLED_DESC' | transloco }}
      </p>
      @if (canConfigureModules() && project(); as proj) {
        <a
          [routerLink]="['/projects', proj.identifier, 'settings', 'modules']"
          class="mt-4 inline-flex items-center gap-1.5 rounded bg-[#1A67A3] px-3.5 py-2 text-xs font-medium text-white hover:bg-[#155689]"
        >
          <i class="pi pi-cog text-xs" aria-hidden="true"></i>
          <span>{{ 'PROJECTS.ENABLE_IN_SETTINGS' | transloco }}</span>
        </a>
      }
    </div>
  `,
})
export class ModuleDisabledStateComponent {
  private readonly auth = inject(AuthStore);
  private readonly projectCtx = inject(ProjectContextService);

  readonly project = input<ProjectDto | null>(null);
  readonly moduleKey = input('');

  readonly canConfigureModules = computed(() => {
    if (this.auth.isAdmin()) {
      return true;
    }
    const proj = this.project();
    if (!proj) {
      return false;
    }
    return this.projectCtx.hasPermissionForProject(proj.id, 'select_project_modules');
  });
}
