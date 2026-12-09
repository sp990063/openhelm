import { Component } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslocoPipe } from '@jsverse/transloco';

@Component({
  selector: 'oh-not-found',
  standalone: true,
  imports: [RouterLink, TranslocoPipe],
  template: `
    <div class="min-h-[60vh] flex items-center justify-center p-6">
      <div class="max-w-md text-center space-y-3">
        <h1 class="text-2xl font-bold text-slate-900">{{ 'ERRORS.NOT_FOUND_TITLE' | transloco }}</h1>
        <p class="text-sm text-slate-600">{{ 'ERRORS.NOT_FOUND_DESC' | transloco }}</p>
        <a
          routerLink="/my/page"
          class="inline-block rounded bg-[#1A67A3] px-4 py-2 text-sm font-medium text-white no-underline hover:bg-[#134E7C]"
        >
          {{ 'NAV.MY_PAGE' | transloco }}
        </a>
      </div>
    </div>
  `,
})
export class NotFoundComponent {}
