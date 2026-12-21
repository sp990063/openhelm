import { AttachmentDto } from './work-package.models';

export interface WikiMacroReferenceDto {
  id: number;
  accessible: boolean;
  project_id: number | null;
  project_identifier: string | null;
  subject: string | null;
  type_name: string | null;
  type_color: string | null;
  status_name: string | null;
  status_color: string | null;
  is_closed: boolean | null;
}

export interface WikiPageSummaryDto {
  id: number;
  org_id: number;
  wiki_id: number;
  project_id: number;
  parent_id: number | null;
  title: string;
  slug: string;
  protected: boolean;
  position: number;
  author_id: number;
  author_login: string;
  author_name: string;
  lock_version: number;
  version: number;
  children_count: number;
  created_at: string;
  updated_at: string;
}

export interface WikiPageDetailDto extends WikiPageSummaryDto {
  content: string;
  comment: string | null;
  redirected_from: string | null;
  attachments: AttachmentDto[];
  work_package_refs: WikiMacroReferenceDto[];
}

export interface WikiRevisionDto {
  id: number;
  page_id: number;
  version: number;
  content: string;
  comment: string | null;
  author_id: number;
  author_login: string;
  author_name: string;
  created_at: string;
}

export interface WikiDiffLineDto {
  kind: 'context' | 'add' | 'remove';
  old_line: number | null;
  new_line: number | null;
  content: string;
}

export interface WikiDiffHunkDto {
  old_start: number;
  old_count: number;
  new_start: number;
  new_count: number;
  header: string;
  lines: WikiDiffLineDto[];
}

export interface WikiDiffDto {
  page_id: number;
  from_version: number;
  to_version: number;
  additions: number;
  deletions: number;
  unified_diff: string;
  hunks: WikiDiffHunkDto[];
  from_content: string;
  to_content: string;
}

export interface CreateWikiPageRequest {
  title: string;
  slug?: string | null;
  parent_id?: number | null;
  content: string;
  comment?: string | null;
  protected?: boolean;
  position?: number;
}

export interface UpdateWikiPageRequest {
  title?: string;
  slug?: string;
  parent_id?: number | null;
  content?: string;
  comment?: string | null;
  protected?: boolean;
  position?: number;
  lock_version?: number;
}
