import { CommonModule } from '@angular/common';
import { Component, computed, inject, input } from '@angular/core';
import { DomSanitizer, SafeHtml } from '@angular/platform-browser';
import { Router } from '@angular/router';
import DOMPurify from 'dompurify';
import { WikiMacroReferenceDto } from '../../core/models/wiki.models';
import { renderGfmMarkdown } from '../utils/gfm-markdown.util';

@Component({
  selector: 'oh-gfm-markdown',
  standalone: true,
  imports: [CommonModule],
  template: `
    <div
      class="oh-gfm-body prose-sm max-w-none"
      [innerHTML]="safeHtml()"
      (click)="onHostClick($event)"
    ></div>
  `,
})
export class GfmMarkdownComponent {
  private readonly sanitizer = inject(DomSanitizer);
  private readonly router = inject(Router);

  readonly markdown = input<string>('');
  readonly projectIdentifier = input<string | null>(null);
  readonly wpRefs = input<readonly WikiMacroReferenceDto[]>([]);

  readonly safeHtml = computed<SafeHtml>(() => {
    const html = renderGfmMarkdown(this.markdown(), {
      projectIdentifier: this.projectIdentifier(),
      wpRefs: this.wpRefs(),
    });
    // Defense in depth: the markdown renderer escapes/sanitizes as it
    // builds HTML, and DOMPurify re-sanitizes the result before it is
    // trusted. ADD_ATTR preserves the renderer's own macro/link hooks
    // (work-package reference navigation, code language, link target).
    const clean = DOMPurify.sanitize(html, {
      ADD_ATTR: ['data-wp-id', 'data-project-identifier', 'data-lang', 'target'],
    });
    return this.sanitizer.bypassSecurityTrustHtml(clean);
  });

  onHostClick(event: Event): void {
    const target = event.target as HTMLElement | null;
    const anchor = target?.closest('a[data-wp-id]') as HTMLAnchorElement | null;
    if (!anchor) {
      return;
    }
    const wpIdStr = anchor.getAttribute('data-wp-id');
    const wpId = wpIdStr ? Number(wpIdStr) : NaN;
    if (!Number.isFinite(wpId) || wpId <= 0) {
      return;
    }
    event.preventDefault();
    const projIdent = anchor.getAttribute('data-project-identifier') || this.projectIdentifier();
    if (projIdent) {
      void this.router.navigate(['/projects', projIdent, 'work-packages', 'details', wpId, 'overview']);
    } else {
      void this.router.navigate(['/work-packages', 'details', wpId, 'overview']);
    }
  }
}
