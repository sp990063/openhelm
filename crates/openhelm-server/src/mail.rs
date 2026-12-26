//! Outbound email via SMTP (lettre). Configured purely by env:
//! OPENHELM_SMTP_HOST/PORT/USERNAME/PASSWORD/FROM/STARTTLS.
//! When SMTP is not configured, sending is a logged no-op so the rest of
//! the product keeps working; password-reset requests still return 200
//! (no account enumeration) but no mail leaves the building.

use crate::config::SmtpConfig;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

pub async fn send_mail(
    smtp: Option<&SmtpConfig>,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<bool, String> {
    let Some(cfg) = smtp else {
        tracing::warn!(to, subject, "SMTP not configured; email not sent");
        return Ok(false);
    };
    let email = Message::builder()
        .from(cfg.from.parse().map_err(|e| format!("bad SMTP from: {e}"))?)
        .to(to.parse().map_err(|e| format!("bad recipient: {e}"))?)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body.to_string())
        .map_err(|e| format!("build email: {e}"))?;

    let mut builder = if cfg.starttls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&cfg.host)
            .map_err(|e| format!("smtp relay: {e}"))?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host)
    }
    .port(cfg.port);
    if let (Some(u), Some(p)) = (&cfg.username, &cfg.password) {
        builder = builder.credentials(Credentials::new(u.clone(), p.clone()));
    }
    builder
        .build()
        .send(email)
        .await
        .map_err(|e| format!("smtp send: {e}"))?;
    Ok(true)
}
