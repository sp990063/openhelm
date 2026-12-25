use crate::VerifiedExternalIdentity;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use flate2::write::DeflateEncoder;
use flate2::Compression;
use openhelm_core::{AuthProviderKind, CoreError, SamlProviderConfig};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use url::Url;
use uuid::Uuid;
use x509_parser::prelude::FromDer;
use xml_sec::policy::{PolicyCompileContext, PolicyCompiler, PolicyProfile};
use xml_sec::provider::RustCryptoProvider;
use xml_sec::xmldsig::{SignatureAlgorithm, VerificationKey, VerificationRequest};
use xml_sec::api::Operation;
use xml_sec::XmlSecurity;

const SAML_PROTOCOL_NS: &str = "urn:oasis:names:tc:SAML:2.0:protocol";
const SAML_ASSERTION_NS: &str = "urn:oasis:names:tc:SAML:2.0:assertion";
const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
const SAML_STATUS_SUCCESS: &str = "urn:oasis:names:tc:SAML:2.0:status:Success";
const SAML_CM_BEARER: &str = "urn:oasis:names:tc:SAML:2.0:cm:bearer";
const MAX_SAML_XML_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamlAuthStart {
    pub redirect_url: String,
    pub request_id: String,
    pub relay_state: String,
}

pub struct SamlService;

impl SamlService {
    pub fn new() -> Self {
        Self
    }

    pub fn parse_idp_cert(cert_input: &str) -> Result<(Vec<u8>, Vec<u8>), CoreError> {
        let trimmed = cert_input.trim();
        if trimmed.is_empty() {
            return Err(CoreError::validation("SAML idp_cert cannot be empty"));
        }

        let pem_str = if trimmed.contains("-----BEGIN") {
            trimmed.to_string()
        } else {
            let cleaned: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
            format!("-----BEGIN CERTIFICATE-----\n{cleaned}\n-----END CERTIFICATE-----")
        };

        let parsed_pem = pem::parse(&pem_str).map_err(|e| {
            CoreError::validation(format!("Invalid SAML idp_cert PEM format: {e}"))
        })?;
        if parsed_pem.tag() != "CERTIFICATE" {
            return Err(CoreError::validation(
                "SAML idp_cert PEM must have tag CERTIFICATE",
            ));
        }

        let der = parsed_pem.into_contents();
        let (_, cert) = x509_parser::certificate::X509Certificate::from_der(&der).map_err(|e| {
            CoreError::validation(format!("Invalid X.509 certificate in SAML idp_cert: {e}"))
        })?;
        let spki = cert.public_key().raw.to_vec();
        if spki.is_empty() {
            return Err(CoreError::validation(
                "SAML idp_cert does not contain a valid SubjectPublicKeyInfo",
            ));
        }

        Ok((spki, der))
    }

