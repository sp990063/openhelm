use crate::report::{AttachmentsAudit, MissingAttachment};
use anyhow::{bail, Context};
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Debug, Clone)]
pub struct SourceAttachmentSpec {
    pub id: i64,
    pub container_id: i64,
    pub filename: String,
    pub disk_filename: String,
    pub file_col: Option<String>,
    pub filesize: i64,
}

pub fn validate_source_files_dir(source_files: &Path) -> anyhow::Result<()> {
    if !source_files.exists() {
        bail!(
            "Source files directory does not exist: {}",
            source_files.display()
        );
    }
    if !source_files.is_dir() {
        bail!(
            "Source files path is not a directory: {}",
            source_files.display()
        );
    }
    Ok(())
}

fn is_safe_single_component_or_rel(candidate: &str) -> bool {
    let p = Path::new(candidate);
    if p.is_absolute() {
        return false;
    }
    let mut count = 0;
    for comp in p.components() {
        match comp {
            Component::Normal(_) => count += 1,
            _ => return false,
        }
    }
    count > 0
}

pub fn resolve_source_attachment_path(
    source_files: &Path,
    spec: &SourceAttachmentSpec,
) -> (Option<PathBuf>, String) {
    let mut candidates = Vec::new();

    if let Some(f) = spec.file_col.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if is_safe_single_component_or_rel(f) {
            candidates.push(
                source_files
                    .join("attachment")
                    .join("file")
                    .join(spec.id.to_string())
                    .join(f),
            );
        }
    }
    let disk_fn = spec.disk_filename.trim();
    if !disk_fn.is_empty() && is_safe_single_component_or_rel(disk_fn) {
        candidates.push(
            source_files
                .join("attachment")
                .join("file")
                .join(spec.id.to_string())
                .join(disk_fn),
        );
        candidates.push(source_files.join(disk_fn));
    }
    let fn_trimmed = spec.filename.trim();
    if !fn_trimmed.is_empty() && is_safe_single_component_or_rel(fn_trimmed) {
        candidates.push(
            source_files
                .join("attachment")
                .join("file")
                .join(spec.id.to_string())
                .join(fn_trimmed),
        );
    }

    let expected = candidates
        .first()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| {
            source_files
                .join("attachment")
                .join("file")
                .join(spec.id.to_string())
                .join(&spec.filename)
                .display()
                .to_string()
        });

    for cand in candidates {
        if cand.is_file() {
            return (Some(cand), expected);
        }
    }

    (None, expected)
}

pub async fn probe_source_attachments(
    source_files: &Path,
    specs: &[SourceAttachmentSpec],
) -> AttachmentsAudit {
    let mut audit = AttachmentsAudit::default();
    for spec in specs {
        audit.checked += 1;
        let (found, expected_path) = resolve_source_attachment_path(source_files, spec);
        match found {
            Some(path) => match tokio::fs::metadata(&path).await {
                Ok(meta) if meta.is_file() => {
                    if spec.filesize > 0 && meta.len() != spec.filesize as u64 {
                        audit.size_mismatches += 1;
                    }
                }
                Ok(_) => {
                    audit.missing_on_disk += 1;
                    audit.missing_files.push(MissingAttachment {
                        id: spec.id,
                        container_id: spec.container_id,
                        filename: spec.filename.clone(),
                        expected_path,
                        reason: "path exists but is not a regular file".to_string(),
                    });
                }
                Err(e) => {
                    audit.missing_on_disk += 1;
                    audit.missing_files.push(MissingAttachment {
                        id: spec.id,
                        container_id: spec.container_id,
                        filename: spec.filename.clone(),
                        expected_path,
                        reason: format!("metadata error: {e}"),
                    });
                }
            },
            None => {
                audit.missing_on_disk += 1;
                audit.missing_files.push(MissingAttachment {
                    id: spec.id,
                    container_id: spec.container_id,
                    filename: spec.filename.clone(),
                    expected_path,
                    reason: "source file not found on disk".to_string(),
                });
            }
        }
    }
    audit
}

/// Streams `source_path` in 64 KiB chunks to `<target_files>/<rel_path>.tmp`, computes SHA-256,
/// syncs, re-reads `<tmp>` to verify byte count + SHA-256 parity, and atomically renames to `<target_files>/<rel_path>`.
pub async fn stream_copy_and_verify_attachment(
    source_path: &Path,
    target_files: &Path,
    rel_path: &str,
) -> anyhow::Result<(i64, String, PathBuf)> {
    if !is_safe_single_component_or_rel(rel_path) {
        bail!("Unsafe target attachment relative path: {rel_path}");
    }
    let final_path = target_files.join(rel_path);
    let parent = final_path
        .parent()
        .context("target attachment path has no parent directory")?;
    tokio::fs::create_dir_all(parent)
        .await
        .with_context(|| format!("creating directory {}", parent.display()))?;

    let tmp_name = format!(
        ".tmp_{}",
        final_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("att")
    );
    let tmp_path = parent.join(tmp_name);

    let mut src = tokio::fs::File::open(source_path)
        .await
        .with_context(|| format!("opening source attachment {}", source_path.display()))?;
    let mut dst = tokio::fs::File::create(&tmp_path)
        .await
        .with_context(|| format!("creating temp attachment {}", tmp_path.display()))?;

    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total_bytes: u64 = 0;

    loop {
        let n = src.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        dst.write_all(&buf[..n]).await?;
        total_bytes += n as u64;
    }
    dst.flush().await?;
    dst.sync_data().await?;
    drop(dst);

    let expected_sha = hex::encode(hasher.finalize());

    // Post-write re-read verification
    let mut verify_file = tokio::fs::File::open(&tmp_path).await?;
    let mut verify_hasher = Sha256::new();
    let mut verified_bytes: u64 = 0;
    loop {
        let n = verify_file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        verify_hasher.update(&buf[..n]);
        verified_bytes += n as u64;
    }
    let verified_sha = hex::encode(verify_hasher.finalize());

    if verified_bytes != total_bytes || verified_sha != expected_sha {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        bail!(
            "Attachment post-write verification failed for {}: bytes {}!={} or sha {}!={}",
            final_path.display(),
            verified_bytes,
            total_bytes,
            verified_sha,
            expected_sha
        );
    }

    tokio::fs::rename(&tmp_path, &final_path)
        .await
        .with_context(|| format!("renaming {} -> {}", tmp_path.display(), final_path.display()))?;

    Ok((total_bytes as i64, expected_sha, final_path))
}
