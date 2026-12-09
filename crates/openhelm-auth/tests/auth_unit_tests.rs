#[cfg(test)]
mod tests {
    use openhelm_auth::{
        build_ldap_tls_config, escape_ldap_filter, generate_pat, hash_password_argon2, hash_pat,
        validate_oidc_redirect_uri, verify_password, JwtService, LdapService, PasswordVerifyResult,
        TotpService, PAT_PREFIX,
    };
    use openhelm_core::{
        AuthProviderId, CoreError, LdapProviderConfig, LdapTlsMode, OrgId, UserId,
    };

    #[tokio::test]
    async fn password_argon2_and_legacy_bcrypt_verify() {
        let argon_hash = hash_password_argon2("SecretPass123!".into()).await.unwrap();
        assert!(argon_hash.starts_with("$argon2id$"));
        assert_eq!(
            verify_password("SecretPass123!".into(), argon_hash.clone())
                .await
                .unwrap(),
            PasswordVerifyResult::ValidArgon2
        );
        assert!(matches!(
            verify_password("Wrong!".into(), argon_hash).await,
            Err(CoreError::InvalidCredentials)
        ));

        let bcrypt_2b = bcrypt::hash("LegacyPass123!", 4).unwrap();
        assert!(bcrypt_2b.starts_with("$2b$"));
        assert_eq!(
            verify_password("LegacyPass123!".into(), bcrypt_2b)
                .await
                .unwrap(),
            PasswordVerifyResult::ValidLegacyBcrypt
        );

        let bcrypt_2a = bcrypt::hash_with_salt("LegacyPass2a!", 4, [7u8; 16])
            .unwrap()
            .format_for_version(bcrypt::Version::TwoA);
        assert!(bcrypt_2a.starts_with("$2a$"));
        assert_eq!(
            verify_password("LegacyPass2a!".into(), bcrypt_2a)
                .await
                .unwrap(),
            PasswordVerifyResult::ValidLegacyBcrypt
        );
    }

    #[test]
    fn jwt_roundtrip_and_invalid_token() {
        let jwt = JwtService::new("test_secret_32_bytes_long_enough!!", "openhelm".into(), 3600).unwrap();
        let (tok, claims) = jwt.issue_token(UserId(42), OrgId(1), true).unwrap();
        let verified = jwt.verify_token(&tok).unwrap();
        assert_eq!(verified.sub, 42);
        assert_eq!(verified.org_id, 1);
        assert_eq!(verified.jti, claims.jti);
        assert!(verified.admin);

        assert!(matches!(jwt.verify_token("invalid.jwt.token"), Err(CoreError::TokenInvalid)));
    }

    #[test]
    fn totp_setup_verify_and_replay_guard() {
        let totp = TotpService::new("OpenHelmTest");
        let setup = totp.generate_setup("alice@openhelm.local").unwrap();
        assert!(setup.otpauth_url.starts_with("otpauth://totp/"));
        assert!(!setup.qr_base64_png.is_empty());

        let code = totp
            .generate_current_code(&setup.secret_base32, "alice@openhelm.local")
            .unwrap();
        let step = totp
            .verify_code(&setup.secret_base32, "alice@openhelm.local", &code, None)
            .unwrap()
            .expect("first use should pass");
        // Replay within same 30s step must be rejected
        assert_eq!(
            totp.verify_code(&setup.secret_base32, "alice@openhelm.local", &code, Some(step))
                .unwrap(),
            None
        );

        // Exact skew step tracking: +1 skew code records `base_step + 1`, blocking replay after 30s boundary
        let base_step: i64 = 50_000_000;
        let t0 = base_step * 30 + 15;
        let code_plus_1 = totp
            .generate_code_for_step(&setup.secret_base32, "alice@openhelm.local", base_step + 1)
            .unwrap();
        let matched = totp
            .verify_code_at(&setup.secret_base32, "alice@openhelm.local", &code_plus_1, None, t0)
            .unwrap();
        assert_eq!(matched, Some(base_step + 1));

        let t1 = (base_step + 1) * 30 + 5;
        assert_eq!(
            totp.verify_code_at(
                &setup.secret_base32,
                "alice@openhelm.local",
                &code_plus_1,
                matched,
                t1
            )
            .unwrap(),
            None
        );
        let code_plus_2 = totp
            .generate_code_for_step(&setup.secret_base32, "alice@openhelm.local", base_step + 2)
            .unwrap();
        assert_eq!(
            totp.verify_code_at(
                &setup.secret_base32,
                "alice@openhelm.local",
                &code_plus_2,
                matched,
                t1
            )
            .unwrap(),
            Some(base_step + 2)
        );
    }