    pub fn sp_metadata_xml(sp_entity_id: &str, acs_url: &str, name_id_format: &str) -> String {
        let entity_esc = xml_escape(sp_entity_id);
        let acs_esc = xml_escape(acs_url);
        let nid_esc = xml_escape(name_id_format);
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="{entity_esc}">
  <md:SPSSODescriptor AuthnRequestsSigned="false" WantAssertionsSigned="true" protocolSupportEnumeration="{SAML_PROTOCOL_NS}">
    <md:NameIDFormat>{nid_esc}</md:NameIDFormat>
    <md:AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="{acs_esc}" index="0" isDefault="true"/>
  </md:SPSSODescriptor>
</md:EntityDescriptor>
"#
        )
    }

    pub fn start_login(
        &self,
        config: &SamlProviderConfig,
        sp_entity_id: &str,
        acs_url: &str,
    ) -> Result<SamlAuthStart, CoreError> {
        let mut sso_url = Url::parse(config.idp_sso_service_url.trim()).map_err(|e| {
            CoreError::validation(format!("Invalid idp_sso_service_url: {e}"))
        })?;
        if !matches!(sso_url.scheme(), "http" | "https") {
            return Err(CoreError::validation(
                "idp_sso_service_url must use http or https",
            ));
        }

        let request_id = format!("_openhelm_{}", Uuid::new_v4().simple());
        let relay_state = Uuid::new_v4().simple().to_string();
        let issue_instant = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();

        let authn_request_xml = format!(
            r#"<samlp:AuthnRequest xmlns:samlp="{SAML_PROTOCOL_NS}" xmlns:saml="{SAML_ASSERTION_NS}" ID="{id}" Version="2.0" IssueInstant="{instant}" ProtocolBinding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" AssertionConsumerServiceURL="{acs}" Destination="{dest}"><saml:Issuer>{issuer}</saml:Issuer><samlp:NameIDPolicy Format="{nid}" AllowCreate="true"/></samlp:AuthnRequest>"#,
            id = xml_escape(&request_id),
            instant = xml_escape(&issue_instant),
            acs = xml_escape(acs_url),
            dest = xml_escape(config.idp_sso_service_url.trim()),
            issuer = xml_escape(sp_entity_id),
            nid = xml_escape(&config.name_identifier_format),
        );

        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(authn_request_xml.as_bytes()).map_err(|e| {
            CoreError::Internal(format!("Failed to deflate SAML AuthnRequest: {e}"))
        })?;
        let compressed = encoder.finish().map_err(|e| {
            CoreError::Internal(format!("Failed to finish SAML AuthnRequest deflate: {e}"))
        })?;
        let encoded = BASE64_STD.encode(compressed);

        sso_url
            .query_pairs_mut()
            .append_pair("SAMLRequest", &encoded)
            .append_pair("RelayState", &relay_state);

        Ok(SamlAuthStart {
            redirect_url: sso_url.to_string(),
            request_id,
            relay_state,
        })
    }

    pub fn decode_response_xml(saml_response_b64: &str) -> Result<String, CoreError> {
        let cleaned: String = saml_response_b64
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if cleaned.is_empty() {
            return Err(CoreError::BadRequest("Missing SAMLResponse payload".into()));
        }
        // Guard against huge base64 allocations before decoding
        if cleaned.len() > MAX_SAML_XML_BYTES * 2 {
            return Err(CoreError::BadRequest(
                "SAMLResponse payload exceeds maximum allowed size".into(),
            ));
        }
        let bytes = BASE64_STD.decode(cleaned.as_bytes()).map_err(|e| {
            CoreError::Unauthorized(format!("Invalid base64 SAMLResponse: {e}"))
        })?;
        if bytes.len() > MAX_SAML_XML_BYTES {
            return Err(CoreError::BadRequest(
                "Decoded SAMLResponse XML exceeds maximum allowed size".into(),
            ));
        }
        String::from_utf8(bytes)
            .map_err(|e| CoreError::Unauthorized(format!("SAMLResponse is not valid UTF-8: {e}")))
    }

    pub fn extract_in_response_to(saml_response_b64: &str) -> Result<String, CoreError> {
        let xml = Self::decode_response_xml(saml_response_b64)?;
        let doc = roxmltree::Document::parse(&xml)
            .map_err(|e| CoreError::Unauthorized(format!("Malformed SAML XML: {e}")))?;
        let root = doc.root_element();
        if !is_saml_elem(&root, SAML_PROTOCOL_NS, "Response") {
            return Err(CoreError::Unauthorized(
                "SAMLResponse root element is not samlp:Response".into(),
            ));
        }
        let in_response_to = root
            .attribute("InResponseTo")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CoreError::Unauthorized("SAMLResponse is missing InResponseTo attribute".into())
            })?;
        Ok(in_response_to.to_string())
    }

    pub fn verify_and_extract(
        &self,
        config: &SamlProviderConfig,
        saml_response_b64: &str,
        expected_sp_entity_id: &str,
        expected_acs_url: &str,
        expected_request_id: &str,
    ) -> Result<VerifiedExternalIdentity, CoreError> {
        let xml = Self::decode_response_xml(saml_response_b64)?;
        self.verify_xml_and_extract(
            config,
            &xml,
            expected_sp_entity_id,
            expected_acs_url,
            expected_request_id,
            Utc::now(),
        )
    }

    pub fn verify_xml_and_extract(
        &self,
        config: &SamlProviderConfig,
        xml: &str,
        expected_sp_entity_id: &str,
        expected_acs_url: &str,
        expected_request_id: &str,
        now: DateTime<Utc>,
    ) -> Result<VerifiedExternalIdentity, CoreError> {
        if xml.len() > MAX_SAML_XML_BYTES {
            return Err(CoreError::BadRequest(
                "SAML XML exceeds maximum allowed size".into(),
            ));
        }

        let doc = roxmltree::Document::parse(xml)
            .map_err(|e| CoreError::Unauthorized(format!("Malformed SAML XML: {e}")))?;
        let root = doc.root_element();
        if !is_saml_elem(&root, SAML_PROTOCOL_NS, "Response") {
            return Err(CoreError::Unauthorized(
                "SAMLResponse root element is not samlp:Response".into(),
            ));
        }

        // Check InResponseTo
        let resp_in_response_to = root.attribute("InResponseTo").unwrap_or("").trim();
        if resp_in_response_to != expected_request_id {
            return Err(CoreError::Unauthorized(
                "SAML Response InResponseTo does not match pending request".into(),
            ));
        }

        // Check Destination if present
        if let Some(dest) = root.attribute("Destination") {
            if dest.trim() != expected_acs_url {
                return Err(CoreError::Unauthorized(
                    "SAML Response Destination does not match ACS URL".into(),
                ));
            }
        }

        // Check Response Issuer if configured
        if let Some(expected_idp) = config
            .idp_entity_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some(issuer_node) = root
                .children()
                .find(|n| is_saml_elem(n, SAML_ASSERTION_NS, "Issuer"))
            {
                let issuer_val = issuer_node.text().unwrap_or("").trim();
                if issuer_val != expected_idp {
                    return Err(CoreError::Unauthorized(
                        "SAML Response Issuer does not match configured IdP entity ID".into(),
                    ));
                }
            }
        }

        // Check StatusCode == Success
        let status_node = root
            .children()
            .find(|n| is_saml_elem(n, SAML_PROTOCOL_NS, "Status"))
            .ok_or_else(|| CoreError::Unauthorized("SAML Response missing Status element".into()))?;
        let status_code = status_node
            .children()
            .find(|n| is_saml_elem(n, SAML_PROTOCOL_NS, "StatusCode"))
            .and_then(|n| n.attribute("Value"))
            .unwrap_or("");
        if status_code != SAML_STATUS_SUCCESS {
            return Err(CoreError::Unauthorized(format!(
                "SAML authentication failed with status {status_code}"
            )));
        }

        // Require exactly one Assertion element in the entire document to prevent XSW ambiguity
        let all_assertions: Vec<roxmltree::Node<'_, '_>> = doc
            .descendants()
            .filter(|n| is_saml_elem(n, SAML_ASSERTION_NS, "Assertion"))
            .collect();
        if all_assertions.len() != 1 {
            return Err(CoreError::Unauthorized(format!(
                "Expected exactly 1 SAML Assertion, found {}",
                all_assertions.len()
            )));
        }
        let assertion = all_assertions[0];
        if assertion.parent() != Some(root) {
            return Err(CoreError::Unauthorized(
                "SAML Assertion must be a direct child of Response".into(),
            ));
        }

        let assertion_id = assertion
            .attribute("ID")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CoreError::Unauthorized("SAML Assertion is missing required ID attribute".into())
            })?;

        // Verify XMLDSig using xml-sec PolicyProfile::SecureSaml against pinned IdP cert
        if !config.want_assertions_signed {
            return Err(CoreError::Unauthorized(
                "SAML assertion signature verification cannot be disabled".into(),
            ));
        }
        self.verify_xmldsig_for_assertion(config, &doc, xml, assertion_id)?;

        // Validate Assertion Issuer if configured
        if let Some(expected_idp) = config
            .idp_entity_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let issuer_val = assertion
                .children()
                .find(|n| is_saml_elem(n, SAML_ASSERTION_NS, "Issuer"))
                .and_then(|n| n.text())
                .map(str::trim)
                .unwrap_or("");
            if issuer_val != expected_idp {
                return Err(CoreError::Unauthorized(
                    "SAML Assertion Issuer does not match configured IdP entity ID".into(),
                ));
            }
        }

        let drift = Duration::seconds(config.allowed_clock_drift_secs.max(0));

        // Validate Subject & SubjectConfirmationData (Recipient, InResponseTo, NotOnOrAfter)
        let subject_node = assertion
            .children()
            .find(|n| is_saml_elem(n, SAML_ASSERTION_NS, "Subject"))
            .ok_or_else(|| CoreError::Unauthorized("SAML Assertion missing Subject".into()))?;

        let bearer_confirm = subject_node
            .children()
            .find(|n| {
                is_saml_elem(n, SAML_ASSERTION_NS, "SubjectConfirmation")
                    && n.attribute("Method").unwrap_or("").trim() == SAML_CM_BEARER
            })
            .ok_or_else(|| {
                CoreError::Unauthorized("SAML Assertion missing bearer SubjectConfirmation".into())
            })?;
        let confirm_data = bearer_confirm
            .children()
            .find(|n| is_saml_elem(n, SAML_ASSERTION_NS, "SubjectConfirmationData"))
            .ok_or_else(|| {
                CoreError::Unauthorized("SAML Assertion missing SubjectConfirmationData".into())
            })?;

        let recipient = confirm_data.attribute("Recipient").unwrap_or("").trim();
        if recipient != expected_acs_url {
            return Err(CoreError::Unauthorized(
                "SAML SubjectConfirmationData Recipient does not match ACS URL".into(),
            ));
        }
        let scd_in_response_to = confirm_data.attribute("InResponseTo").unwrap_or("").trim();
        if scd_in_response_to != expected_request_id {
            return Err(CoreError::Unauthorized(
                "SAML SubjectConfirmationData InResponseTo does not match pending request".into(),
            ));
        }
        if let Some(not_on_or_after) = confirm_data.attribute("NotOnOrAfter") {
            let ts = parse_saml_instant(not_on_or_after)?;
            if now - drift >= ts {
                return Err(CoreError::Unauthorized(
                    "SAML SubjectConfirmationData has expired".into(),
                ));
            }
        } else {
            return Err(CoreError::Unauthorized(
                "SAML SubjectConfirmationData missing NotOnOrAfter".into(),
            ));
        }

        // Validate Conditions (NotBefore, NotOnOrAfter, AudienceRestriction)
        let conditions = assertion
            .children()
            .find(|n| is_saml_elem(n, SAML_ASSERTION_NS, "Conditions"))
            .ok_or_else(|| {
                CoreError::Unauthorized("SAML Assertion missing Conditions".into())
            })?;
        if let Some(not_before) = conditions.attribute("NotBefore") {
            let ts = parse_saml_instant(not_before)?;
            if now + drift < ts {
                return Err(CoreError::Unauthorized(
                    "SAML Assertion Conditions NotBefore is in the future".into(),
                ));
            }
        }
        if let Some(not_on_or_after) = conditions.attribute("NotOnOrAfter") {
            let ts = parse_saml_instant(not_on_or_after)?;
            if now - drift >= ts {
                return Err(CoreError::Unauthorized(
                    "SAML Assertion Conditions NotOnOrAfter has expired".into(),
                ));
            }
        }

        let audience_ok = conditions
            .children()
            .filter(|n| is_saml_elem(n, SAML_ASSERTION_NS, "AudienceRestriction"))
            .flat_map(|ar| ar.children())
            .filter(|n| is_saml_elem(n, SAML_ASSERTION_NS, "Audience"))
            .any(|aud| aud.text().unwrap_or("").trim() == expected_sp_entity_id);
        if !audience_ok {
            return Err(CoreError::Unauthorized(
                "SAML Assertion Audience does not match SP entity ID".into(),
            ));
        }

        // Extract NameID & AttributeStatement (identity/profile ONLY — ignore groups/roles/etc.)
        let name_id = subject_node
            .children()
            .find(|n| is_saml_elem(n, SAML_ASSERTION_NS, "NameID"))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let mut attrs: HashMap<String, String> = HashMap::new();
        for stmt in assertion
            .children()
            .filter(|n| is_saml_elem(n, SAML_ASSERTION_NS, "AttributeStatement"))
        {
            for attr in stmt
                .children()
                .filter(|n| is_saml_elem(n, SAML_ASSERTION_NS, "Attribute"))
            {
                let Some(name) = attr.attribute("Name").map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                if is_ignored_governance_attribute(name) {
                    continue;
                }
                if let Some(val) = attr
                    .children()
                    .find(|n| is_saml_elem(n, SAML_ASSERTION_NS, "AttributeValue"))
                    .and_then(|n| n.text())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    attrs.insert(name.to_string(), val.to_string());
                }
            }
        }

        let email = first_attr(
            &attrs,
            &[
                config.attr_mail.as_str(),
                "email",
                "mail",
                "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress",
                "urn:oid:0.9.2342.19200300.100.1.3",
            ],
        )
        .or_else(|| name_id.as_deref().filter(|s| s.contains('@')).map(ToString::to_string))
        .unwrap_or_default();

        let external_subject = config
            .attr_uid
            .as_deref()
            .and_then(|k| attrs.get(k).cloned())
            .or_else(|| name_id.clone())
            .or_else(|| first_attr(&attrs, &["id", "uid", "subject"]))
            .ok_or_else(|| {
                CoreError::Unauthorized("SAML Assertion missing NameID / subject identifier".into())
            })?;

        let raw_login = first_attr(
            &attrs,
            &[
                config.attr_login.as_str(),
                "uid",
                "login",
                "username",
                "preferred_username",
                "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name",
            ],
        )
        .or_else(|| name_id.clone())
        .or_else(|| (!email.is_empty()).then(|| email.clone()))
        .unwrap_or_else(|| external_subject.clone());

        let login = if let Some((local, _)) = raw_login.split_once('@') {
            if !local.trim().is_empty() {
                local.trim().to_string()
            } else {
                raw_login
            }
        } else {
            raw_login
        };

        let firstname = first_attr(
            &attrs,
            &[
                config.attr_firstname.as_str(),
                "firstName",
                "givenName",
                "given_name",
                "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/givenname",
            ],
        )
        .unwrap_or_else(|| login.clone());

        let lastname = first_attr(
            &attrs,
            &[
                config.attr_lastname.as_str(),
                "lastName",
                "sn",
                "family_name",
                "surname",
                "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/surname",
            ],
        )
        .unwrap_or_else(|| "User".to_string());

        let raw_claims = serde_json::json!({
            "name_id": name_id,
            "attributes": attrs,
        });

        Ok(VerifiedExternalIdentity {
            provider_id: config.id,
            provider_kind: AuthProviderKind::Saml,
            external_subject,
            login,
            email,
            email_verified: None,
            firstname,
            lastname,
            raw_claims,
        })
    }

    fn verify_xmldsig_for_assertion(
        &self,
        config: &SamlProviderConfig,
        roxml_doc: &roxmltree::Document<'_>,
        xml: &str,
        assertion_id: &str,
    ) -> Result<(), CoreError> {
        let (spki, cert_der) = Self::parse_idp_cert(&config.idp_cert)?;

        let sig_method_uris: Vec<&str> = roxml_doc
            .descendants()
            .filter(|n| is_saml_elem(n, XMLDSIG_NS, "SignatureMethod"))
            .filter_map(|n| n.attribute("Algorithm"))
            .collect();
        if sig_method_uris.is_empty() {
            return Err(CoreError::Unauthorized(
                "SAMLResponse contains no XMLDSig SignatureMethod".into(),
            ));
        }

        let sig_alg = map_signature_algorithm(sig_method_uris[0])?;
        for uri in &sig_method_uris[1..] {
            if map_signature_algorithm(uri)? != sig_alg {
                return Err(CoreError::Unauthorized(
                    "SAMLResponse contains mismatched XMLDSig SignatureMethod algorithms".into(),
                ));
            }
        }

        let key = VerificationKey {
            algorithm: sig_alg,
            public_key_bytes: spki,
            certificate_der: Some(cert_der),
            name: None,
        };

        let provider = RustCryptoProvider;
        let policies = PolicyCompiler::new(PolicyProfile::SecureSaml, &provider, None)
            .map_err(|e| CoreError::Internal(format!("SAML policy compiler error: {e}")))?
            .compile(&PolicyCompileContext {
                external_resources: false,
                target_evidence: true,
            })
            .map_err(|e| CoreError::Internal(format!("SAML policy compile error: {e}")))?;

        let security = XmlSecurity::new(&policies, &provider)
            .map_err(|e| CoreError::Internal(format!("SAML XmlSecurity init error: {e}")))?;
        let document = security
            .parse_document(xml, Operation::Verify)
            .map_err(|e| CoreError::Unauthorized(format!("SAML XML security parse rejected: {e}")))?;

        let assertion_target = document
            .with_view(|view| view.node_for_id(assertion_id, &[]))
            .ok_or_else(|| {
                CoreError::Unauthorized(
                    "SAML Assertion target ID lookup failed (possible XSW/duplicate ID)".into(),
                )
            })?;

        let targets = [assertion_target];
        let verifier = security
            .verifier()
            .map_err(|e| CoreError::Internal(format!("SAML verifier init error: {e}")))?;
        let evidence = verifier
            .key(&key)
            .verify(
                &document,
                &VerificationRequest {
                    expected_targets: &targets,
                    ..Default::default()
                },
            )
            .map_err(|e| {
                CoreError::Unauthorized(format!("SAML signature verification failed: {e}"))
            })?;

        let accepted = evidence.accepted(&document).map_err(|e| {
            CoreError::Unauthorized(format!("SAML verification evidence error: {e}"))
        })?;
        let covers_assertion = evidence
            .covers_element(&document, assertion_target)
            .map_err(|e| {
                CoreError::Unauthorized(format!("SAML target coverage check failed: {e}"))
            })?;

        if !accepted || !covers_assertion {
            return Err(CoreError::Unauthorized(
                "SAML Assertion signature invalid or does not cover the Assertion element".into(),
            ));
        }

        Ok(())
    }
}

