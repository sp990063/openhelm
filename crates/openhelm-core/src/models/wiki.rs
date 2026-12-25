use crate::CoreError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// Normalize a raw wiki page title or slug into a URL-safe, lowercase ASCII slug.
pub fn normalize_wiki_slug(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::validation("Wiki slug cannot be empty"));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err(CoreError::validation(
            "Wiki slug cannot contain path separators or '..'",
        ));
    }

    let mut out = String::with_capacity(trimmed.len());
    let mut prev_dash = false;
    for ch in trimmed.chars() {
        for lc in ch.to_lowercase() {
            if lc.is_ascii_alphanumeric() || lc == '_' {
                out.push(lc);
                prev_dash = false;
            } else if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        }
    }

    let cleaned = out.trim_matches(['-', '_']).to_string();
    if cleaned.is_empty() {
        return Err(CoreError::validation(
            "Wiki slug must contain at least one ASCII alphanumeric character",
        ));
    }
    if cleaned.chars().count() > 200 {
        return Err(CoreError::validation(
            "Wiki slug cannot exceed 200 characters",
        ));
    }
    Ok(cleaned)
}

/// Derive a deterministic, URL-safe ASCII wiki slug from a page title.
/// Falls back to `wiki-<12-hex-sha256>` when the title contains no ASCII alphanumeric characters.
pub fn derive_wiki_slug_from_title(title: &str) -> Result<String, CoreError> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(CoreError::validation("Wiki page title cannot be empty"));
    }
    let cleaned = trimmed.replace(['/', '\\'], "-").replace("..", "-");
    if let Ok(slug) = normalize_wiki_slug(&cleaned) {
        return Ok(slug);
    }
    let mut hasher = Sha256::new();
    hasher.update(trimmed.as_bytes());
    let digest = hex::encode(hasher.finalize());
    Ok(format!("wiki-{}", &digest[..12]))
}

