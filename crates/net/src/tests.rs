use std::io::{Read, Write};
use std::net::TcpListener as Plain;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::buffer::Buffer;
use crate::*;

const ALL: Want = Want::Rest(1 << 30);

/// An operation, and what receives its ring.
fn operation(ms: u64) -> (Operation, Arc<Slot>, Receiver<()>) {
  let (sender, receiver) = channel();
  let due = (ms > 0).then(|| Instant::now() + Duration::from_millis(ms));
  let ring = Box::new(move || {
    let _ = sender.send(());
  });
  let operation = Operation::new(Reactor::get().unwrap(), due, ring);
  let slot = operation.slot();
  (operation, slot, receiver)
}

fn answer(slot: &Slot, receiver: &Receiver<()>) -> Result<Answer, Problem> {
  receiver.recv_timeout(Duration::from_secs(5)).unwrap();
  slot.take().unwrap()
}

fn bytes(answer: Result<Answer, Problem>) -> Result<Vec<u8>, Kind> {
  match answer {
    Ok(Answer::Bytes(bytes)) => Ok(bytes),
    Ok(_) => panic!("not bytes"),
    Err(problem) => Err(problem.kind),
  }
}

fn read(stream: &Arc<Stream>, want: Want, ms: u64) -> Result<Vec<u8>, Kind> {
  let (operation, slot, receiver) = operation(ms);
  stream.read(want, operation);
  bytes(answer(&slot, &receiver))
}

fn connect(address: SocketAddr) -> Result<Arc<Stream>, Problem> {
  let (operation, slot, receiver) = operation(2000);
  let connecting = Connecting::new(Reactor::get().unwrap(), Options::default(), None, operation);
  connecting.begin(Ok([address].into()));
  match answer(&slot, &receiver)? {
    Answer::Stream(Some(stream)) => Ok(stream),
    _ => panic!("not a stream"),
  }
}

/// A stream, and the other side without the reactor.
fn pair() -> (Arc<Stream>, std::net::TcpStream) {
  let listener = Plain::bind("127.0.0.1:0").unwrap();
  let stream = connect(listener.local_addr().unwrap()).unwrap();
  (stream, listener.accept().unwrap().0)
}

#[test]
fn a_buffer_gives_what_each_read_wants() {
  let mut buffer = Buffer::default();
  buffer.add(b"one\ntwo");
  assert_eq!(buffer.answer(Want::Line(10), false), Some(Ok(b"one\n".to_vec())));
  assert_eq!(buffer.answer(Want::Line(10), false), None);
  assert_eq!(buffer.answer(Want::Exact(5), false), None);
  buffer.add(b"\nthree");
  assert_eq!(buffer.answer(Want::Line(10), false), Some(Ok(b"two\n".to_vec())));
  let taken = buffer.answer(Want::Some(3), false).unwrap().unwrap();
  assert_eq!(taken, b"thr");
  buffer.give_back(taken);
  assert!(buffer.answer(Want::Rest(4), false).unwrap().is_err());
  assert!(buffer.answer(Want::Line(3), false).unwrap().is_err());
  assert!(buffer.answer(Want::Exact(6), true).unwrap().is_err());
  assert_eq!(buffer.answer(Want::Line(10), true), Some(Ok(b"three".to_vec())));
  assert_eq!(buffer.answer(Want::Some(3), true), Some(Ok(Vec::new())));
}

#[test]
fn a_read_that_leaves_loses_nothing() {
  let (stream, mut other) = pair();
  let (first, slot, _receiver) = operation(0);
  let id = first.id();
  stream.read(Want::Some(10), first);
  assert!(!stream.leave(id, &slot));
  assert_eq!(read(&stream, Want::Some(10), 20), Err(Kind::TimedOut));
  let (second, slot, receiver) = operation(0);
  let id = second.id();
  stream.read(Want::Exact(4), second);
  other.write_all(b"abcdef").unwrap();
  receiver.recv().unwrap();
  // Its answer came, but nobody took it.
  assert!(stream.leave(id, &slot));
  drop(other);
  assert_eq!(read(&stream, ALL, 0), Ok(b"abcdef".to_vec()));
  assert_eq!(read(&stream, Want::Some(1), 0), Ok(Vec::new()));
  stream.close();
  assert_eq!(read(&stream, Want::Some(1), 0), Err(Kind::Closed));
}

#[test]
fn a_large_write_waits_for_the_other_side() {
  let (stream, mut other) = pair();
  let large = vec![7; 20_000_000];
  let (operation, slot, receiver) = operation(0);
  stream.write(large.clone(), operation);
  stream.finish();
  assert!(receiver.try_recv().is_err());
  let mut found = Vec::new();
  other.read_to_end(&mut found).unwrap();
  assert!(found == large);
  assert!(matches!(answer(&slot, &receiver), Ok(Answer::Written)));
}

#[test]
fn a_closed_port_refuses() {
  let address = Plain::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
  assert_eq!(connect(address).err().map(|problem| problem.kind), Some(Kind::Refused));
}

#[test]
fn a_listener_keeps_the_connection_that_nobody_took() {
  let reactor = Reactor::get().unwrap();
  let binding = Binding { backlog: 8, reuse_port: false, only_ipv6: false, options: Options::default() };
  let listener = Listener::open(reactor, "127.0.0.1:0".parse().unwrap(), &binding).unwrap();
  let (first, slot, receiver) = operation(0);
  let id = first.id();
  listener.accept(first);
  let client = connect(listener.local).unwrap();
  receiver.recv().unwrap();
  assert!(listener.leave(id, &slot));
  let (second, slot, receiver) = operation(0);
  listener.accept(second);
  let Ok(Answer::Stream(Some(stream))) = answer(&slot, &receiver) else { panic!("not a stream") };
  assert_eq!(stream.remote, client.local);
  let (third, slot, receiver) = operation(0);
  listener.accept(third);
  listener.close();
  assert!(matches!(answer(&slot, &receiver), Ok(Answer::Stream(None))));
}

#[test]
fn a_client_can_ask_and_say_goodbye_at_once() {
  let (certificate, key) = make_identity(vec!["localhost".into()]).unwrap();
  let binding = Binding { backlog: 8, reuse_port: false, only_ipv6: false, options: Options::default() };
  let listener = Listener::open(Reactor::get().unwrap(), "127.0.0.1:0".parse().unwrap(), &binding).unwrap();
  listener.secure(server_config(&[certificate.clone(), key]).unwrap());
  let (accepts, slot, receiver) = operation(0);
  listener.accept(accepts);
  let mut socket = std::net::TcpStream::connect(listener.local).unwrap();
  let config = client_config(&[certificate]).unwrap();
  let mut client = rustls::ClientConnection::new(config, "localhost".try_into().unwrap()).unwrap();
  client.write_tls(&mut socket).unwrap();
  while client.is_handshaking() {
    client.read_tls(&mut socket).unwrap();
    client.process_new_packets().unwrap();
  }
  client.writer().write_all(b"hello").unwrap();
  client.send_close_notify();
  let mut together = Vec::new();
  while client.wants_write() {
    client.write_tls(&mut together).unwrap();
  }
  socket.write_all(&together).unwrap();
  let Ok(Answer::Stream(Some(stream))) = answer(&slot, &receiver) else { panic!("not a stream") };
  assert_eq!(read(&stream, ALL, 2000), Ok(b"hello".to_vec()));
}
