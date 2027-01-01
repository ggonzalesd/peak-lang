//! Operations with the name of a file or a folder.

use std::fs::{self, File, FileType, Metadata, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::files::contents;
use crate::{Failure, Job, Outcome, Reply, Worked, text};

pub fn work(job: &Job) -> Worked {
  let path = Path::new(job.text(0));
  let done = Reply::numbers(&[]);
  let reply = match &*job.operation {
    "open" => {
      let file = File::open(path)?;
      // Opening a folder works in Linux, and reading it fails.
      if file.metadata()?.is_dir() {
        return Err(std::io::Error::from(ErrorKind::IsADirectory).into());
      }
      return Ok(Outcome::Opened(file));
    }
    "create" => return Ok(Outcome::Opened(create(path, job.number(0))?)),
    "read_text" => Reply::text(text(fs::read(path)?)?),
    "read_bytes" => Reply { numbers: vec![0], texts: Vec::new(), bytes: fs::read(path)? },
    "write" => {
      create(path, job.number(0))?.write_all(contents(job, 1))?;
      done
    }
    "exists" => Reply::numbers(&[i64::from(path.try_exists()?)]),
    "info" => info(&fs::metadata(path)?),
    "list" => list(path)?,
    "create_dir" => {
      fs::create_dir_all(path)?;
      done
    }
    "copy" => {
      copy(path, Path::new(job.text(1)), job.number(0) != 0)?;
      done
    }
    "move" => {
      fs::rename(path, job.text(1))?;
      done
    }
    "remove" => {
      fs::remove_file(path)?;
      done
    }
    "remove_dir" => {
      if job.number(0) != 0 {
        fs::remove_dir_all(path)?
      } else {
        fs::remove_dir(path)?
      }
      done
    }
    "temp_dir" => Reply::text(text(temp_dir()?.into_os_string().into_encoded_bytes())?),
    other => return Err(Failure::other(format!("Unknown operation '{other}'"))),
  };
  Ok(Outcome::Reply(reply))
}

/// The modes are the ones of `fopen`: `w`, `a` and `wx`.
fn create(path: &Path, mode: i64) -> std::io::Result<File> {
  let mut options = OpenOptions::new();
  match mode {
    0 => options.write(true).create(true).truncate(true),
    1 => options.append(true).create(true),
    _ => options.write(true).create_new(true),
  };
  options.open(path)
}

/// 0 for a file, 1 for a folder, 2 for a link and 3 for the others.
fn kind(kind: FileType) -> i64 {
  match kind {
    _ if kind.is_file() => 0,
    _ if kind.is_dir() => 1,
    _ if kind.is_symlink() => 2,
    _ => 3,
  }
}

fn info(data: &Metadata) -> Reply {
  let modified = data.modified().ok().map_or(0, |time| match time.duration_since(UNIX_EPOCH) {
    Ok(time) => i64::try_from(time.as_millis()).unwrap_or(i64::MAX),
    Err(before) => i64::try_from(before.duration().as_millis()).map_or(i64::MIN, |time| -time),
  });
  Reply::numbers(&[kind(data.file_type()), i64::try_from(data.len()).unwrap_or(i64::MAX), modified])
}

/// By name, because the system has no order.
fn list(path: &Path) -> Result<Reply, Failure> {
  let mut entries = Vec::new();
  for entry in fs::read_dir(path)? {
    let entry = entry?;
    let name = entry.file_name();
    let Some(name) = name.to_str() else {
      return Err(Failure::other(format!("The name of '{}' is not UTF-8", name.display())));
    };
    entries.push((name.to_owned(), kind(entry.file_type()?)));
  }
  entries.sort();
  let mut reply = Reply::numbers(&[]);
  for (name, kind) in entries {
    reply.texts.push(name);
    reply.numbers.push(kind);
  }
  Ok(reply)
}

fn copy(from: &Path, to: &Path, replaces: bool) -> std::io::Result<()> {
  if replaces {
    // Writing a file over itself would leave it empty.
    if let (Ok(from), Ok(to)) = (from.canonicalize(), to.canonicalize())
      && from == to
    {
      return Err(std::io::Error::other("Cannot copy a file to itself"));
    }
    return fs::copy(from, to).map(|_| ());
  }
  let mut source = File::open(from)?;
  let mut target = create(to, 2)?;
  std::io::copy(&mut source, &mut target)?;
  target.set_permissions(source.metadata()?.permissions())
}

/// A new folder that only this user can open.
fn temp_dir() -> std::io::Result<PathBuf> {
  let mut number = UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos());
  loop {
    let path = std::env::temp_dir().join(format!("peak-{}-{number:x}", std::process::id()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(&path) {
      Ok(()) => return Ok(path),
      Err(error) if error.kind() == ErrorKind::AlreadyExists => number = number.wrapping_add(1),
      Err(error) => return Err(error),
    }
  }
}
