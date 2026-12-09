import { CommonModule } from '@angular/common';
import { Component } from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

@Component({
  selector: 'oh-work-packages-placeholder',
  standalone: true,
  imports: [CommonModule, TranslocoPipe],
  template: `
    <div class="space-y-4">
      <h1 class="text-2xl font-bold text-slate-900">{{ 'WP.PLACEHOLDER_TITLE' | transloco }}</h1>
      <div class="rounded-lg border border-slate-200 bg-white p-5 text-sm text-slate-600">
        {{ 'WP.PLACEHOLDER_DESC' | transloco }}
      </div>
    </div>
  `,
})
export class WorkPackagesPlaceholderComponent {}