/// Extract distinct Work Package `#1234` macro references from Markdown while skipping
/// fenced code blocks, inline code spans, and URL fragments (`https://...#1234`).
pub fn extract_wp_macro_ids(markdown: &str) -> Vec<i64> {
    const MAX_REFS: usize = 100;
    let mut ids = BTreeSet::new();
    let mut in_fence: Option<(char, usize)> = None;

    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim_start();
        if let Some((fence_ch, fence_len)) = in_fence {
            let count = trimmed.chars().take_while(|&c| c == fence_ch).count();
            if count >= fence_len && trimmed[count..].trim().is_empty() {
                in_fence = None;
            }
            continue;
        }

        if trimmed.starts_with("```") {
            let len = trimmed.chars().take_while(|&c| c == '`').count();
            in_fence = Some(('`', len));
            continue;
        }
        if trimmed.starts_with("~~~") {
            let len = trimmed.chars().take_while(|&c| c == '~').count();
            in_fence = Some(('~', len));
            continue;
        }

        let bytes = raw_line.as_bytes();
        let mut i = 0usize;
        let mut in_inline_code = false;
        let mut inline_ticks = 0usize;

        while i < bytes.len() {
            if bytes[i] == b'`' {
                let mut tick_count = 0usize;
                while i + tick_count < bytes.len() && bytes[i + tick_count] == b'`' {
                    tick_count += 1;
                }
                if !in_inline_code {
                    in_inline_code = true;
                    inline_ticks = tick_count;
                } else if tick_count == inline_ticks {
                    in_inline_code = false;
                    inline_ticks = 0;
                }
                i += tick_count;
                continue;
            }

            if in_inline_code {
                i += 1;
                continue;
            }

            if bytes[i] == b'#' {
                let valid_prefix = if i == 0 {
                    true
                } else {
                    let prev = raw_line[..i].chars().next_back().unwrap_or(' ');
                    !prev.is_alphanumeric() && !matches!(prev, '&' | '/' | '#' | ':')
                };

                // Also skip URL fragments when `://` appears earlier in the current whitespace-delimited token
                let token_start = raw_line[..i]
                    .rfind(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '<' | '"'))
                    .map(|idx| idx + 1)
                    .unwrap_or(0);
                let token_prefix = &raw_line[token_start..i];
                let is_url_fragment =
                    token_prefix.contains("://") || token_prefix.starts_with('/');

                if valid_prefix && !is_url_fragment {
                    let mut j = i + 1;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    if j > i + 1 {
                        let valid_suffix = if j == bytes.len() {
                            true
                        } else {
                            let next = raw_line[j..].chars().next().unwrap_or(' ');
                            !next.is_alphanumeric() && next != '_'
                        };
                        if valid_suffix {
                            if let Ok(id) = raw_line[i + 1..j].parse::<i64>() {
                                if id > 0 {
                                    ids.insert(id);
                                    if ids.len() >= MAX_REFS {
                                        return ids.into_iter().collect();
                                    }
                                }
                            }
                        }
                    }
                    i = j;
                    continue;
                }
            }
            i += 1;
        }
    }

    ids.into_iter().collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum WikiDiffLineKind {
    Context,
    Add,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WikiDiffLine {
    pub kind: WikiDiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WikiDiffHunk {
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    pub header: String,
    pub lines: Vec<WikiDiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WikiUnifiedDiff {
    pub additions: usize,
    pub deletions: usize,
    pub hunks: Vec<WikiDiffHunk>,
    pub unified_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp {
    Equal(usize, usize),
    Remove(usize),
    Add(usize),
}

fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect()
    }
}

/// Clean-room LCS / Myers-style line diff producing unified diff hunks and text.
pub fn compute_unified_diff(
    from_text: &str,
    to_text: &str,
    context_lines: usize,
) -> WikiUnifiedDiff {
    let old_lines = split_lines(from_text);
    let new_lines = split_lines(to_text);
    let n = old_lines.len();
    let m = new_lines.len();

    let mut prefix = 0usize;
    while prefix < n && prefix < m && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix < (n - prefix)
        && suffix < (m - prefix)
        && old_lines[n - 1 - suffix] == new_lines[m - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid = &old_lines[prefix..(n - suffix)];
    let new_mid = &new_lines[prefix..(m - suffix)];
    let mut ops = Vec::with_capacity(n + m);

    for i in 0..prefix {
        ops.push(DiffOp::Equal(i, i));
    }

    let mid_n = old_mid.len();
    let mid_m = new_mid.len();
    if mid_n > 0 && mid_m > 0 && mid_n.saturating_mul(mid_m) <= 250_000 {
        let cols = mid_m + 1;
        let mut dp = vec![0usize; (mid_n + 1) * cols];
        for i in (0..mid_n).rev() {
            for j in (0..mid_m).rev() {
                dp[i * cols + j] = if old_mid[i] == new_mid[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < mid_n && j < mid_m {
            if old_mid[i] == new_mid[j] {
                ops.push(DiffOp::Equal(prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                ops.push(DiffOp::Remove(prefix + i));
                i += 1;
            } else {
                ops.push(DiffOp::Add(prefix + j));
                j += 1;
            }
        }
        while i < mid_n {
            ops.push(DiffOp::Remove(prefix + i));
            i += 1;
        }
        while j < mid_m {
            ops.push(DiffOp::Add(prefix + j));
            j += 1;
        }
    } else {
        for i in 0..mid_n {
            ops.push(DiffOp::Remove(prefix + i));
        }
        for j in 0..mid_m {
            ops.push(DiffOp::Add(prefix + j));
        }
    }

    for k in 0..suffix {
        ops.push(DiffOp::Equal(n - suffix + k, m - suffix + k));
    }

    let mut additions = 0usize;
    let mut deletions = 0usize;
    let all_lines: Vec<WikiDiffLine> = ops
        .iter()
        .map(|op| match *op {
            DiffOp::Equal(oi, ni) => WikiDiffLine {
                kind: WikiDiffLineKind::Context,
                old_line: Some(oi + 1),
                new_line: Some(ni + 1),
                content: old_lines[oi].to_string(),
            },
            DiffOp::Remove(oi) => {
                deletions += 1;
                WikiDiffLine {
                    kind: WikiDiffLineKind::Remove,
                    old_line: Some(oi + 1),
                    new_line: None,
                    content: old_lines[oi].to_string(),
                }
            }
            DiffOp::Add(ni) => {
                additions += 1;
                WikiDiffLine {
                    kind: WikiDiffLineKind::Add,
                    old_line: None,
                    new_line: Some(ni + 1),
                    content: new_lines[ni].to_string(),
                }
            }
        })
        .collect();

    let change_indices: Vec<usize> = all_lines
        .iter()
        .enumerate()
        .filter_map(|(idx, l)| (l.kind != WikiDiffLineKind::Context).then_some(idx))
        .collect();

    let mut hunks = Vec::new();
    let mut unified_lines = Vec::new();
    if !change_indices.is_empty() {
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for idx in change_indices {
            let start = idx.saturating_sub(context_lines);
            let end = (idx + context_lines + 1).min(all_lines.len());
            if let Some((_, last_end)) = ranges.last_mut() {
                if start <= *last_end {
                    *last_end = (*last_end).max(end);
                    continue;
                }
            }
            ranges.push((start, end));
        }

        for (start, end) in ranges {
            let slice = all_lines[start..end].to_vec();
            let old_count = slice
                .iter()
                .filter(|l| l.kind != WikiDiffLineKind::Add)
                .count();
            let new_count = slice
                .iter()
                .filter(|l| l.kind != WikiDiffLineKind::Remove)
                .count();
            let old_start = slice
                .iter()
                .find_map(|l| l.old_line)
                .unwrap_or(1);
            let new_start = slice
                .iter()
                .find_map(|l| l.new_line)
                .unwrap_or(1);
            let header = format!(
                "@@ -{},{} +{},{} @@",
                if old_count == 0 {
                    old_start.saturating_sub(1)
                } else {
                    old_start
                },
                old_count,
                if new_count == 0 {
                    new_start.saturating_sub(1)
                } else {
                    new_start
                },
                new_count
            );
            unified_lines.push(header.clone());
            for l in &slice {
                let prefix_char = match l.kind {
                    WikiDiffLineKind::Context => ' ',
                    WikiDiffLineKind::Add => '+',
                    WikiDiffLineKind::Remove => '-',
                };
                unified_lines.push(format!("{prefix_char}{}", l.content));
            }
            hunks.push(WikiDiffHunk {
                old_start: if old_count == 0 {
                    old_start.saturating_sub(1)
                } else {
                    old_start
                },
                old_count,
                new_start: if new_count == 0 {
                    new_start.saturating_sub(1)
                } else {
                    new_start
                },
                new_count,
                header,
                lines: slice,
            });
        }
    }

    WikiUnifiedDiff {
        additions,
        deletions,
        hunks,
        unified_text: unified_lines.join("\n"),
    }
}
