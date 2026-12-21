import { inject, Injectable } from '@angular/core';
import { Observable } from 'rxjs';
import {
  CreateWikiPageRequest,
  UpdateWikiPageRequest,
  WikiDiffDto,
  WikiMacroReferenceDto,
  WikiPageDetailDto,
  WikiPageSummaryDto,
  WikiRevisionDto,
} from '../../../core/models/wiki.models';
import { AttachmentDto } from '../../../core/models/work-package.models';
import { ApiClientService } from '../../../core/services/api-client.service';

@Injectable({ providedIn: 'root' })
export class WikiApiService {
  private readonly api = inject(ApiClientService);

  listPages(projectIdOrIdent: string | number, q?: string): Observable<WikiPageSummaryDto[]> {
    return this.api.get<WikiPageSummaryDto[]>(
      `/projects/${encodeURIComponent(String(projectIdOrIdent))}/wiki/pages`,
      q ? { q } : undefined,
    );
  }

  getPageBySlug(projectIdOrIdent: string | number, slug: string): Observable<WikiPageDetailDto> {
    return this.api.get<WikiPageDetailDto>(
      `/projects/${encodeURIComponent(String(projectIdOrIdent))}/wiki/pages/${encodeURIComponent(slug)}`,
    );
  }

  getPageById(pageId: number): Observable<WikiPageDetailDto> {
    return this.api.get<WikiPageDetailDto>(`/wiki-pages/${pageId}`);
  }

  createPage(
    projectIdOrIdent: string | number,
    payload: CreateWikiPageRequest,
  ): Observable<WikiPageDetailDto> {
    return this.api.post<WikiPageDetailDto>(
      `/projects/${encodeURIComponent(String(projectIdOrIdent))}/wiki/pages`,
      payload,
    );
  }

  updatePage(pageId: number, payload: UpdateWikiPageRequest): Observable<WikiPageDetailDto> {
    return this.api.patch<WikiPageDetailDto>(`/wiki-pages/${pageId}`, payload);
  }

  deletePage(pageId: number): Observable<void> {
    return this.api.delete<void>(`/wiki-pages/${pageId}`);
  }

  listRevisions(pageId: number): Observable<WikiRevisionDto[]> {
    return this.api.get<WikiRevisionDto[]>(`/wiki-pages/${pageId}/revisions`);
  }

  getDiff(pageId: number, fromVersion: number, toVersion: number): Observable<WikiDiffDto> {
    return this.api.get<WikiDiffDto>(`/wiki-pages/${pageId}/diff`, {
      from: fromVersion,
      to: toVersion,
    });
  }

  resolveMacros(
    projectIdOrIdent: string | number,
    text: string,
  ): Observable<WikiMacroReferenceDto[]> {
    return this.api.get<WikiMacroReferenceDto[]>(
      `/projects/${encodeURIComponent(String(projectIdOrIdent))}/wiki/resolve-macros`,
      { text },
    );
  }

  listAttachments(pageId: number): Observable<AttachmentDto[]> {
    return this.api.get<AttachmentDto[]>(`/wiki-pages/${pageId}/attachments`);
  }

  uploadAttachment(pageId: number, file: File, description?: string): Observable<AttachmentDto> {
    const fd = new FormData();
    fd.append('file', file, file.name);
    if (description) {
      fd.append('description', description);
    }
    return this.api.postFormData<AttachmentDto>(`/wiki-pages/${pageId}/attachments`, fd);
  }

  downloadAttachment(attachmentId: number): Observable<Blob> {
    return this.api.getBlob(`/attachments/${attachmentId}/download`);
  }

  deleteAttachment(pageId: number, attachmentId: number): Observable<void> {
    return this.api.delete<void>(`/wiki-pages/${pageId}/attachments/${attachmentId}`);
  }
}
