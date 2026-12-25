import { renderGfmMarkdown, sanitizeHexColor, sanitizeLinkUrl } from './gfm-markdown.util';

describe('renderGfmMarkdown', () => {
  it('renders GFM headings, bold, task lists, tables, and fenced code blocks', () => {
    const md = [
      '# Title',
      '',
      '**Bold** and *italic* and `inline #123`',
      '',
      '- [x] Done task',
      '- [ ] Open task',
      '',
      '| Col A | Col B |',
      '| --- | --- |',
      '| 1 | 2 |',
      '',
      '```ts',
      'const x = "#999";',
      '```',
    ].join('\n');

    const html = renderGfmMarkdown(md, { projectIdentifier: 'alpha' });
    expect(html).toContain('<h1');
    expect(html).toContain('<strong>Bold</strong>');
    expect(html).toContain('<em>italic</em>');
    expect(html).toContain('<table');
    expect(html).toContain('type="checkbox"');
    expect(html).not.toContain('data-wp-id="123"');
    expect(html).not.toContain('data-wp-id="999"');
  });

  it('sanitizes XSS tags and dangerous link schemes while converting #1234 macros', () => {
    const md = '<script>alert(1)</script> [bad](javascript:alert(1)) See #42 and #99';
    const html = renderGfmMarkdown(md, {
      projectIdentifier: 'alpha',
      wpRefs: [
        {
          id: 42,
          accessible: true,
          project_id: 1,
          project_identifier: 'alpha',
          subject: 'Fix login',
          type_name: 'Bug',
          type_color: '#C92A2A',
          status_name: 'New',
          status_color: '#1098AD',
          is_closed: false,
        },
        {
          id: 99,
          accessible: false,
          project_id: null,
          project_identifier: null,
          subject: null,
          type_name: null,
          type_color: null,
          status_name: null,
          status_color: null,
          is_closed: null,
        },
      ],
    });

    expect(html).not.toContain('<script>');
    expect(html).not.toContain('javascript:');
    expect(html).toContain('data-wp-id="42"');
    expect(html).toContain('#42 Fix login');
    expect(html).toContain('oh-wp-macro-inaccessible');
    expect(html).not.toContain('data-wp-id="99"');
  });

  it('rejects protocol-relative // URLs in sanitizeLinkUrl and markdown links', () => {
    expect(sanitizeLinkUrl('//evil.example')).toBeNull();
    expect(sanitizeLinkUrl('  //evil.example/path  ')).toBeNull();
    expect(sanitizeLinkUrl('/projects/alpha')).toBe('/projects/alpha');

    const html = renderGfmMarkdown('[bad](//evil.example) [ok](/projects/alpha)', {
      projectIdentifier: 'alpha',
    });
    expect(html).not.toContain('//evil.example');
    expect(html).toContain('href="/projects/alpha"');
  });

  it('T5-SEC-03: rejects CSS injection in wpRef status_color and falls back to #64748b', () => {
    expect(sanitizeHexColor('#fff;background-image:url(https://evil.example)')).toBe('#64748b');
    expect(sanitizeHexColor('red;position:fixed')).toBe('#64748b');
    expect(sanitizeHexColor('#1098AD')).toBe('#1098AD');

    const html = renderGfmMarkdown('#42', {
      projectIdentifier: 'alpha',
      wpRefs: [
        {
          id: 42,
          accessible: true,
          project_id: 1,
          project_identifier: 'alpha',
          subject: 'CSS injection probe',
          type_name: 'Bug',
          type_color: '#C92A2A',
          status_name: 'Open',
          status_color: '#fff;background-image:url(https://evil.example)',
          is_closed: false,
        },
      ],
    });

    expect(html).not.toContain('background-image');
    expect(html).not.toContain('evil.example');
    expect(html).toContain('style="background-color:#64748b"');
  });
});
