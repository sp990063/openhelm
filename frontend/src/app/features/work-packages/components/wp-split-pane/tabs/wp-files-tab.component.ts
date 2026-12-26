import { CommonModule } from '@angular/common';
import { Component, computed, inject, Input, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';
import { MessageService } from '@openng/optimus-ui/api';
import { ButtonModule } from '@openng/optimus-ui/button';
import { InputTextModule } from '@openng/optimus-ui/inputtext';
import { firstValueFrom } from 'rxjs';
import { AuthStore } from '../../../../../core/auth/auth.store';
import { extractApiErrorMessage } from '../../../../../core/interceptors/error.interceptor';
import { AttachmentDto, WorkPackageDetailResponse } from '../../../../../core/models/work-package.models';
import { ProjectContextService } from '../../../../../core/services/project-context.service';
import { WpApiService } from '../../../services/wp-api.service';
import { WpWorkspaceStore } from '../../../state/wp-workspace.store';

@Component({
  selector: 'oh-wp-files-tab',
  standalone: true,
  imports: [CommonModule, FormsModule, TranslocoPipe, ButtonModule, InputTextModule],
  template: `
    @if (wp) {
      <div class="space-y-4">
        @if (canUpload()) {
          <div class="space-y-2 rounded-lg border border-slate-200 bg-slate-50 p-3">
            <div class="flex flex-wrap items-center gap-2">
              <input
                type="file"
                (change)="onFileSelected($event)"
                class="text-xs text-slate-700 file:mr-2 file:rounded file:border-0 file:bg-[#1A67A3] file:px-3 file:py-1.5 file:text-xs file:font-medium file:text-white"
              />
              <input
                type="text"
                pInputText
                [ngModel]="description()"
                (ngModelChange)="description.set($event)"
                [placeholder]="'COMMON.DESCRIPTION' | transloco"
                class="flex-1 min-w-[140px] text-xs"
              />
              <p-button
                [label]="'WP.UPLOAD_FILE' | transloco"
                icon="pi pi-upload"
                size="small"
                [loading]="uploading()"
                [disabled]="!selectedFile()"
                (onClick)="upload()"
              />
            </div>
          </div>
        }

        <div class="space-y-2">
          @for (att of wp.attachments; track att.id) {
            <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white p-3 text-sm">
              <div class="min-w-0">
                <div class="font-medium text-slate-900 truncate">{{ att.filename }}</div>
                <div class="text-xs text-slate-500">
                  {{ formatBytes(att.filesize) }} · {{ att.content_type }} · SHA-256: {{ att.sha256.slice(0, 12) }}…
                </div>
                @if (att.description) {
                  <div class="mt-0.5 text-xs text-slate-600">{{ att.description }}</div>
                }
              </div>
              <div class="flex items-center gap-1">
                <p-button
                  [label]="'WP.DOWNLOAD' | transloco"
                  icon="pi pi-download"
                  [text]="true"
                  size="small"
                  (onClick)="download(att)"
                />
                @if (canDelete()) {
                  <p-button
                    icon="pi pi-trash"
                    [text]="true"
                    severity="danger"
                    size="small"
                    (onClick)="deleteAttachment(att)"
                  />
                }
              </div>
            </div>
          } @empty {
            <p class="text-sm text-slate-500">{{ 'COMMON.NO_DATA' | transloco }}</p>
          }
        </div>
      </div>
    }
  `,
})
export class WpFilesTabComponent {
  private readonly wpApi = inject(WpApiService);
  private readonly store = inject(WpWorkspaceStore);
  private readonly projectCtx = inject(ProjectContextService);
  private readonly auth = inject(AuthStore);
  private readonly messageService = inject(MessageService);
  private readonly transloco = inject(TranslocoService);

  @Input() wp: WorkPackageDetailResponse | null = null;

  readonly selectedFile = signal<File | null>(null);
  readonly description = signal('');
  readonly uploading = signal(false);

  readonly canUpload = computed(
    () => this.auth.isAdmin() || this.projectCtx.hasPermission('add_attachments'),
  );
  readonly canDelete = computed(
    () => this.auth.isAdmin() || this.projectCtx.hasPermission('delete_attachments'),
  );

  onFileSelected(event: Event): void {
    const input = event.target as HTMLInputElement;
    this.selectedFile.set(input.files?.[0] ?? null);
  }

  formatBytes(bytes: number): string {
    if (bytes < 1024) {
      return `${bytes} B`;
    }
    if (bytes < 1024 * 1024) {
      return `${(bytes / 1024).toFixed(1)} KB`;
    }
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  async upload(): Promise<void> {
    const file = this.selectedFile();
    if (!this.wp || !file || this.uploading()) {
      return;
    }
    this.uploading.set(true);
    try {
      await firstValueFrom(this.wpApi.uploadAttachment(this.wp.id, file, this.description()));
      this.selectedFile.set(null);
      this.description.set('');
      await this.store.loadDetail(this.wp.id);
    } catch (err) {
      this.toastError(err);
    } finally {
      this.uploading.set(false);
    }
  }

  async download(att: AttachmentDto): Promise<void> {
    let url: string | null = null;
    try {
      const blob = await firstValueFrom(this.wpApi.downloadAttachment(att.id));
      url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = att.filename;
      a.click();
    } catch (err) {
      this.toastError(err);
    } finally {
      if (url) {
        const revokeTarget = url;
        setTimeout(() => URL.revokeObjectURL(revokeTarget), 100);
      }
    }
  }

  async deleteAttachment(att: AttachmentDto): Promise<void> {
    if (!this.wp) {
      return;
    }
    try {
      await firstValueFrom(this.wpApi.deleteAttachment(this.wp.id, att.id));
      await this.store.loadDetail(this.wp.id);
    } catch (err) {
      this.toastError(err);
    }
  }

  private toastError(err: unknown): void {
    this.messageService.add({
      severity: 'error',
      summary: this.transloco.translate('ERRORS.UNEXPECTED'),
      detail: extractApiErrorMessage(err),
    });
  }
}
