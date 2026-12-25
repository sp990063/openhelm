import { WikiMacroReferenceDto } from '../../core/models/wiki.models';

export function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export function sanitizeHexColor(raw: string | null | undefined, fallback = '#64748b'): string {
  const trimmed = (raw ?? '').trim();
  return /^#[0-9a-fA-F]{3,8}$/.test(trimmed) ? trimmed : fallback;
}

export function sanitizeLinkUrl(rawUrl: string): string | null {
  const trimmed = rawUrl.trim();
  if (!trimmed || trimmed.startsWith('//')) {
    return null;
  }
  const lower = trimmed.toLowerCase();
  if (
    lower.startsWith('http://') ||
    lower.startsWith('https://') ||
    lower.startsWith('/') ||
    lower.startsWith('#')
  ) {
    return trimmed;
  }
  return null;
}

export interface GfmRenderOptions {
  projectIdentifier?: string | null;
  wpRefs?: readonly WikiMacroReferenceDto[];
}

function renderWpMacroToken(
  id: number,
  opts: GfmRenderOptions,
  refMap: Map<number, WikiMacroReferenceDto>,
): string {
  const ref = refMap.get(id);
  const targetProject = ref?.accessible && ref.project_identifier
    ? ref.project_identifier
    : opts.projectIdentifier;

  if (ref && !ref.accessible) {
    return `<span class="oh-wp-macro-inaccessible inline-flex items-center rounded bg-slate-100 px-1.5 py-0.5 font-mono text-xs text-slate-500">#${id}</span>`;
  }

  const href = targetProject
    ? `/projects/${encodeURIComponent(targetProject)}/work-packages/details/${id}/overview`
    : `/work-packages/details/${id}/overview`;

  const label = ref?.accessible && ref.subject
    ? `#${id} ${escapeHtml(ref.subject)}`
    : `#${id}`;
  const statusChip = ref?.accessible && ref.status_name
    ? ` <span class="ml-1 rounded px-1 py-0.2 text-[10px] font-medium text-white" style="background-color:${sanitizeHexColor(ref.status_color)}">${escapeHtml(ref.status_name)}</span>`
    : '';

  return `<a class="oh-wp-macro-link inline-flex items-center rounded bg-sky-50 px-1.5 py-0.5 font-medium text-[#1A67A3] no-underline hover:bg-sky-100 hover:underline" data-wp-id="${id}" data-project-identifier="${escapeHtml(targetProject ?? '')}" href="${escapeHtml(href)}">${label}${statusChip}</a>`;
}

function renderInlineSegment(
  rawSegment: string,
  opts: GfmRenderOptions,
  refMap: Map<number, WikiMacroReferenceDto>,
): string {
  // Tokenize Markdown links [text](url) first so URLs aren't broken by formatting/macros
  const linkPlaceholders: string[] = [];
  let text = rawSegment.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_m, label: string, url: string) => {
    const safeUrl = sanitizeLinkUrl(url);
    const token = `\x00LINK_${linkPlaceholders.length}\x00`;
    if (safeUrl) {
      linkPlaceholders.push(
        `<a href="${escapeHtml(safeUrl)}" class="text-[#1A67A3] underline hover:text-[#155689]" target="_blank" rel="noopener noreferrer">${escapeHtml(label)}</a>`,
      );
    } else {
      linkPlaceholders.push(escapeHtml(label));
    }
    return token;
  });

  text = escapeHtml(text);

  // Replace #1234 WP macros outside URLs/links
  text = text.replace(/(^|[\s(\[:,;])#(\d+)(?=$|[\s)\],.;:!?])/g, (_m, prefix: string, digits: string) => {
    const id = Number(digits);
    if (!Number.isFinite(id) || id <= 0) {
      return `${prefix}#${digits}`;
    }
    return `${prefix}${renderWpMacroToken(id, opts, refMap)}`;
  });

  // Bold, italic, strikethrough
  text = text.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  text = text.replace(/~~([^~]+)~~/g, '<del>$1</del>');
  text = text.replace(/(^|[^*])\*([^*]+)\*(?!\*)/g, '$1<em>$2</em>');

  // Restore links
  text = text.replace(/\x00LINK_(\d+)\x00/g, (_m, idx: string) => linkPlaceholders[Number(idx)] ?? '');
  return text;
}

function renderInline(
  raw: string,
  opts: GfmRenderOptions,
  refMap: Map<number, WikiMacroReferenceDto>,
): string {
  const parts: string[] = [];
  let i = 0;
  while (i < raw.length) {
    const tickIdx = raw.indexOf('`', i);
    if (tickIdx === -1) {
      parts.push(renderInlineSegment(raw.slice(i), opts, refMap));
      break;
    }
    if (tickIdx > i) {
      parts.push(renderInlineSegment(raw.slice(i, tickIdx), opts, refMap));
    }
    let tickCount = 0;
    while (tickIdx + tickCount < raw.length && raw[tickIdx + tickCount] === '`') {
      tickCount++;
    }
    const closeMarker = '`'.repeat(tickCount);
    const closeIdx = raw.indexOf(closeMarker, tickIdx + tickCount);
    if (closeIdx === -1) {
      parts.push(renderInlineSegment(raw.slice(tickIdx), opts, refMap));
      break;
    }
    const codeContent = raw.slice(tickIdx + tickCount, closeIdx);
    parts.push(
      `<code class="rounded bg-slate-100 px-1 py-0.5 font-mono text-[0.85em] text-slate-800">${escapeHtml(codeContent)}</code>`,
    );
    i = closeIdx + tickCount;
  }
  return parts.join('');
}

function isTableSeparator(line: string): boolean {
  const trimmed = line.trim();
  if (!trimmed.includes('|')) {
    return false;
  }
  const cells = trimmed
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((c) => c.trim());
  return cells.length > 0 && cells.every((c) => /^:?-{3,}:?$/.test(c));
}

