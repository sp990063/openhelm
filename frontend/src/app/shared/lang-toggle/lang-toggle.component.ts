import { Component, ElementRef, HostListener, inject, input, signal } from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';
import { I18nService, SupportedLang } from '../../core/i18n/i18n.service';

@Component({
  selector: 'oh-lang-toggle',
  standalone: true,
  imports: [TranslocoPipe],
  template: `
    <div class="relative inline-block text-left">
      <button
        type="button"
        data-testid="lang-toggle"
        [attr.data-locale]="i18n.lang()"
        [attr.aria-expanded]="open()"
        aria-haspopup="menu"
        [attr.aria-label]="'COMMON.SWITCH_LANGUAGE' | transloco"
        (click)="toggleMenu()"
        (keydown)="onTriggerKeydown($event)"
        [class]="
          variant() === 'header'
            ? 'oh-focus-ring inline-flex items-center gap-1.5 rounded px-2.5 py-1.5 text-xs font-medium text-white hover:bg-white/15 cursor-pointer'
            : 'oh-focus-ring inline-flex items-center gap-1.5 rounded border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 cursor-pointer'
        "
      >
        <i class="pi pi-globe text-xs" aria-hidden="true"></i>
        <span>{{ i18n.lang() === 'zh-HK' ? '繁體中文' : 'English' }}</span>
        <i class="pi pi-chevron-down text-[10px]" aria-hidden="true"></i>
      </button>

      @if (open()) {
        <div
          role="menu"
          class="absolute right-0 z-50 mt-1.5 w-44 origin-top-right rounded-md border border-slate-200 bg-white py-1 shadow-lg"
        >
          <button
            type="button"
            role="menuitem"
            data-testid="lang-option-en"
            (click)="selectLang('en')"
            class="flex w-full items-center justify-between px-3 py-2 text-left text-sm text-slate-700 hover:bg-slate-100 cursor-pointer"
            [class.font-semibold]="i18n.lang() === 'en'"
            [class.text-[#1A67A3]]="i18n.lang() === 'en'"
          >
            <span>English</span>
            @if (i18n.lang() === 'en') {
              <i class="pi pi-check text-xs" aria-hidden="true"></i>
            }
          </button>
          <button
            type="button"
            role="menuitem"
            data-testid="lang-option-zh-HK"
            (click)="selectLang('zh-HK')"
            class="flex w-full items-center justify-between px-3 py-2 text-left text-sm text-slate-700 hover:bg-slate-100 cursor-pointer"
            [class.font-semibold]="i18n.lang() === 'zh-HK'"
            [class.text-[#1A67A3]]="i18n.lang() === 'zh-HK'"
          >
            <span>繁體中文 (zh-HK)</span>
            @if (i18n.lang() === 'zh-HK') {
              <i class="pi pi-check text-xs" aria-hidden="true"></i>
            }
          </button>
        </div>
      }
    </div>
  `,
})
export class LangToggleComponent {
  readonly i18n = inject(I18nService);
  private readonly host = inject(ElementRef<HTMLElement>);

  readonly variant = input<'header' | 'surface'>('header');
  readonly open = signal(false);

  toggleMenu(): void {
    this.open.update((v) => !v);
  }

  selectLang(lang: SupportedLang): void {
    this.i18n.setLang(lang);
    this.open.set(false);
  }

  onTriggerKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      this.open.set(false);
      event.stopPropagation();
    } else if (event.key === 'ArrowDown' && !this.open()) {
      this.open.set(true);
      event.preventDefault();
    }
  }

  @HostListener('document:keydown.escape')
  onEscape(): void {
    if (this.open()) {
      this.open.set(false);
    }
  }

  @HostListener('document:click', ['$event'])
  onDocClick(event: MouseEvent): void {
    if (this.open() && !this.host.nativeElement.contains(event.target as Node)) {
      this.open.set(false);
    }
  }
}