impl Default for SamlService {
    fn default() -> Self {
        Self::new()
    }
}

fn map_signature_algorithm(uri: &str) -> Result<SignatureAlgorithm, CoreError> {
    match uri.trim() {
        "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256" => Ok(SignatureAlgorithm::RsaSha256),
        "http://www.w3.org/2001/04/xmldsig-more#rsa-sha384" => Ok(SignatureAlgorithm::RsaSha384),
        "http://www.w3.org/2001/04/xmldsig-more#rsa-sha512" => Ok(SignatureAlgorithm::RsaSha512),
        "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256" => Ok(SignatureAlgorithm::EcdsaSha256),
        "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha384" => Ok(SignatureAlgorithm::EcdsaSha384),
        "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha512" => Ok(SignatureAlgorithm::EcdsaSha512),
        other => Err(CoreError::Unauthorized(format!(
            "Unsupported or disallowed SAML XMLDSig signature algorithm: {other}"
        ))),
    }
}

fn is_saml_elem(node: &roxmltree::Node<'_, '_>, ns: &str, local_name: &str) -> bool {
    node.is_element() && node.tag_name().name() == local_name && node.tag_name().namespace() == Some(ns)
}

fn parse_saml_instant(raw: &str) -> Result<DateTime<Utc>, CoreError> {
    DateTime::parse_from_rfc3339(raw.trim())
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| CoreError::Unauthorized(format!("Invalid SAML timestamp '{raw}': {e}")))
}

