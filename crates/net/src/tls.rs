//! Certificates, and what each side of an encrypted connection accepts.

use std::fmt::{Debug, Formatter};
use std::sync::{Arc, OnceLock};

use rustls::client::verify_server_name;
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::server::{ClientHello, ParsedCertificate, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::{AlertDescription, CertificateError, ClientConfig, Error, RootCertStore, ServerConfig};

use crate::{Kind, Problem};

impl Problem {
  pub(crate) fn tls(message: impl Into<String>) -> Self {
    Self::new(Kind::Tls, message)
  }
}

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

fn provider() -> Arc<CryptoProvider> {
  static PROVIDER: OnceLock<Arc<CryptoProvider>> = OnceLock::new();
  Arc::clone(PROVIDER.get_or_init(|| Arc::new(aws_lc_rs::default_provider())))
}

fn certificates(pem: &str) -> Result<Vec<CertificateDer<'static>>, Problem> {
  let found: Result<Vec<_>, _> = CertificateDer::pem_slice_iter(pem.as_bytes()).collect();
  match found {
    Ok(found) if !found.is_empty() => Ok(found),
    Ok(_) => Err(Problem::tls("there is no certificate in PEM")),
    Err(_) => Err(Problem::tls("the certificate is not valid PEM")),
  }
}

fn identity(chain: &str, key: &str) -> Result<Arc<CertifiedKey>, Problem> {
  let chain = certificates(chain)?;
  let key = PrivateKeyDer::from_pem_slice(key.as_bytes())
    .map_err(|_| Problem::tls("there is no private key in PEM, or it has a password"))?;
  let made = CertifiedKey::from_der(chain, key, &provider()).map_err(|error| match error {
    Error::InconsistentKeys(_) => Problem::tls("the private key is not the one of the certificate"),
    Error::InvalidCertificate(_) => Problem::tls("the certificate is damaged"),
    _ => Problem::tls("the private key is damaged, or of a type that is not supported"),
  })?;
  Ok(Arc::new(made))
}

/// Whether these texts are a certificate and its key.
pub fn check_identity(chain: &str, key: &str) -> Result<(), Problem> {
  identity(chain, key).map(drop)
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

/// A certificate that only signs itself, and its key.
pub fn make_identity(names: Vec<String>) -> Result<(String, String), Problem> {
  let failed = |error: rcgen::Error| Problem::tls(error.to_string());
  let made = rcgen::generate_simple_self_signed(names).map_err(failed)?;
  Ok((made.cert.pem(), made.signing_key.serialize_pem()))
}

/// Chooses by the name that the client asks for. The first one is for the rest.
struct Identities(Vec<Arc<CertifiedKey>>);

impl Debug for Identities {
  fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
    write!(formatter, "Identities({})", self.0.len())
  }
}

fn is_for(identity: &CertifiedKey, name: &ServerName<'_>) -> bool {
  let certificate = identity.cert.first().and_then(|found| ParsedCertificate::try_from(found).ok());
  certificate.is_some_and(|certificate| verify_server_name(&certificate, name).is_ok())
}

impl ResolvesServerCert for Identities {
  fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
    let name = hello.server_name().filter(|_| self.0.len() > 1);
    let name = name.and_then(|name| ServerName::try_from(name).ok());
    let found = name.and_then(|name| self.0.iter().find(|identity| is_for(identity, &name)));
    found.or_else(|| self.0.first()).cloned()
  }
}

/// Each certificate goes before its key.
pub fn server_config(texts: &[String]) -> Result<Arc<ServerConfig>, Problem> {
  let pairs = texts.as_chunks::<2>().0;
  let identities: Result<Vec<_>, _> = pairs.iter().map(|[chain, key]| identity(chain, key)).collect();
  let identities = identities?;
  if identities.is_empty() {
    return Err(Problem::tls("a server needs an identity"));
  }
  let config = ServerConfig::builder_with_provider(provider())
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_cert_resolver(Arc::new(Identities(identities)));
  Ok(Arc::new(config))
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
