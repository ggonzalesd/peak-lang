//! The connections that Peak encrypts, against servers of rustls. What they have
//! to do is in `tls/tls.test.peak`.

#![expect(clippy::unwrap_used, reason = "a server that does not start has to stop the test")]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use rustls::pki_types::PrivateKeyDer;
use rustls::version::{TLS12, TLS13};
use rustls::{ServerConfig, ServerConnection, StreamOwned, SupportedProtocolVersion};

type Secure = BufReader<StreamOwned<ServerConnection, TcpStream>>;

struct Identity {
  pem: String,
  certificate: rcgen::Certificate,
  key: KeyPair,
}

fn identity(last_year: i32) -> Identity {
  let mut params = CertificateParams::new(vec!["localhost".into(), "a.test".into()]).unwrap();
  params.not_after = date_time_ymd(last_year, 1, 1);
  let key = KeyPair::generate().unwrap();
  let certificate = params.self_signed(&key).unwrap();
  Identity { pem: certificate.pem(), certificate, key }
}

fn config(identity: &Identity, version: &'static SupportedProtocolVersion) -> Arc<ServerConfig> {
  #[expect(deprecated, reason = "the same provider as crates/net")]
  let provider = Arc::new(rustls::crypto::ring::default_provider());
  let key = PrivateKeyDer::try_from(identity.key.serialize_der()).unwrap();
  let config = ServerConfig::builder_with_provider(provider)
    .with_protocol_versions(&[version])
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![identity.certificate.der().clone()], key);
  Arc::new(config.unwrap())
}

/// Each connection has its own thread. It gives the port.
fn serve(answer: impl Fn(TcpStream) + Send + Sync + 'static) -> String {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let port = listener.local_addr().unwrap().port();
  let answer = Arc::new(answer);
  std::thread::spawn(move || {
    for stream in listener.incoming().flatten() {
      let answer = Arc::clone(&answer);
      std::thread::spawn(move || answer(stream));
    }
  });
  port.to_string()
}

fn serve_tls(config: Arc<ServerConfig>, answer: impl Fn(&mut Secure) + Send + Sync + 'static) -> String {
  serve(move |stream| {
    let connection = ServerConnection::new(Arc::clone(&config)).unwrap();
    answer(&mut BufReader::new(StreamOwned::new(connection, stream)));
  })
}

fn goodbye(stream: &mut Secure) {
  stream.get_mut().conn.send_close_notify();
  let _ = stream.get_mut().flush();
}

/// Gives back each line, until the client leaves.
fn echo(stream: &mut Secure) {
  let mut line = String::new();
  while stream.read_line(&mut line).is_ok_and(|count| count > 0) {
    let answer = format!("{}!\n", line.trim_end());
    if stream.get_mut().write_all(answer.as_bytes()).is_err() {
      return;
    }
    line.clear();
  }
  goodbye(stream);
}

/// The body is the number of the connection. `/down` goes to a server without
/// TLS.
fn http(stream: &mut Secure, number: usize) {
  loop {
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
      if !stream.read_line(&mut head).is_ok_and(|count| count > 0) {
        return;
      }
    }
    let (status, header) = if head.starts_with("GET /down ") {
      ("302 Found", "location: http://localhost/\r\n")
    } else {
      ("200 OK", "")
    };
    let body = number.to_string();
    let answer = format!("HTTP/1.1 {status}\r\n{header}content-length: {}\r\n\r\n{body}", body.len());
    if stream.get_mut().write_all(answer.as_bytes()).is_err() {
      return;
    }
  }
}

#[test]
fn a_client_encrypts() {
  let (good, old) = (identity(4000), identity(2001));
  let connections = AtomicUsize::new(0);
  let silent = TcpListener::bind("127.0.0.1:0").unwrap();
  let ports = [
    ("ECHO", serve_tls(config(&good, &TLS13), echo)),
    ("ECHO_12", serve_tls(config(&good, &TLS12), echo)),
    ("EXPIRED", serve_tls(config(&old, &TLS13), echo)),
    (
      "HTTPS",
      serve_tls(config(&good, &TLS13), move |stream| {
        http(stream, connections.fetch_add(1, Ordering::Relaxed))
      }),
    ),
    // It leaves without a goodbye.
    (
      "CUT",
      serve_tls(config(&good, &TLS13), |stream| {
        let _ = stream.get_mut().write_all(b"half");
      }),
    ),
    (
      "PLAIN",
      serve(|mut stream| {
        let _ = stream.write_all(b"ready\nfalse answer\n");
        let _ = BufReader::new(stream).read_line(&mut String::new());
      }),
    ),
    ("SILENT", silent.local_addr().unwrap().port().to_string()),
  ];
  let output = Command::new(env!("CARGO_BIN_EXE_peak"))
    .args(["test", "tests/tls/tls.test.peak"])
    .env("NO_COLOR", "1")
    .env("CERTIFICATE", &good.pem)
    .env("EXPIRED_CERTIFICATE", &old.pem)
    .envs(ports)
    .output()
    .unwrap();
  let (out, errors) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
  assert!(output.status.success(), "{out}{errors}");
}