    #[test]
    fn oidc_redirect_uri_validation() {
        let base = "http://localhost:8080";
        assert_eq!(
            validate_oidc_redirect_uri("/auth/oidc/callback", base, &[]).unwrap(),
            "http://localhost:8080/auth/oidc/callback"
        );
        assert_eq!(
            validate_oidc_redirect_uri("http://localhost:8080/api/v1/auth/oidc/mock/callback", base, &[])
                .unwrap(),
            "http://localhost:8080/api/v1/auth/oidc/mock/callback"
        );
        assert_eq!(
            validate_oidc_redirect_uri(
                "https://app.example.com/cb",
                base,
                &["https://app.example.com".to_string()]
            )
            .unwrap(),
            "https://app.example.com/cb"
        );

        for evil in [
            "https://evil.attacker.test/steal",
            "//evil.attacker.test/steal",
            "/\\evil.attacker.test/steal",
            "http://localhost:8080@evil.attacker.test/steal",
            "javascript:alert(1)",
            "",
        ] {
            assert!(
                matches!(
                    validate_oidc_redirect_uri(evil, base, &[]),
                    Err(CoreError::Validation { .. })
                ),
                "Expected validation error for redirect_uri '{evil}'"
            );
        }
    }

    #[test]
    fn pat_prefix_and_sha256_digest() {
        let pat = generate_pat();
        assert!(pat.plaintext.starts_with(PAT_PREFIX));
        assert_eq!(PAT_PREFIX, "oh_pat_");
        assert_eq!(pat.token_hash.len(), 64);
        assert_eq!(hash_pat(&pat.plaintext), pat.token_hash);
    }

    #[tokio::test]
    async fn ldap_escape_and_empty_password_guard() {
        assert_eq!(
            escape_ldap_filter("a*)(b\\c\0"),
            "a\\2a\\29\\28b\\5cc\\00"
        );
        let svc = LdapService::new();
        let cfg = LdapProviderConfig {
            id: AuthProviderId(1),
            org_id: OrgId(1),
            slug: "ldap".into(),
            display_name: "LDAP".into(),
            enabled: true,
            host: "127.0.0.1".into(),
            port: 3890,
            tls_mode: LdapTlsMode::Plain,
            verify_peer: false,
            tls_certificate_pem: None,
            bind_dn: None,
            account_password: None,
            base_dn: "dc=openhelm,dc=local".into(),
            user_filter: "(uid={login})".into(),
            attr_login: "uid".into(),
            attr_firstname: "givenName".into(),
            attr_lastname: "sn".into(),
            attr_mail: "mail".into(),
            onthefly_register: true,
        };
        assert!(matches!(
            svc.authenticate(&cfg, "alice", "").await,
            Err(CoreError::InvalidCredentials)
        ));
    }

    #[test]
    fn ldap_tls_certificate_pem_parsing() {
        let valid_pem = "-----BEGIN CERTIFICATE-----\n\
MIICsjCCAZoCCQCIYLtw+rT0DTANBgkqhkiG9w0BAQsFADAbMRkwFwYDVQQDDBBP\n\
cGVuSGVsbSBUZXN0IENBMB4XDTI2MTIwMjAxMTE1MFoXDTM2MTEyOTAxMTE1MFow\n\
GzEZMBcGA1UEAwwQT3BlbkhlbG0gVGVzdCBDQTCCASIwDQYJKoZIhvcNAQEBBQAD\n\
ggEPADCCAQoCggEBAMLsVk9MShYT+Hv9r3yog8CuwF8wbD0bdBwmIPhth1WMAzUV\n\
JvmH8kteC6S5R8NBu0dhloWaqNzW+8IHmarFob5mhGphjJ0aYKmWrUyd0KQ/eeiE\n\
runSy68CFakp+p/4vPFIyG7RHLyni0/epOokW16B4f+JylkiyGDS6dAEP1TTZhWK\n\
O9/Dpy06+P2D+rLOElpY4w2ojvSq2wZ7aYcml9OyE5/ayccoVObG6WCfuJzQenDk\n\
D2HaZaIVd0fzJnTNRo/WOy5foa8H9FfYo+LtsqciIyI0IIZDnaMW6qaIXG1yykwx\n\
97/zdbZJUAAeYCVLoNTUipB9f9yy7nt1AouUct8CAwEAATANBgkqhkiG9w0BAQsF\n\
AAOCAQEAYkdS8xnbSX4wI0zCQl73ZL4dHMk6lgXGkstjiAu9nW33oNvlkeJfYPI/\n\
98YwbyE0mtO2P2I1ifnPAAZVvWGOUEAbgGpRSUZ804Q2LRpTQ03OETTFYOJTjzF2\n\
HeNTRMpu58jpBHI7/Lv1CckHVJm3JM1Ucs1bcIWK9XdKat2fVKdljtxjvPonygWy\n\
iBQdwTPilLgawFWWpIJzINdJdMlRteOuHFyG9Y6UBll6tLuRdqtmOqHOlqH+OHps\n\
gusiBwqZblvcc8xy1Pt+6nt++BWPs6l8rWhhx5NNW+YCZ8776ZQAj/mQZfLadLNH\n\
Szp0cl8twH7j83ze4hO4Vb2BfRzE3Q==\n\
-----END CERTIFICATE-----\n";
        assert!(build_ldap_tls_config(valid_pem).is_ok());
        assert!(matches!(
            build_ldap_tls_config("not a pem"),
            Err(CoreError::Validation { .. })
        ));
        assert!(matches!(
            build_ldap_tls_config("-----BEGIN CERTIFICATE-----\nINVALID\n-----END CERTIFICATE-----"),
            Err(CoreError::Validation { .. })
        ));
    }
}
