use crate::date::date;
use crate::{
  Body, Content, Sent, ask, chunk, chunked_end, head_end, join_chunks, read_answer, read_head, respond,
};

fn status(text: &str) -> u16 {
  read_head(text.as_bytes()).err().map_or(0, |invalid| invalid.status)
}

#[test]
fn a_request() -> Result<(), crate::Invalid> {
  let text = b"\r\nPOST /a?b=1 HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\nX-Name:  Ana \r\n\r\nabc";
  assert_eq!(head_end(text), Some(text.len() - 3));
  let head = read_head(text.get(..text.len() - 3).unwrap_or_default())?;
  assert_eq!((&*head.method, &*head.target, head.minor), ("POST", "/a?b=1", 1));
  assert_eq!(head.body, Body::Length(3));
  assert!(head.keep && !head.expects);
  assert_eq!(head.headers.last(), Some(&("x-name".to_owned(), "Ana".to_owned())));
  assert_eq!(head_end(b"GET / HTTP/1.1\r\nHost: x\r\n"), None);
  Ok(())
}

#[test]
fn what_could_hide_another_request() {
  let with = |lines: &str| status(&format!("POST / HTTP/1.1\r\nHost: x\r\n{lines}\r\n"));
  assert_eq!(with("Content-Length: 3\r\nTransfer-Encoding: chunked\r\n"), 400);
  assert_eq!(with("Content-Length: 3\r\nContent-Length: 4\r\n"), 400);
  assert_eq!(with("Content-Length: 3, 4\r\n"), 400);
  assert_eq!(with("Content-Length: +3\r\n"), 400);
  assert_eq!(with("Content-Length: 99999999999999999999\r\n"), 400);
  assert_eq!(with("Transfer-Encoding: gzip, chunked\r\n"), 501);
  assert_eq!(with("Transfer-Encoding : chunked\r\n"), 400);
  assert_eq!(with("A: b\n"), 400);
  assert_eq!(with("Host: y\r\n"), 400);
  assert_eq!(with("Content-Length: 3\r\nContent-Length: 3\r\n"), 0);
  assert_eq!(status("GET / HTTP/1.1\r\n\r\n"), 400);
  assert_eq!(status("GET / HTTP/2.0\r\nHost: x\r\n\r\n"), 505);
  assert_eq!(status("hello\r\n\r\n"), 400);
}

#[test]
fn keep_alive() {
  let keeps = |text: &str| read_head(text.as_bytes()).is_ok_and(|head| head.keep);
  assert!(!keeps("GET / HTTP/1.1\r\nHost: x\r\nConnection: a, Close\r\n\r\n"));
  assert!(!keeps("GET / HTTP/1.0\r\n\r\n"));
  assert!(keeps("GET / HTTP/1.0\r\nConnection: keep-alive\r\n\r\n"));
}

#[test]
fn chunks() {
  let text = b"3;name=x\r\nabc\r\nA\r\n0123456789\r\n0\r\nLast: 1\r\n\r\nGET";
  let end = text.len() - 3;
  assert_eq!(chunked_end(text), Some(end));
  for cut in 0..end {
    assert_eq!(chunked_end(text.get(..cut).unwrap_or_default()), None, "{cut}");
  }
  assert_eq!(join_chunks(text), Ok(b"abc0123456789".to_vec()));
  for bad in ["x\r\n", "-1\r\n", "\r\n", "3\nabc\r\n", "3\r\nabcd\r\n", "fffffffffffffffff\r\n"] {
    assert_eq!(join_chunks(bad.as_bytes()).err().map(|invalid| invalid.status), Some(400), "{bad}");
    assert_eq!(chunked_end(bad.as_bytes()), Some(bad.len()));
  }
  assert_eq!(join_chunks(&[chunk(b"hi"), chunk(b"")].concat()), Ok(b"hi".to_vec()));
}

#[test]
fn a_response() {
  let text = |status, headers: &[(&str, &str)], content, keep| {
    respond(status, headers, content, keep).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
  };
  let day = ("Date", "x");
  assert_eq!(
    text(200, &[day], Content::Body(b"hi"), true).as_deref(),
    Ok("HTTP/1.1 200 OK\r\nDate: x\r\ncontent-length: 2\r\n\r\nhi")
  );
  assert_eq!(
    text(204, &[day], Content::Body(b""), false).as_deref(),
    Ok("HTTP/1.1 204 No Content\r\nDate: x\r\nconnection: close\r\n\r\n")
  );
  assert!(text(200, &[("a", "b\r\nc: d")], Content::Chunks, true).is_err());
  assert!(text(200, &[("a b", "c")], Content::Chunks, true).is_err());
  assert!(text(200, &[("Content-Length", "3")], Content::Chunks, true).is_err());
  assert!(text(99, &[], Content::Chunks, true).is_err());
}

#[test]
fn dates() {
  assert_eq!(date(784_111_777), "Sun, 06 Nov 1994 08:49:37 GMT");
  assert_eq!(date(951_782_400), "Tue, 29 Feb 2000 00:00:00 GMT");
  assert_eq!(date(0), "Thu, 01 Jan 1970 00:00:00 GMT");
}

#[test]
fn what_a_server_answers() {
  let body = |text: &str| read_answer(text.as_bytes()).map(|answer| (answer.status, answer.body));
  assert_eq!(body("HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n"), Ok((200, Some(Body::Length(3)))));
  assert_eq!(body("HTTP/1.1 200\r\nTransfer-Encoding: chunked\r\n\r\n"), Ok((200, Some(Body::Chunked))));
  assert_eq!(body("HTTP/1.0 200 OK\r\n\r\n"), Ok((200, None)));
  assert_eq!(
    body("HTTP/1.1 304 Not Modified\r\nContent-Length: 9\r\n\r\n"),
    Ok((304, Some(Body::Length(0))))
  );
  let both = "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n";
  for bad in
    [both, "HTTP/1.1 999 OK\r\n\r\n", "HTTP/2 200 OK\r\n\r\n", "220 mail\r\n\r\n", "HTTP/1.1 200 OK\n\n"]
  {
    assert!(body(bad).is_err(), "{bad}");
  }
}

#[test]
fn a_request_of_this_side() {
  let text = |method, target, headers: &[(&str, &str)], sent| {
    ask(method, target, headers, sent, false).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
  };
  assert_eq!(
    text("QUERY", "/a?b=1", &[("host", "x")], Sent::Body(b"hi")).as_deref(),
    Ok("QUERY /a?b=1 HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\nconnection: close\r\n\r\nhi")
  );
  assert!(text("GET", "/a b", &[], Sent::Nothing).is_err());
  assert!(text("GET", "/a\r\nx: y", &[], Sent::Nothing).is_err());
  assert!(text("GET /", "/a", &[], Sent::Nothing).is_err());
  assert!(text("GET", "/", &[("a", "b\r\nc: d")], Sent::Nothing).is_err());
  assert!(text("GET", "/", &[("Content-Length", "1")], Sent::Nothing).is_err());
}