function splitTableRow(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((c) => c.trim());
}

export function renderGfmMarkdown(markdown: string, opts: GfmRenderOptions = {}): string {
  if (!markdown || !markdown.trim()) {
    return '';
  }

  const refMap = new Map<number, WikiMacroReferenceDto>();
  for (const r of opts.wpRefs ?? []) {
    refMap.set(r.id, r);
  }

  const lines = markdown.replace(/\r\n/g, '\n').split('\n');
  const html: string[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i++;
      continue;
    }

    // Fenced code block
    const fenceMatch = /^(```+|~~~+)(.*)$/.exec(trimmed);
    if (fenceMatch) {
      const fence = fenceMatch[1];
      const lang = fenceMatch[2].trim();
      const codeLines: string[] = [];
      i++;
      while (i < lines.length) {
        if (lines[i].trim().startsWith(fence[0].repeat(fence.length))) {
          i++;
          break;
        }
        codeLines.push(lines[i]);
        i++;
      }
      const langAttr = lang ? ` data-lang="${escapeHtml(lang)}"` : '';
      html.push(
        `<pre class="my-3 overflow-x-auto rounded bg-slate-900 p-3 text-xs text-slate-100"><code${langAttr}>${escapeHtml(codeLines.join('\n'))}</code></pre>`,
      );
      continue;
    }

    // Heading
    const headingMatch = /^(#{1,6})\s+(.*)$/.exec(trimmed);
    if (headingMatch) {
      const level = headingMatch[1].length;
      const sizes = [
        'text-2xl font-bold mt-4 mb-2',
        'text-xl font-bold mt-4 mb-2',
        'text-lg font-semibold mt-3 mb-1.5',
        'text-base font-semibold mt-3 mb-1',
        'text-sm font-semibold mt-2 mb-1',
        'text-xs font-semibold uppercase tracking-wide mt-2 mb-1',
      ];
      html.push(
        `<h${level} class="${sizes[level - 1]} text-slate-900">${renderInline(headingMatch[2], opts, refMap)}</h${level}>`,
      );
      i++;
      continue;
    }

    // Horizontal rule
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      html.push('<hr class="my-4 border-slate-200" />');
      i++;
      continue;
    }

    // Blockquote
    if (trimmed.startsWith('>')) {
      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith('>')) {
        quoteLines.push(lines[i].trim().replace(/^>\s?/, ''));
        i++;
      }
      html.push(
        `<blockquote class="my-3 border-l-4 border-[#1A67A3] bg-slate-50 px-3 py-2 text-sm text-slate-700">${quoteLines.map((ql) => renderInline(ql, opts, refMap)).join('<br />')}</blockquote>`,
      );
      continue;
    }

    // GFM table
    if (line.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      const headers = splitTableRow(line);
      i += 2;
      const bodyRows: string[][] = [];
      while (i < lines.length && lines[i].trim().includes('|') && lines[i].trim() !== '') {
        bodyRows.push(splitTableRow(lines[i]));
        i++;
      }
      const thead = `<thead><tr class="border-b border-slate-200 bg-slate-50">${headers.map((h) => `<th class="px-3 py-1.5 text-left text-xs font-semibold text-slate-700">${renderInline(h, opts, refMap)}</th>`).join('')}</tr></thead>`;
      const tbody = `<tbody>${bodyRows.map((row) => `<tr class="border-b border-slate-100">${headers.map((_, idx) => `<td class="px-3 py-1.5 text-sm text-slate-700">${renderInline(row[idx] ?? '', opts, refMap)}</td>`).join('')}</tr>`).join('')}</tbody>`;
      html.push(
        `<div class="my-3 overflow-x-auto"><table class="min-w-full border-collapse rounded border border-slate-200">${thead}${tbody}</table></div>`,
      );
      continue;
    }

    // Unordered / Task list
    if (/^[-*+]\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^[-*+]\s+/.test(lines[i].trim())) {
        const itemText = lines[i].trim().replace(/^[-*+]\s+/, '');
        const taskMatch = /^\[([ xX])\]\s+(.*)$/.exec(itemText);
        if (taskMatch) {
          const checked = taskMatch[1].toLowerCase() === 'x';
          items.push(
            `<li class="flex items-start gap-2 list-none"><input type="checkbox" disabled ${checked ? 'checked' : ''} class="mt-1" /><span>${renderInline(taskMatch[2], opts, refMap)}</span></li>`,
          );
        } else {
          items.push(`<li>${renderInline(itemText, opts, refMap)}</li>`);
        }
        i++;
      }
      html.push(`<ul class="my-2 list-disc space-y-1 pl-6 text-sm text-slate-700">${items.join('')}</ul>`);
      continue;
    }

    // Ordered list
    if (/^\d+\.\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
        const itemText = lines[i].trim().replace(/^\d+\.\s+/, '');
        items.push(`<li>${renderInline(itemText, opts, refMap)}</li>`);
        i++;
      }
      html.push(`<ol class="my-2 list-decimal space-y-1 pl-6 text-sm text-slate-700">${items.join('')}</ol>`);
      continue;
    }

    // Paragraph
    const paraLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() !== '' &&
      !/^(#{1,6}\s+|```|~~~|>|[-*+]\s+|\d+\.\s+|(-{3,}|\*{3,}|_{3,})$)/.test(lines[i].trim())
    ) {
      paraLines.push(lines[i].trim());
      i++;
    }
    html.push(
      `<p class="my-2 text-sm leading-relaxed text-slate-700">${paraLines.map((pl) => renderInline(pl, opts, refMap)).join(' ')}</p>`,
    );
  }

  return html.join('\n');
}
