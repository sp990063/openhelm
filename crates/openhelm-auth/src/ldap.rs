use crate::governance::VerifiedExternalIdentity;
use ldap3::{LdapConnAsync, LdapConnSettings, Scope, SearchEntry};
use openhelm_core::{AuthProviderKind, CoreError, LdapProviderConfig, LdapTlsMode};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::CertificateDer;
use std::sync::Arc;
use std::time::Duration;

pub fn build_ldap_tls_config(pem: &str) -> Result<Arc<rustls::ClientConfig>, CoreError> {
    let mut store = rustls::RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for cert in native.certs {
        let _ = store.add(cert);
    }

    let mut added_custom = 0usize;
    for item in CertificateDer::pem_slice_iter(pem.as_bytes()) {
        let cert = item.map_err(|e| {
            CoreError::validation(format!("Invalid LDAP TLS certificate PEM: {e}"))
        })?;
        store.add(cert).map_err(|e| {
            CoreError::validation(format!("Failed to load LDAP TLS certificate: {e}"))
        })?;
        added_custom += 1;
    }

    if added_custom == 0 {
        return Err(CoreError::validation(
            "LDAP TLS certificate PEM contains no valid certificates",
        ));
    }

    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| CoreError::Internal(format!("TLS protocol setup failed: {e}")))?
        .with_root_certificates(store)
        .with_no_client_auth();

    Ok(Arc::new(tls_config))
}

pub fn escape_ldap_filter(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '\\' => out.push_str("\\5c"),
            '*' => out.push_str("\\2a"),
            '(' => out.push_str("\\28"),
            ')' => out.push_str("\\29"),
            '\0' => out.push_str("\\00"),
            _ => out.push(c),
        }
    }
    out
}

#[derive(Clone, Default)]
pub struct LdapService;

impl LdapService {
    pub fn new() -> Self {
        Self
    }

    pub async fn authenticate(
        &self,
        config: &LdapProviderConfig,
        login: &str,
        password: &str,
    ) -> Result<VerifiedExternalIdentity, CoreError> {
        if login.trim().is_empty() || password.is_empty() {
            return Err(CoreError::InvalidCredentials);
        }

        let scheme = match config.tls_mode {
            LdapTlsMode::Ldaps => "ldaps",
            LdapTlsMode::Plain | LdapTlsMode::StartTls => "ldap",
        };
        let url = format!("{scheme}://{}:{}", config.host, config.port);

        let mut settings = LdapConnSettings::new()
            .set_conn_timeout(Duration::from_secs(10))
            .set_starttls(matches!(config.tls_mode, LdapTlsMode::StartTls))
            .set_no_tls_verify(!config.verify_peer);

        if config.verify_peer && !matches!(config.tls_mode, LdapTlsMode::Plain) {
            if let Some(pem) = config
                .tls_certificate_pem
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let tls_config = build_ldap_tls_config(pem)?;
                settings = settings.set_config(tls_config);
            }
        }

        let (conn, mut ldap) = LdapConnAsync::with_settings(settings, &url)
            .await
            .map_err(|e| CoreError::ExternalProvider(format!("LDAP connection failed: {e}")))?;
        ldap3::drive!(conn);

        if let Some(bind_dn) = config.bind_dn.as_deref().filter(|s| !s.trim().is_empty()) {
            let bind_pw = config.account_password.as_deref().unwrap_or("");
            let bind_res = ldap.simple_bind(bind_dn, bind_pw).await.map_err(|e| {
                CoreError::ExternalProvider(format!("LDAP service bind transport error: {e}"))
            })?;
            bind_res.success().map_err(|e| {
                CoreError::ExternalProvider(format!("LDAP service bind rejected: {e}"))
            })?;
        }

        let escaped = escape_ldap_filter(login.trim());
        let filter_template = if config.user_filter.trim().is_empty() {
            format!("({}={escaped})", config.attr_login)
        } else if config.user_filter.contains("{login}") {
            config.user_filter.replace("{login}", &escaped)
        } else {
            format!("(&{}({}={escaped}))", config.user_filter, config.attr_login)
        };

        // Intentionally do NOT request memberOf / group attributes (Decoupled Local Governance)
        let attrs = vec![
            config.attr_login.as_str(),
            config.attr_firstname.as_str(),
            config.attr_lastname.as_str(),
            config.attr_mail.as_str(),
            "entryUUID",
            "uid",
        ];

        let search_res = ldap
            .search(&config.base_dn, Scope::Subtree, &filter_template, attrs)
            .await
            .map_err(|e| CoreError::ExternalProvider(format!("LDAP search transport error: {e}")))?;

        let (entries, _res) = search_res
            .success()
            .map_err(|e| CoreError::ExternalProvider(format!("LDAP search failed: {e}")))?;

        if entries.len() != 1 {
            let _ = ldap.unbind().await;
            return Err(CoreError::InvalidCredentials);
        }

        let entry = SearchEntry::construct(entries.into_iter().next().unwrap());
        let user_dn = entry.dn.clone();

        let user_bind = ldap
            .simple_bind(&user_dn, password)
            .await
            .map_err(|e| CoreError::ExternalProvider(format!("LDAP user bind error: {e}")))?;
        if user_bind.success().is_err() {
            let _ = ldap.unbind().await;
            return Err(CoreError::InvalidCredentials);
        }
        let _ = ldap.unbind().await;

        let first_attr = |name: &str| -> String {
            entry
                .attrs
                .get(name)
                .and_then(|v| v.first())
                .cloned()
                .unwrap_or_default()
        };

        let resolved_login = {
            let l = first_attr(&config.attr_login);
            if l.is_empty() {
                login.trim().to_string()
            } else {
                l
            }
        };
        let email = first_attr(&config.attr_mail);
        let firstname = first_attr(&config.attr_firstname);
        let lastname = first_attr(&config.attr_lastname);
        let external_subject = {
            let uuid = first_attr("entryUUID");
            if uuid.is_empty() {
                user_dn.clone()
            } else {
                uuid
            }
        };

        let raw_claims = serde_json::json!({
            "dn": user_dn,
            "external_subject": external_subject,
            "login": resolved_login,
            "email": email,
        });

        Ok(VerifiedExternalIdentity {
            provider_id: config.id,
            provider_kind: AuthProviderKind::Ldap,
            external_subject,
            login: resolved_login,
            email,
            email_verified: None,
            firstname,
            lastname,
            raw_claims,
        })
    }
}
