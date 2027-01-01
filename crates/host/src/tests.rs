use super::*;

fn job(operation: &str, numbers: &[i64], texts: &[&str]) -> Job {
  let texts = texts.iter().map(|&text| text.to_owned()).collect();
  Job { operation: operation.to_owned(), numbers: numbers.to_vec(), texts, bytes: Vec::new() }
}

fn run(host: &mut Host, job: Job) -> Reply {
  let number = host.start(job);
  let (found, reply) = host.wait(Duration::from_secs(10)).unwrap();
  assert_eq!(found, number);
  reply
}

#[test]
fn writes_keep_their_order() {
  let mut host = Host::new(Vec::new());
  let folder = run(&mut host, job("temp_dir", &[], &[])).texts.remove(0);
  let path = format!("{folder}/a.txt");
  let file = run(&mut host, job("create", &[0], &[&path])).numbers[1];
  for i in 0..500 {
    host.start(job("file.write", &[file], &[&format!("{i} ")]));
  }
  for _ in 0..500 {
    assert_eq!(host.wait(Duration::from_secs(10)).unwrap().1.numbers, [0]);
  }
  let expected: String = (0..500).map(|i| format!("{i} ")).collect();
  assert_eq!(run(&mut host, job("read_text", &[], &[&path])).texts, [expected]);
  host.call(&job("close", &[file], &[]));
  assert_eq!(run(&mut host, job("file.write", &[file], &["a"])).texts, ["The file is closed"]);
  assert_eq!(host.call(&job("remove_temp", &[], &[&folder])).numbers, [0]);
}

#[test]
fn an_abandoned_file_closes() {
  let mut host = Host::new(Vec::new());
  let number = host.start(job("open", &[], &["Cargo.toml"]));
  host.abandon(number);
  assert_eq!(host.wait(Duration::from_secs(10)), None);
  assert!(host.files.is_empty() && host.abandoned.is_empty());
}

#[test]
#[cfg(unix)]
fn a_process_can_ignore_a_long_input() {
  let mut host = Host::new(Vec::new());
  let mut start = job("spawn", &[1, 0], &["true", ""]);
  start.bytes = vec![b'a'; 1 << 20];
  let process = host.call(&start).numbers[1];
  assert_eq!(run(&mut host, job("process.output", &[process], &[])).numbers, [0, 0]);
}

#[test]
#[cfg(unix)]
fn killing_ends_the_wait() {
  let mut host = Host::new(Vec::new());
  let process = host.call(&job("spawn", &[0, 1], &["sleep", "", "60"])).numbers[1];
  let number = host.start(job("process.wait", &[process], &[]));
  host.call(&job("kill", &[process], &[]));
  assert_eq!(host.wait(Duration::from_secs(10)), Some((number, Reply::numbers(&[137]))));
}