fn first_attr(attrs: &HashMap<String, String>, keys: &[&str]) -> Option<String> {
    for k in keys {
        let trimmed = k.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(val) = attrs.get(trimmed) {
            if !val.trim().is_empty() {
                return Some(val.trim().to_string());
            }
        }
    }
    None
}

fn is_ignored_governance_attribute(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "groups"
            | "group"
            | "memberof"
            | "roles"
            | "role"
            | "department"
            | "supervisor"
            | "manager"
            | "admin"
            | "is_admin"
    ) || lower.ends_with("/role")
        || lower.ends_with("/groups")
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::DeflateDecoder;
    use openhelm_core::{AuthProviderId, OrgId};
    use std::io::Read;
    use xml_sec::xmldsig::{RsaSigningKey, SignContext, X509CertificateKeyInfoWriter};

    const TEST_CERT_PEM: &str = include_str!("../../../fixtures/mock-saml/idp.crt");
    const TEST_KEY_PEM: &str = include_str!("../../../fixtures/mock-saml/idp.key");

    fn test_config() -> SamlProviderConfig {
        SamlProviderConfig {
            id: AuthProviderId::new(10),
            org_id: OrgId::new(1),
            slug: "mock-saml".into(),
            display_name: "Mock SAML".into(),
            enabled: true,
            sp_entity_id: Some("http://localhost:8080/api/v1/auth/saml/mock-saml/metadata".into()),
            idp_entity_id: Some("http://localhost:8082/entityid".into()),
            idp_sso_service_url: "http://localhost:8082/api/saml/sso".into(),
            idp_slo_service_url: None,
            idp_cert: TEST_CERT_PEM.into(),
            name_identifier_format: "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress".into(),
            want_assertions_signed: true,
            allowed_clock_drift_secs: 60,
            attr_login: "uid".into(),
            attr_mail: "email".into(),
            attr_firstname: "firstName".into(),
            attr_lastname: "lastName".into(),
            attr_uid: None,
            limit_self_registration: false,
        }
    }

    fn build_signed_response(
        request_id: &str,
        audience: &str,
        recipient: &str,
        not_before: DateTime<Utc>,
        not_on_or_after: DateTime<Utc>,
    ) -> String {
        let nb = not_before.format("%Y-%m-%dT%H:%M:%SZ");
        let noa = not_on_or_after.format("%Y-%m-%dT%H:%M:%SZ");
        let template = format!(
            r##"<samlp:Response xmlns:samlp="{SAML_PROTOCOL_NS}" xmlns:saml="{SAML_ASSERTION_NS}" ID="_resp_1" InResponseTo="{request_id}" Version="2.0" IssueInstant="{nb}" Destination="{recipient}"><saml:Issuer>http://localhost:8082/entityid</saml:Issuer><samlp:Status><samlp:StatusCode Value="{SAML_STATUS_SUCCESS}"/></samlp:Status><saml:Assertion ID="_assert_1" Version="2.0" IssueInstant="{nb}"><saml:Issuer>http://localhost:8082/entityid</saml:Issuer><ds:Signature xmlns:ds="{XMLDSIG_NS}"><ds:SignedInfo><ds:CanonicalizationMethod Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"/><ds:Reference URI="#_assert_1"><ds:Transforms><ds:Transform Algorithm="http://www.w3.org/2000/09/xmldsig#enveloped-signature"/><ds:Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/></ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"/><ds:DigestValue/></ds:Reference></ds:SignedInfo><ds:SignatureValue/><ds:KeyInfo/></ds:Signature><saml:Subject><saml:NameID Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress">alice@openhelm.local</saml:NameID><saml:SubjectConfirmation Method="{SAML_CM_BEARER}"><saml:SubjectConfirmationData InResponseTo="{request_id}" NotOnOrAfter="{noa}" Recipient="{recipient}"/></saml:SubjectConfirmation></saml:Subject><saml:Conditions NotBefore="{nb}" NotOnOrAfter="{noa}"><saml:AudienceRestriction><saml:Audience>{audience}</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AttributeStatement><saml:Attribute Name="email"><saml:AttributeValue>alice@openhelm.local</saml:AttributeValue></saml:Attribute><saml:Attribute Name="firstName"><saml:AttributeValue>Alice</saml:AttributeValue></saml:Attribute><saml:Attribute Name="lastName"><saml:AttributeValue>Chen</saml:AttributeValue></saml:Attribute><saml:Attribute Name="groups"><saml:AttributeValue>admins</saml:AttributeValue></saml:Attribute><saml:Attribute Name="roles"><saml:AttributeValue>superadmin</saml:AttributeValue></saml:Attribute></saml:AttributeStatement></saml:Assertion></samlp:Response>"##
        );

        let signing_key = RsaSigningKey::from_pkcs8_pem(TEST_KEY_PEM).unwrap();
        let ki = X509CertificateKeyInfoWriter::from_pem(TEST_CERT_PEM).unwrap();
        SignContext::new(&signing_key)
            .key_info_writer(&ki)
            .sign_template(&template)
            .unwrap()
            .output
    }

    #[test]
    fn start_login_produces_valid_deflated_authn_request() {
        let svc = SamlService::new();
        let cfg = test_config();
        let sp = cfg.sp_entity_id.as_deref().unwrap();
        let acs = "http://localhost:8080/api/v1/auth/saml/mock-saml/acs";
        let start = svc.start_login(&cfg, sp, acs).unwrap();
        assert!(start.request_id.starts_with("_openhelm_"));
        let parsed = Url::parse(&start.redirect_url).unwrap();
        let saml_req = parsed
            .query_pairs()
            .find(|(k, _)| k == "SAMLRequest")
            .unwrap()
            .1;
        let raw = BASE64_STD.decode(saml_req.as_bytes()).unwrap();
        let mut dec = DeflateDecoder::new(&raw[..]);
        let mut xml = String::new();
        dec.read_to_string(&mut xml).unwrap();
        assert!(xml.contains(&start.request_id));
        assert!(xml.contains(acs));
        assert!(xml.contains(sp));
    }

    #[test]
    fn verify_valid_signed_assertion_and_strip_groups() {
        let svc = SamlService::new();
        let cfg = test_config();
        let sp = cfg.sp_entity_id.as_deref().unwrap();
        let acs = "http://localhost:8080/api/v1/auth/saml/mock-saml/acs";
        let now = Utc::now();
        let signed = build_signed_response(
            "_req_1",
            sp,
            acs,
            now - Duration::minutes(1),
            now + Duration::minutes(5),
        );
        let ident = svc
            .verify_xml_and_extract(&cfg, &signed, sp, acs, "_req_1", now)
            .unwrap();
        assert_eq!(ident.email, "alice@openhelm.local");
        assert_eq!(ident.login, "alice");
        assert_eq!(ident.firstname, "Alice");
        assert_eq!(ident.lastname, "Chen");
        let claims_str = ident.raw_claims.to_string();
        assert!(!claims_str.contains("superadmin"));
        assert!(!claims_str.contains("\"groups\""));
    }

    #[test]
    fn rejects_tampered_assertion() {
        let svc = SamlService::new();
        let cfg = test_config();
        let sp = cfg.sp_entity_id.as_deref().unwrap();
        let acs = "http://localhost:8080/api/v1/auth/saml/mock-saml/acs";
        let now = Utc::now();
        let signed = build_signed_response(
            "_req_1",
            sp,
            acs,
            now - Duration::minutes(1),
            now + Duration::minutes(5),
        );
        let tampered = signed.replacen("alice@openhelm.local", "eve@openhelm.local", 1);
        let err = svc
            .verify_xml_and_extract(&cfg, &tampered, sp, acs, "_req_1", now)
            .unwrap_err();
        assert_eq!(err.http_status_code(), 401);
    }

    #[test]
    fn rejects_xsw_injected_assertion() {
        let svc = SamlService::new();
        let cfg = test_config();
        let sp = cfg.sp_entity_id.as_deref().unwrap();
        let acs = "http://localhost:8080/api/v1/auth/saml/mock-saml/acs";
        let now = Utc::now();
        let signed = build_signed_response(
            "_req_1",
            sp,
            acs,
            now - Duration::minutes(1),
            now + Duration::minutes(5),
        );
        let xsw = signed.replacen(
            "<saml:Assertion",
            r#"<saml:Assertion ID="_decoy"><saml:Issuer>http://localhost:8082/entityid</saml:Issuer><saml:Subject><saml:NameID>evil@openhelm.local</saml:NameID></saml:Subject></saml:Assertion><saml:Assertion"#,
            1,
        );
        let err = svc
            .verify_xml_and_extract(&cfg, &xsw, sp, acs, "_req_1", now)
            .unwrap_err();
        assert_eq!(err.http_status_code(), 401);
    }

    #[test]
    fn rejects_expired_wrong_audience_wrong_recipient_wrong_in_response_to() {
        let svc = SamlService::new();
        let cfg = test_config();
        let sp = cfg.sp_entity_id.as_deref().unwrap();
        let acs = "http://localhost:8080/api/v1/auth/saml/mock-saml/acs";
        let now = Utc::now();

        // Expired
        let expired = build_signed_response(
            "_req_1",
            sp,
            acs,
            now - Duration::minutes(20),
            now - Duration::minutes(5),
        );
        assert_eq!(
            svc.verify_xml_and_extract(&cfg, &expired, sp, acs, "_req_1", now)
                .unwrap_err()
                .http_status_code(),
            401
        );

        // Wrong Audience
        let wrong_aud = build_signed_response(
            "_req_1",
            "https://other-sp.example.com/metadata",
            acs,
            now - Duration::minutes(1),
            now + Duration::minutes(5),
        );
        assert_eq!(
            svc.verify_xml_and_extract(&cfg, &wrong_aud, sp, acs, "_req_1", now)
                .unwrap_err()
                .http_status_code(),
            401
        );

        // Wrong Recipient
        let wrong_rec = build_signed_response(
            "_req_1",
            sp,
            "http://localhost:8080/api/v1/auth/saml/other/acs",
            now - Duration::minutes(1),
            now + Duration::minutes(5),
        );
        assert_eq!(
            svc.verify_xml_and_extract(&cfg, &wrong_rec, sp, acs, "_req_1", now)
                .unwrap_err()
                .http_status_code(),
            401
        );

        // Wrong InResponseTo
        let wrong_irt = build_signed_response(
            "_req_other",
            sp,
            acs,
            now - Duration::minutes(1),
            now + Duration::minutes(5),
        );
        assert_eq!(
            svc.verify_xml_and_extract(&cfg, &wrong_irt, sp, acs, "_req_1", now)
                .unwrap_err()
                .http_status_code(),
            401
        );
    }
}
