import { CommonModule } from '@angular/common';
import { Component, computed, inject, OnDestroy, OnInit, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { CheckboxModule } from '@openng/optimus-ui/checkbox';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { SelectModule } from '@openng/optimus-ui/select';
import { TagModule } from '@openng/optimus-ui/tag';
import { TextareaModule } from '@openng/optimus-ui/textarea';
import { catchError, combineLatest, firstValueFrom, of, Subscription } from 'rxjs';
import { AuthStore } from '../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../core/interceptors/error.interceptor';
import { ProjectDto } from '../../core/models/shell.models';
import {
  WikiDiffDto,
  WikiMacroReferenceDto,
  WikiPageDetailDto,
  WikiPageSummaryDto,
  WikiRevisionDto,
} from '../../core/models/wiki.models';
import { AttachmentDto } from '../../core/models/work-package.models';
import { ProjectContextService } from '../../core/services/project-context.service';
import { GfmMarkdownComponent } from '../../shared/components/gfm-markdown.component';
import { ModuleDisabledStateComponent } from '../../shared/components/module-disabled-state.component';
import { NotFoundComponent } from '../errors/not-found.component';
import { WikiApiService } from './services/wiki-api.service';
import { computeVisualLineDiff, VisualDiffRow } from './utils/wiki-diff.util';

interface WikiTreeNode {
  page: WikiPageSummaryDto;
  depth: number;
}

type WikiMode = 'view' | 'edit' | 'create' | 'history';
type EditorViewMode = 'split' | 'write' | 'preview';

@Component({
  selector: 'oh-wiki-page',
  standalone: true,
  imports: [
    CommonModule,
    FormsModule,
    RouterLink,
    TranslocoPipe,
    ButtonModule,
    CheckboxModule,
    InputTextModule,
    TextareaModule,
    SelectModule,
    TagModule,
    GfmMarkdownComponent,
    ModuleDisabledStateComponent,
    NotFoundComponent,
  ],
  template: `
    @if (notFound()) {
      <oh-not-found />
    } @else if (loadingProject()) {
      <div class="rounded-lg border border-slate-200 bg-white p-6 text-sm text-slate-500">
        {{ 'COMMON.LOADING' | transloco }}
      </div>
    } @else if (project() && !wikiEnabled()) {
      <oh-module-disabled-state [project]="project()" moduleKey="NAV.WIKI" />
    } @else if (project()) {
      <div class="flex flex-col gap-4 lg:flex-row">
        <!-- Left Page Tree Sidebar -->
        <aside
          data-testid="wiki-tree"
          class="w-full shrink-0 rounded-lg border border-slate-200 bg-white p-4 lg:w-72"
        >
          <div class="mb-3 flex items-center justify-between gap-2">
            <h2 class="text-sm font-bold text-slate-800">{{ 'WIKI.PAGES_TREE' | transloco }}</h2>
            @if (canEditWiki()) {
              <p-button
                size="small"
                icon="pi pi-plus"
                [label]="'WIKI.NEW_PAGE' | transloco"
                data-testid="wiki-new-page-btn"
                (onClick)="startCreate(null)"
              />
            }
          </div>

          <input
            type="search"
            pInputText
            [ngModel]="treeFilter()"
            (ngModelChange)="treeFilter.set($event)"
            [placeholder]="'COMMON.SEARCH' | transloco"
            class="mb-3 w-full text-xs"
          />

          @if (filteredTreeNodes().length === 0) {
            <p class="text-xs text-slate-500">{{ 'WIKI.NO_PAGES' | transloco }}</p>
          } @else {
            <nav class="space-y-0.5">
              @for (node of filteredTreeNodes(); track node.page.id) {
                <div
                  class="flex items-center justify-between rounded px-2 py-1.5 text-sm"
                  [class.bg-sky-50]="selectedPage()?.id === node.page.id && mode() !== 'create'"
                  [class.font-semibold]="selectedPage()?.id === node.page.id && mode() !== 'create'"
                  [style.padding-left.px]="8 + node.depth * 14"
                >
                  <a
                    [routerLink]="['/projects', project()!.identifier, 'wiki', node.page.slug]"
                    class="min-w-0 flex-1 truncate text-slate-700 no-underline hover:text-[#1A67A3]"
                    [class.text-[#1A67A3]]="selectedPage()?.id === node.page.id && mode() !== 'create'"
                  >
                    {{ node.page.title }}
                  </a>
                  @if (canEditWiki()) {
                    <button
                      type="button"
                      class="ml-1 shrink-0 rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-[#1A67A3]"
                      [title]="'WIKI.NEW_CHILD_PAGE' | transloco"
                      (click)="startCreate(node.page.id)"
                    >
                      <i class="pi pi-plus text-[10px]" aria-hidden="true"></i>
                    </button>
                  }
                </div>
              }
            </nav>
          }
        </aside>

        <!-- Main Wiki Content -->
        <main class="min-w-0 flex-1 space-y-4">
          @if (redirectedFrom()) {
            <div
              data-testid="wiki-redirect-banner"
              class="flex items-center justify-between gap-3 rounded-lg border border-amber-300 bg-amber-50 px-4 py-2.5 text-xs text-amber-900"
            >
              <span>
                {{ 'WIKI.REDIRECT_BANNER' | transloco }}:
                <code class="rounded bg-amber-100 px-1 font-mono">{{ redirectedFrom() }}</code>
              </span>
              <button
                type="button"
                class="text-amber-700 hover:text-amber-900"
                (click)="redirectedFrom.set(null)"
              >
                <i class="pi pi-times text-xs" aria-hidden="true"></i>
              </button>
            </div>
          }

          @if (errorMsg()) {
            <div class="rounded-lg border border-red-200 bg-red-50 px-4 py-2.5 text-xs text-red-700">
              {{ errorMsg() }}
            </div>
          }

          @if (mode() === 'create' || mode() === 'edit') {
            <section
              data-testid="wiki-editor"
              class="rounded-lg border border-slate-200 bg-white p-5 space-y-4"
            >
              <div class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-100 pb-3">
                <h1 class="text-xl font-bold text-slate-900">
                  {{ (mode() === 'create' ? 'WIKI.NEW_PAGE' : 'WIKI.EDIT_PAGE') | transloco }}
                </h1>
                <div class="flex items-center gap-1 rounded border border-slate-200 p-0.5 text-xs">
                  <button
                    type="button"
                    class="rounded px-2.5 py-1"
                    [class.bg-[#1A67A3]]="editorView() === 'write'"
                    [class.text-white]="editorView() === 'write'"
                    (click)="editorView.set('write')"
                  >
                    {{ 'WIKI.WRITE_TAB' | transloco }}
                  </button>
                  <button
                    type="button"
                    class="rounded px-2.5 py-1"
                    [class.bg-[#1A67A3]]="editorView() === 'split'"
                    [class.text-white]="editorView() === 'split'"
                    (click)="editorView.set('split')"
                  >
                    {{ 'WIKI.SPLIT_TAB' | transloco }}
                  </button>
                  <button
                    type="button"
                    class="rounded px-2.5 py-1"
                    [class.bg-[#1A67A3]]="editorView() === 'preview'"
                    [class.text-white]="editorView() === 'preview'"
                    (click)="switchToPreview()"
                  >
                    {{ 'WIKI.PREVIEW_TAB' | transloco }}
                  </button>
                </div>
              </div>

              <div class="grid grid-cols-1 gap-4 md:grid-cols-3">
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-700">
                    {{ 'WIKI.PAGE_TITLE' | transloco }} *
                  </label>
                  <input
                    type="text"
                    pInputText
                    data-testid="wiki-title-input"
                    [ngModel]="formTitle()"
                    (ngModelChange)="onTitleChange($event)"
                    class="w-full"
                  />
                </div>
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-700">
                    {{ 'WIKI.SLUG' | transloco }}
                  </label>
                  <input
                    type="text"
                    pInputText
                    data-testid="wiki-slug-input"
                    [ngModel]="formSlug()"
                    (ngModelChange)="onSlugManualChange($event)"
                    class="w-full font-mono text-sm"
                  />
                </div>
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-700">
                    {{ 'WIKI.PARENT_PAGE' | transloco }}
                  </label>
                  <p-select
                    [options]="parentSelectOptions()"
                    optionLabel="label"
                    optionValue="value"
                    [ngModel]="formParentId()"
                    (ngModelChange)="formParentId.set($event)"
                    styleClass="w-full"
                  />
                </div>
              </div>

              <!-- Markdown toolbar -->
              <div class="flex flex-wrap items-center gap-1.5 rounded border border-slate-200 bg-slate-50 px-2.5 py-1.5">
                <button type="button" class="rounded px-2 py-0.5 text-xs font-bold hover:bg-slate-200" (click)="insertSnippet('**', '**')">B</button>
                <button type="button" class="rounded px-2 py-0.5 text-xs italic hover:bg-slate-200" (click)="insertSnippet('*', '*')">I</button>
                <button type="button" class="rounded px-2 py-0.5 text-xs font-semibold hover:bg-slate-200" (click)="insertSnippet('\n## ', '')">H2</button>
                <button type="button" class="rounded px-2 py-0.5 text-xs font-mono hover:bg-slate-200" (click)="insertSnippet('\`', '\`')">Code</button>
                <button type="button" class="rounded px-2 py-0.5 text-xs hover:bg-slate-200" (click)="insertSnippet('\n| Col A | Col B |\n| --- | --- |\n| Val 1 | Val 2 |\n', '')">Table</button>
                <button
                  type="button"
                  class="rounded bg-sky-100 px-2 py-0.5 text-xs font-medium text-[#1A67A3] hover:bg-sky-200"
                  (click)="insertSnippet('#', '')"
                >
                  {{ 'WIKI.INSERT_WP_LINK' | transloco }}
                </button>
              </div>

              <div
                class="grid gap-4"
                [class.grid-cols-1]="editorView() !== 'split'"
                [class.lg:grid-cols-2]="editorView() === 'split'"
              >
                @if (editorView() === 'write' || editorView() === 'split') {
                  <div>
                    <textarea
                      pTextarea
                      rows="14"
                      data-testid="wiki-content-input"
                      [ngModel]="formContent()"
                      (ngModelChange)="formContent.set($event)"
                      class="w-full font-mono text-sm"
                    ></textarea>
                  </div>
                }
                @if (editorView() === 'preview' || editorView() === 'split') {
                  <div class="min-h-64 rounded border border-slate-200 bg-slate-50/50 p-4">
                    <oh-gfm-markdown
                      [markdown]="formContent()"
                      [projectIdentifier]="project()!.identifier"
                      [wpRefs]="previewRefs()"
                    />
                  </div>
                }
              </div>

              <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-700">
                    {{ 'WIKI.REVISION_COMMENT' | transloco }}
                  </label>
                  <input
                    type="text"
                    pInputText
                    data-testid="wiki-comment-input"
                    [ngModel]="formComment()"
                    (ngModelChange)="formComment.set($event)"
                    class="w-full"
                  />
                </div>
                @if (canProtectWiki()) {
                  <div class="flex items-end pb-2">
                    <label class="inline-flex items-center gap-2 text-xs font-medium text-slate-700">
                      <p-checkbox
                        [binary]="true"
                        [ngModel]="formProtected()"
                        (ngModelChange)="formProtected.set($event)"
                      />
                      <span>{{ 'WIKI.PROTECTED' | transloco }}</span>
                    </label>
                  </div>
                }
              </div>

              <div class="flex items-center justify-end gap-2">
                <p-button
                  severity="secondary"
                  [label]="'COMMON.CANCEL' | transloco"
                  (onClick)="cancelEdit()"
                />
                <p-button
                  data-testid="wiki-save-btn"
                  [loading]="saving()"
                  [disabled]="!formTitle().trim()"
                  [label]="'COMMON.SAVE' | transloco"
                  (onClick)="savePage()"
                />
              </div>
            </section>
          } @else if (mode() === 'history' && selectedPage()) {
            <section class="rounded-lg border border-slate-200 bg-white p-5 space-y-4">
              <div class="flex items-center justify-between gap-2 border-b border-slate-100 pb-3">
                <div>
                  <h1 class="text-xl font-bold text-slate-900">
                    {{ selectedPage()!.title }} — {{ 'WIKI.HISTORY' | transloco }}
                  </h1>
                </div>
                <p-button
                  severity="secondary"
                  size="small"
                  [label]="'WIKI.BACK_TO_PAGE' | transloco"
                  (onClick)="mode.set('view')"
                />
              </div>

              @if (revisions().length === 0) {
                <p class="text-sm text-slate-500">{{ 'COMMON.LOADING' | transloco }}</p>
              } @else {
                <div class="overflow-x-auto">
                  <table class="min-w-full border-collapse text-xs">
                    <thead>
                      <tr class="border-b border-slate-200 bg-slate-50 text-left text-slate-600">
                        <th class="px-3 py-2">{{ 'WIKI.VERSION' | transloco }}</th>
                        <th class="px-3 py-2">{{ 'WIKI.FROM_VERSION' | transloco }}</th>
                        <th class="px-3 py-2">{{ 'WIKI.TO_VERSION' | transloco }}</th>
                        <th class="px-3 py-2">{{ 'COMMON.AUTHOR' | transloco }}</th>
                        <th class="px-3 py-2">{{ 'WIKI.REVISION_COMMENT' | transloco }}</th>
                        <th class="px-3 py-2">{{ 'COMMON.UPDATED_AT' | transloco }}</th>
                      </tr>
                    </thead>
                    <tbody>
                      @for (rev of revisions(); track rev.id) {
                        <tr class="border-b border-slate-100">
                          <td class="px-3 py-2 font-mono font-semibold">v{{ rev.version }}</td>
                          <td class="px-3 py-2">
                            <input
                              type="radio"
                              name="diffFrom"
                              [checked]="diffFromVersion() === rev.version"
                              (change)="diffFromVersion.set(rev.version)"
                            />
                          </td>
                          <td class="px-3 py-2">
                            <input
                              type="radio"
                              name="diffTo"
                              [checked]="diffToVersion() === rev.version"
                              (change)="diffToVersion.set(rev.version)"
                            />
                          </td>
                          <td class="px-3 py-2">{{ rev.author_name || rev.author_login }}</td>
                          <td class="px-3 py-2 text-slate-600">{{ rev.comment || '—' }}</td>
                          <td class="px-3 py-2 text-slate-500">{{ rev.created_at | date: 'short' }}</td>
                        </tr>
                      }
                    </tbody>
                  </table>
                </div>

                <div class="flex justify-end">
                  <p-button
                    size="small"
                    [label]="'WIKI.COMPARE_REVISIONS' | transloco"
                    data-testid="wiki-compare-btn"
                    [disabled]="diffFromVersion() === null || diffToVersion() === null"
                    (onClick)="compareSelectedRevisions()"
                  />
                </div>

                @if (diffRows().length > 0) {
                  <div
                    data-testid="wiki-diff-view"
                    class="overflow-x-auto rounded border border-slate-200 font-mono text-xs"
                  >
                    @if (activeDiffMeta()) {
                      <div class="flex items-center gap-3 border-b border-slate-200 bg-slate-50 px-3 py-2 text-[11px]">
                        <span>v{{ activeDiffMeta()!.from_version }} → v{{ activeDiffMeta()!.to_version }}</span>
                        <span class="text-emerald-700 font-semibold">
                          +{{ activeDiffMeta()!.additions }} {{ 'WIKI.DIFF_ADDED' | transloco }}
                        </span>
                        <span class="text-rose-700 font-semibold">
                          -{{ activeDiffMeta()!.deletions }} {{ 'WIKI.DIFF_REMOVED' | transloco }}
                        </span>
                      </div>
                    }
                    <table class="min-w-full border-collapse">
                      <tbody>
                        @for (row of diffRows(); track $index) {
                          <tr
                            [class.bg-emerald-50]="row.type === 'added'"
                            [class.bg-rose-50]="row.type === 'removed'"
                          >
                            <td class="w-10 select-none border-r border-slate-200 px-2 py-0.5 text-right text-slate-400">
                              {{ row.lineNumberLeft ?? '' }}
                            </td>
                            <td class="w-10 select-none border-r border-slate-200 px-2 py-0.5 text-right text-slate-400">
                              {{ row.lineNumberRight ?? '' }}
                            </td>
                            <td class="w-6 select-none px-1.5 py-0.5 font-bold"
                              [class.text-emerald-700]="row.type === 'added'"
                              [class.text-rose-700]="row.type === 'removed'"
                            >
                              {{ row.type === 'added' ? '+' : row.type === 'removed' ? '-' : ' ' }}
                            </td>
                            <td class="whitespace-pre-wrap px-2 py-0.5 text-slate-800">{{ row.text }}</td>
                          </tr>
                        }
                      </tbody>
                    </table>
                  </div>
                }
              }
            </section>
          } @else if (selectedPage()) {
            <!-- View Mode -->
            <section class="rounded-lg border border-slate-200 bg-white p-5 space-y-4">
              <div class="flex flex-wrap items-start justify-between gap-3 border-b border-slate-100 pb-3">
                <div>
                  <div class="flex flex-wrap items-center gap-2">
                    <h1 class="text-2xl font-bold text-slate-900">{{ selectedPage()!.title }}</h1>
                    <p-tag [value]="'v' + selectedPage()!.version" severity="info" />
                    @if (selectedPage()!.protected) {
                      <p-tag [value]="'WIKI.PROTECTED' | transloco" severity="warn" />
                    }
                  </div>
                  <div class="mt-1 text-xs text-slate-500">
                    <span class="font-mono">/{{ selectedPage()!.slug }}</span>
                    · {{ selectedPage()!.author_name || selectedPage()!.author_login }}
                    · {{ selectedPage()!.updated_at | date: 'short' }}
                  </div>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  <p-button
                    severity="secondary"
                    size="small"
                    icon="pi pi-history"
                    [label]="'WIKI.HISTORY' | transloco"
                    data-testid="wiki-history-btn"
                    (onClick)="openHistory()"
                  />
                  @if (canEditSelectedPage()) {
                    <button
                      type="button"
                      pButton
                      size="small"
                      data-testid="wiki-edit-btn"
                      (click)="startEdit()"
                    >
                      <i class="pi pi-pencil mr-1 text-xs" aria-hidden="true"></i>
                      <span>{{ 'COMMON.EDIT' | transloco }}</span>
                    </button>
                  }
                  @if (canDeleteSelectedPage()) {
                    <p-button
                      severity="danger"
                      size="small"
                      icon="pi pi-trash"
                      [label]="'COMMON.DELETE' | transloco"
                      data-testid="wiki-delete-btn"
                      (onClick)="deleteCurrentPage()"
                    />
                  }
                </div>
              </div>

              <div data-testid="wiki-rendered-content" class="min-h-32">
                <oh-gfm-markdown
                  [markdown]="selectedPage()!.content"
                  [projectIdentifier]="project()!.identifier"
                  [wpRefs]="selectedPage()!.work_package_refs"
                />
              </div>

              <!-- Attachments -->
              <div class="border-t border-slate-100 pt-4 space-y-3">
                <div class="flex items-center justify-between">
                  <h3 class="text-sm font-semibold text-slate-800">
                    {{ 'WIKI.ATTACHMENTS' | transloco }} ({{ selectedPage()!.attachments.length }})
                  </h3>
                  @if (canUploadAttachment()) {
                    <label class="inline-flex cursor-pointer items-center gap-1.5 rounded border border-slate-300 bg-white px-3 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50">
                      <i class="pi pi-upload text-xs" aria-hidden="true"></i>
                      <span>{{ 'WP.UPLOAD_FILE' | transloco }}</span>
                      <input
                        type="file"
                        class="hidden"
                        data-testid="wiki-attachment-input"
                        (change)="onFileSelected($event)"
                      />
                    </label>
                  }
                </div>

                @if (selectedPage()!.attachments.length > 0) {
                  <div class="divide-y divide-slate-100 rounded border border-slate-200">
                    @for (att of selectedPage()!.attachments; track att.id) {
                      <div class="flex items-center justify-between gap-3 px-3 py-2 text-xs">
                        <div class="min-w-0">
                          <div class="font-medium text-slate-800 truncate">{{ att.filename }}</div>
                          <div class="font-mono text-[10px] text-slate-400 truncate">
                            {{ att.filesize }} B · SHA-256: {{ att.sha256 }}
                          </div>
                        </div>
                        <div class="flex shrink-0 items-center gap-2">
                          <button
                            type="button"
                            class="rounded border border-slate-200 px-2 py-1 text-[#1A67A3] hover:bg-sky-50"
                            (click)="downloadAtt(att)"
                          >
                            {{ 'COMMON.DOWNLOAD' | transloco }}
                          </button>
                          @if (canDeleteAttachment()) {
                            <button
                              type="button"
                              class="rounded border border-red-200 px-2 py-1 text-red-600 hover:bg-red-50"
                              (click)="deleteAtt(att)"
                            >
                              {{ 'COMMON.DELETE' | transloco }}
                            </button>
                          }
                        </div>
                      </div>
                    }
                  </div>
                }
              </div>
            </section>
          } @else {
            <section class="rounded-lg border border-slate-200 bg-white p-8 text-center space-y-3">
              <p class="text-sm text-slate-600">{{ 'WIKI.NO_PAGES' | transloco }}</p>
              @if (canEditWiki()) {
                <p-button
                  icon="pi pi-plus"
                  [label]="'WIKI.CREATE_FIRST_PAGE' | transloco"
                  (onClick)="startCreate(null)"
                />
              }
            </section>
          }
        </main>
      </div>
    }
  `,
})
export class WikiPageComponent implements OnInit, OnDestroy {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly wikiApi = inject(WikiApiService);
  private readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);
  private readonly activeTranslations = toSignal(this.transloco.selectTranslation(), {
    initialValue: this.transloco.getTranslation(this.transloco.getActiveLang()),
  });

  readonly project = signal<ProjectDto | null>(null);
  readonly loadingProject = signal(true);
  readonly notFound = signal(false);
  readonly pages = signal<WikiPageSummaryDto[]>([]);
  readonly selectedPage = signal<WikiPageDetailDto | null>(null);
  readonly redirectedFrom = signal<string | null>(null);
  readonly revisions = signal<WikiRevisionDto[]>([]);
  readonly mode = signal<WikiMode>('view');
  readonly editorView = signal<EditorViewMode>('split');
  readonly treeFilter = signal('');
  readonly saving = signal(false);
  readonly errorMsg = signal<string | null>(null);

  // Form state
  readonly formTitle = signal('');
  readonly formSlug = signal('');
  readonly slugManuallyEdited = signal(false);
  readonly formParentId = signal<number | null>(null);
  readonly formContent = signal('');
  readonly formComment = signal('');
  readonly formProtected = signal(false);
  readonly previewRefs = signal<WikiMacroReferenceDto[]>([]);

  // Diff state
  readonly diffFromVersion = signal<number | null>(null);
  readonly diffToVersion = signal<number | null>(null);
  readonly diffRows = signal<VisualDiffRow[]>([]);
  readonly activeDiffMeta = signal<WikiDiffDto | null>(null);

  readonly wikiEnabled = computed(() =>
    Boolean(this.project()?.enabled_modules.includes('wiki')),
  );

  readonly canEditWiki = computed(() => {
    const pid = this.project()?.id;
    return this.auth.isAdmin() || this.projectCtx.hasPermissionForProject(pid, 'edit_wiki_pages');
  });

  readonly canDeleteWiki = computed(() => {
    const pid = this.project()?.id;
    return this.auth.isAdmin() || this.projectCtx.hasPermissionForProject(pid, 'delete_wiki_pages');
  });

  readonly canProtectWiki = computed(() => {
    const pid = this.project()?.id;
    return this.auth.isAdmin() || this.projectCtx.hasPermissionForProject(pid, 'protect_wiki_pages');
  });

  readonly canEditSelectedPage = computed(() => {
    const p = this.selectedPage();
    if (!p || !this.canEditWiki()) {
      return false;
    }
    return !p.protected || this.canProtectWiki();
  });

  readonly canDeleteSelectedPage = computed(() => {
    const p = this.selectedPage();
    if (!p || !this.canDeleteWiki()) {
      return false;
    }
    return !p.protected || this.canProtectWiki();
  });

  readonly canUploadAttachment = computed(() => {
    const pid = this.project()?.id;
    return (
      this.canEditSelectedPage() &&
      (this.auth.isAdmin() || this.projectCtx.hasPermissionForProject(pid, 'add_attachments'))
    );
  });

  readonly canDeleteAttachment = computed(() => {
    const pid = this.project()?.id;
    return (
      this.canEditSelectedPage() &&
      (this.auth.isAdmin() || this.projectCtx.hasPermissionForProject(pid, 'delete_attachments'))
    );
  });

  readonly treeNodes = computed<WikiTreeNode[]>(() => {
    const all = this.pages();
    const byParent = new Map<number | null, WikiPageSummaryDto[]>();
    const ids = new Set(all.map((p) => p.id));
    for (const p of all) {
      const parentKey = p.parent_id && ids.has(p.parent_id) ? p.parent_id : null;
      const arr = byParent.get(parentKey) ?? [];
      arr.push(p);
      byParent.set(parentKey, arr);
    }
    const out: WikiTreeNode[] = [];
    const visit = (parentId: number | null, depth: number): void => {
      for (const item of byParent.get(parentId) ?? []) {
        out.push({ page: item, depth });
        visit(item.id, depth + 1);
      }
    };
    visit(null, 0);
    return out;
  });

  readonly filteredTreeNodes = computed(() => {
    const q = this.treeFilter().trim().toLowerCase();
    const nodes = this.treeNodes();
    if (!q) {
      return nodes;
    }
    return nodes.filter(
      (n) =>
        n.page.title.toLowerCase().includes(q) || n.page.slug.toLowerCase().includes(q),
    );
  });

  readonly parentSelectOptions = computed(() => {
    this.activeTranslations();
    const currentId = this.mode() === 'edit' ? this.selectedPage()?.id : null;
    const excluded = new Set<number>();
    if (currentId) {
      excluded.add(currentId);
      let added = true;
      while (added) {
        added = false;
        for (const p of this.pages()) {
          if (p.parent_id && excluded.has(p.parent_id) && !excluded.has(p.id)) {
            excluded.add(p.id);
            added = true;
          }
        }
      }
    }
    return [
      { label: this.transloco.translate('WIKI.ROOT_PAGE'), value: null as number | null },
      ...this.pages()
        .filter((p) => !excluded.has(p.id))
        .map((p) => ({ label: p.title, value: p.id })),
    ];
  });

  private routeSub?: Subscription;

  ngOnInit(): void {
    this.routeSub = combineLatest([this.route.paramMap]).subscribe(([pm]) => {
      const ident = pm.get('identifier');
      const slug = pm.get('slug');
      if (ident) {
        void this.loadForRoute(ident, slug);
      }
    });
  }

  ngOnDestroy(): void {
    this.routeSub?.unsubscribe();
  }

  onTitleChange(title: string): void {
    this.formTitle.set(title);
    if (this.mode() === 'create' && !this.slugManuallyEdited()) {
      const slug = title
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9_]+/g, '-')
        .replace(/^-+|-+$/g, '');
      this.formSlug.set(slug);
    }
  }

  onSlugManualChange(slug: string): void {
    this.slugManuallyEdited.set(true);
    this.formSlug.set(slug);
  }

  insertSnippet(before: string, after: string): void {
    this.formContent.update((c) => `${c}${before}${after}`);
  }

  async switchToPreview(): Promise<void> {
    this.editorView.set('preview');
    const proj = this.project();
    if (!proj) {
      return;
    }
    const refs = await firstValueFrom(
      this.wikiApi.resolveMacros(proj.identifier, this.formContent()).pipe(catchError(() => of([]))),
    );
    this.previewRefs.set(refs);
  }

  startCreate(parentId: number | null): void {
    this.errorMsg.set(null);
    this.mode.set('create');
    this.formTitle.set('');
    this.formSlug.set('');
    this.slugManuallyEdited.set(false);
    this.formParentId.set(parentId);
    this.formContent.set('');
    this.formComment.set('');
    this.formProtected.set(false);
    this.previewRefs.set([]);
  }

  startEdit(): void {
    const p = this.selectedPage();
    if (!p) {
      return;
    }
    this.errorMsg.set(null);
    this.mode.set('edit');
    this.formTitle.set(p.title);
    this.formSlug.set(p.slug);
    this.slugManuallyEdited.set(true);
    this.formParentId.set(p.parent_id);
    this.formContent.set(p.content);
    this.formComment.set('');
    this.formProtected.set(p.protected);
    this.previewRefs.set(p.work_package_refs);
  }

  cancelEdit(): void {
    this.errorMsg.set(null);
    this.mode.set('view');
  }

  async savePage(): Promise<void> {
    const proj = this.project();
    if (!proj || !this.formTitle().trim()) {
      return;
    }
    this.saving.set(true);
    this.errorMsg.set(null);
    try {
      let saved: WikiPageDetailDto;
      if (this.mode() === 'create') {
        saved = await firstValueFrom(
          this.wikiApi.createPage(proj.identifier, {
            title: this.formTitle().trim(),
            slug: this.formSlug().trim() || undefined,
            parent_id: this.formParentId(),
            content: this.formContent(),
            comment: this.formComment().trim() || undefined,
            protected: this.formProtected(),
          }),
        );
      } else {
        const current = this.selectedPage();
        if (!current) {
          return;
        }
        saved = await firstValueFrom(
          this.wikiApi.updatePage(current.id, {
            title: this.formTitle().trim(),
            slug: this.formSlug().trim() || undefined,
            parent_id: this.formParentId(),
            content: this.formContent(),
            comment: this.formComment().trim() || null,
            protected: this.canProtectWiki() ? this.formProtected() : undefined,
            lock_version: current.lock_version,
          }),
        );
      }
      this.selectedPage.set(saved);
      this.redirectedFrom.set(null);
      this.mode.set('view');
      await this.refreshPageList(proj.identifier);
      void this.router.navigate(['/projects', proj.identifier, 'wiki', saved.slug], {
        replaceUrl: true,
      });
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    } finally {
      this.saving.set(false);
    }
  }

  async deleteCurrentPage(): Promise<void> {
    const proj = this.project();
    const p = this.selectedPage();
    if (!proj || !p) {
      return;
    }
    try {
      await firstValueFrom(this.wikiApi.deletePage(p.id));
      this.selectedPage.set(null);
      await this.refreshPageList(proj.identifier);
      const next = this.pages()[0];
      if (next) {
        void this.router.navigate(['/projects', proj.identifier, 'wiki', next.slug]);
      } else {
        void this.router.navigate(['/projects', proj.identifier, 'wiki']);
      }
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  async openHistory(): Promise<void> {
    const p = this.selectedPage();
    if (!p) {
      return;
    }
    this.mode.set('history');
    this.diffRows.set([]);
    this.activeDiffMeta.set(null);
    const revs = await firstValueFrom(
      this.wikiApi.listRevisions(p.id).pipe(catchError(() => of([]))),
    );
    this.revisions.set(revs);
    if (revs.length >= 2) {
      this.diffToVersion.set(revs[0].version);
      this.diffFromVersion.set(revs[1].version);
      await this.compareSelectedRevisions();
    } else if (revs.length === 1) {
      this.diffToVersion.set(revs[0].version);
      this.diffFromVersion.set(revs[0].version);
    }
  }

  async compareSelectedRevisions(): Promise<void> {
    const p = this.selectedPage();
    const fromV = this.diffFromVersion();
    const toV = this.diffToVersion();
    if (!p || fromV === null || toV === null) {
      return;
    }
    try {
      const diff = await firstValueFrom(this.wikiApi.getDiff(p.id, fromV, toV));
      this.activeDiffMeta.set(diff);
      this.diffRows.set(computeVisualLineDiff(diff.from_content, diff.to_content));
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  async onFileSelected(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    const p = this.selectedPage();
    if (!file || !p) {
      return;
    }
    input.value = '';
    try {
      const att = await firstValueFrom(this.wikiApi.uploadAttachment(p.id, file));
      this.selectedPage.update((curr) =>
        curr ? { ...curr, attachments: [...curr.attachments, att] } : curr,
      );
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  async downloadAtt(att: AttachmentDto): Promise<void> {
    try {
      const blob = await firstValueFrom(this.wikiApi.downloadAttachment(att.id));
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = att.filename;
      a.click();
      URL.revokeObjectURL(url);
    } catch (err) {
      this.errorMsg.set(extractApiErrorMessage(err));
    }
  }

  async deleteAtt(att: AttachmentDto): Promise<void> {
    const p = this.selectedPage();
    if (!p) {
      return;
    }
    try {
      await firstValueFrom(this.wikiApi.deleteAttachment(p.id, att.id));
      this.selectedPage.update((curr) =>
        curr
          ? { ...curr, attachments: curr.attachments.filter((a) => a.id !== att.id) }
          : curr,
      );
    } catch (err) {
      this.messageService.add({
        severity: 'error',
        summary: extractApiErrorMessage(err),
      });
    }
  }

  private async refreshPageList(identifier: string): Promise<WikiPageSummaryDto[]> {
    const list = await firstValueFrom(
      this.wikiApi.listPages(identifier).pipe(catchError(() => of<WikiPageSummaryDto[]>([]))),
    );
    this.pages.set(list);
    return list;
  }

  private async loadForRoute(identifier: string, slug: string | null): Promise<void> {
    this.loadingProject.set(true);
    this.notFound.set(false);
    this.errorMsg.set(null);
    this.redirectedFrom.set(null);
    try {
      const proj = await this.projectCtx.loadProject(identifier, false);
      if (!proj) {
        this.project.set(null);
        this.notFound.set(true);
        return;
      }
      this.project.set(proj);
      if (!proj.enabled_modules.includes('wiki')) {
        return;
      }

      const list = await this.refreshPageList(proj.identifier);
      const targetSlug = slug ?? list[0]?.slug ?? null;
      if (!targetSlug) {
        this.selectedPage.set(null);
        return;
      }

      const detail = await firstValueFrom(
        this.wikiApi.getPageBySlug(proj.identifier, targetSlug).pipe(catchError(() => of(null))),
      );
      this.selectedPage.set(detail);
      this.redirectedFrom.set(detail?.redirected_from ?? null);
      this.mode.set('view');
    } finally {
      this.loadingProject.set(false);
    }
  }
}
