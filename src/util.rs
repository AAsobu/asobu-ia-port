//! Small tools for the other files: the time, identifiers, making text safe to print, and writing files whole.

use serde_json::Value;
use std::{
    collections::hash_map::{DefaultHasher, RandomState},
    fs::{self, File},
    hash::{BuildHasher, Hasher},
    io::{self, Write},
    path::Path,
    thread::sleep,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Seconds since 1970, UTC.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// 32 hexadecimal digits that will not repeat. Not a password.
pub fn random_id() -> String {
    let part = || {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        h.write_u32(std::process::id());
        h.finish()
    };
    format!("{:016x}{:016x}", part(), part())
}

/// Whether [`random_id`] could have made it.
pub fn is_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// Same value, same text, whatever the order of its keys.
fn canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for k in keys {
                out.push_str(&Value::from(k.as_str()).to_string());
                out.push(':');
                canonical(&m[k], out);
                out.push(',');
            }
            out.push('}');
        }
        Value::Array(l) => {
            out.push('[');
            for x in l {
                canonical(x, out);
                out.push(',');
            }
            out.push(']');
        }
        _ => out.push_str(&v.to_string()),
    }
}

/// A short mark that changes when `v` does. It detects changes; it is not cryptography.
pub fn mark(key: &str, v: &Value) -> String {
    let mut text = String::new();
    canonical(v, &mut text);
    let mut h = DefaultHasher::new();
    h.write(key.as_bytes());
    h.write_u8(0);
    h.write(text.as_bytes());
    format!("{:016x}", h.finish())
}

/// Does not show, or changes the order of what is around it.
fn sneaky(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
            | '\u{2800}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// Text somebody else wrote, ready to be shown: nothing invisible and at most `max` letters.
pub fn clip(text: &str, max: usize) -> String {
    let text: String = text.chars().filter(|c| !sneaky(*c)).take(max).collect();
    text.trim().to_owned()
}

/// Text somebody else wrote, safe to print or draw on one line: characters that do not show, that
/// reorder the text or that a console would obey are written out, like `\u{202e}`.
pub fn visible(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if sneaky(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

pub const INSIST: u32 = 20;
/// While another process is replacing a file, Windows can refuse it for an instant.
pub fn insist<T>(times: u32, mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 1..times {
        match f() {
            // 32 and 33: somebody has it open or locked, an antivirus for example.
            Err(e)
                if cfg!(windows)
                    && (e.kind() == io::ErrorKind::PermissionDenied
                        || matches!(e.raw_os_error(), Some(32 | 33))) =>
            {
                sleep(Duration::from_millis(10))
            }
            r => return r,
        }
    }
    f()
}

/// A file of the port itself. Damaged text is read as it can, and then it does not parse.
pub fn read_text(path: &Path) -> io::Result<Option<String>> {
    Ok(read(path)?.map(|b| String::from_utf8_lossy(&b).into_owned()))
}

/// `None` if there is no such file.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match insist(INSIST, || fs::read(path)) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes beside the file and renames over it, so a cut never leaves half a file. `sure` also waits
/// for the disk, in case the power goes: slow, and not worth it for what is only for show.
pub fn write_whole(path: &Path, bytes: &[u8], sure: bool) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    write_through(&path.with_file_name(name), path, bytes, sure, INSIST)
}
/// The same for a file that is not in a folder of the port: another file of the person could have the
/// usual name, and the file itself could be a link to where it really is.
pub fn write_theirs(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let link = fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
    let real = if link {
        fs::canonicalize(path)?
    } else {
        path.to_owned()
    };
    let mut name = real.file_name().unwrap_or_default().to_owned();
    name.push(".ia-port.tmp");
    write_through(&real.with_file_name(name), &real, bytes, true, INSIST)
}
/// The same, saying which file to use on the way.
pub fn write_through(
    tmp: &Path,
    path: &Path,
    bytes: &[u8],
    sure: bool,
    times: u32,
) -> io::Result<()> {
    let mut f = insist(times, || File::create(tmp))?;
    // A file only its owner can read stays that way. Before writing, or others could read it meanwhile.
    #[cfg(unix)]
    if let Ok(m) = fs::metadata(path) {
        f.set_permissions(m.permissions())?;
    }
    f.write_all(bytes)?;
    if sure {
        f.sync_all()?;
    }
    drop(f);
    insist(times, || fs::rename(tmp, path))
}

/// JSON with only ASCII characters: it survives any console.
pub fn ascii(v: &Value) -> String {
    let mut out = String::new();
    for c in v.to_string().chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for u in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}
