//! The certificates that a client trusts.

use std::sync::{Arc, OnceLock};

use rustls::crypto::{CryptoProvider, ring};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls::{AlertDescription, CertificateError, ClientConfig, Error, RootCertStore};

use crate::Problem;

impl From<Error> for Problem {
  fn from(error: Error) -> Self {
    Self::tls(match error {
      Error::InvalidCertificate(reason) => certificate_text(&reason),
      Error::AlertReceived(alert) => alert_text(alert),
      Error::InvalidMessage(_) => "the other side does not speak TLS".to_owned(),
      Error::PeerIncompatible(_) => "both sides have no version or cipher of TLS in common".to_owned(),
      other => other.to_string(),
    })
  }
}

fn certificate_text(reason: &CertificateError) -> String {
  match reason {
    CertificateError::Expired | CertificateError::ExpiredContext { .. } => "its certificate has expired",
    CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
      "its certificate is not valid yet"
    }
    CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
      "its certificate is for another name"
    }
    CertificateError::UnknownIssuer => "its certificate comes from nobody that this side trusts",
    CertificateError::Revoked => "its certificate was revoked",
    other => return format!("its certificate is not valid: {other}"),
  }
  .to_owned()
}

fn alert_text(alert: AlertDescription) -> String {
  match alert {
    AlertDescription::UnknownCA | AlertDescription::BadCertificate | AlertDescription::CertificateUnknown => {
      "the other side does not trust this certificate".to_owned()
    }
    other => format!("the other side ended it: {other:?}"),
  }
}

// With aws-lc it would also have post-quantum keys, and 2 MB more.
#[expect(deprecated, reason = "rustls prefers a provider with post-quantum keys")]
fn provider() -> Arc<CryptoProvider> {
  static PROVIDER: OnceLock<Arc<CryptoProvider>> = OnceLock::new();
  Arc::clone(PROVIDER.get_or_init(|| Arc::new(ring::default_provider())))
}

fn certificates(pem: &str) -> Result<Vec<CertificateDer<'static>>, Problem> {
  let found: Result<Vec<_>, _> = CertificateDer::pem_slice_iter(pem.as_bytes()).collect();
  match found {
    Ok(found) if !found.is_empty() => Ok(found),
    Ok(_) => Err(Problem::tls("there is no certificate in PEM")),
    Err(_) => Err(Problem::tls("the certificate is not valid PEM")),
  }
}

/// Whether the text has certificates that a client can trust.
pub fn check_authority(pem: &str) -> Result<(), Problem> {
  add_authority(&mut RootCertStore::empty(), pem)
}

fn add_authority(roots: &mut RootCertStore, pem: &str) -> Result<(), Problem> {
  for certificate in certificates(pem)? {
    roots.add(certificate).map_err(|_| Problem::tls("the certificate is damaged"))?;
  }
  Ok(())
}

/// The certificates of the system, which are read only once.
fn system_roots() -> &'static RootCertStore {
  static ROOTS: OnceLock<RootCertStore> = OnceLock::new();
  ROOTS.get_or_init(|| {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    roots
  })
}

fn trusting(roots: RootCertStore) -> Result<Arc<ClientConfig>, Problem> {
  if roots.is_empty() {
    return Err(Problem::tls("this system has no certificates to trust"));
  }
  let config = ClientConfig::builder_with_provider(provider())
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots)
    .with_no_client_auth();
  Ok(Arc::new(config))
}

/// Trusts the system, and also these. It can read files.
pub fn client_config(extra: &[String]) -> Result<Arc<ClientConfig>, Problem> {
  // A shared one also remembers the servers, whose next connection is faster.
  static COMMON: OnceLock<Result<Arc<ClientConfig>, Problem>> = OnceLock::new();
  if extra.is_empty() {
    return COMMON.get_or_init(|| trusting(system_roots().clone())).clone();
  }
  let mut roots = system_roots().clone();
  for pem in extra {
    add_authority(&mut roots, pem)?;
  }
  trusting(roots)
}
