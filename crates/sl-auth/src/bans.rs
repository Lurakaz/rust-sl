//! BanHandler's shared six-field user and IP lists.
use crate::preauth::BanDetails;
use sl_netlib::time::utc_ticks;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub enum BanType {
    UserId,
    Ip,
}

pub struct BanHandler {
    directory: PathBuf,
}

fn field(text: &str) -> String {
    text.replace(';', ":").replace(['\r', '\n'], "")
}

// Misc.ReplaceUnsafeCharacters operates on UTF-16 units.
fn safe(text: &str) -> String {
    text.encode_utf16()
        .map(|c| match c {
            59 => ':',
            32..=126 => c as u8 as char,
            _ => '?',
        })
        .collect()
}

fn parse(line: &str, kind: BanType) -> Option<(String, BanDetails)> {
    let mut fields = line.split(';');
    fields.next()?;
    let mut id = fields.next()?.trim().to_owned();
    if matches!(kind, BanType::UserId) && !id.contains('@') {
        id.push_str("@steam");
    }
    let expires = fields.next()?.trim().parse().ok()?;
    let reason = fields.next()?.to_owned();
    fields.next()?;
    fields.next()?.trim().parse::<i64>().ok()?;
    fields
        .next()
        .is_none()
        .then_some((id, BanDetails { expires, reason }))
}

impl BanHandler {
    pub fn open(directory: &Path) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        let store = Self {
            directory: directory.to_owned(),
        };
        for kind in [BanType::UserId, BanType::Ip] {
            store.update(kind, None)?;
        }
        Ok(store)
    }

    fn path(&self, kind: BanType) -> PathBuf {
        self.directory.join(match kind {
            BanType::UserId => "UserIdBans.txt",
            BanType::Ip => "IpBans.txt",
        })
    }

    // Lock a stable sibling across atomic replacement, including shared configs.
    fn update(&self, kind: BanType, replacement: Option<(&str, Option<&str>)>) -> io::Result<()> {
        let path = self.path(kind);
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_added_extension("lock"))?;
        lock.lock()?;
        let old = match fs::read_to_string(&path) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let now = utc_ticks();
        let mut lines: Vec<_> = old
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|line| {
                parse(line, kind).is_some_and(|(id, ban)| {
                    ban.expires > now && replacement.is_none_or(|(key, _)| key != id)
                })
            })
            .collect();
        if let Some((_, Some(line))) = replacement {
            lines.push(line);
        }
        let tmp = path.with_added_extension("tmp");
        fs::write(&tmp, lines.join("\r\n"))?;
        fs::rename(tmp, path)
    }

    pub fn issue(
        &self,
        kind: BanType,
        id: &str,
        nick: &str,
        issuer: &str,
        reason: &str,
        seconds: u32,
    ) -> io::Result<()> {
        let id = field(id);
        if id.is_empty() || (matches!(kind, BanType::Ip) && id.eq_ignore_ascii_case("localClient"))
        {
            return Ok(());
        }
        let issued = utc_ticks();
        let expires = issued + i64::from(seconds) * 10_000_000;
        let line = format!(
            "{};{id};{expires};{};{};{issued}",
            safe(nick),
            field(reason),
            safe(issuer)
        );
        let (key, _) = parse(&line, kind).unwrap();
        self.update(kind, Some((&key, Some(&line))))
    }

    /// BanHandler.RemoveBan.
    pub fn remove(&self, kind: BanType, id: &str) -> io::Result<()> {
        self.update(kind, Some((&field(id), None)))
    }

    pub fn query(&self, kind: BanType, id: &str) -> Option<BanDetails> {
        if id.is_empty() {
            return None;
        }
        let id = field(id);
        let data = fs::read_to_string(self.path(kind))
            .map_err(|e| {
                tracing::error!("Cannot read bans: {e}");
            })
            .ok()?;
        let (_, ban) = data
            .trim_start_matches('\u{feff}')
            .lines()
            .filter_map(|line| parse(line, kind))
            .find(|(key, _)| key == &id)?;
        if ban.expires > utc_ticks() {
            return Some(ban);
        }
        if let Err(e) = self.update(kind, None) {
            tracing::warn!("Cannot prune expired bans: {e}");
        }
        None
    }
}

#[test]
fn validate_replace_and_reopen_shared_bans() {
    use BanType::*;
    let dir = std::env::temp_dir().join(format!("sl-bans-{}", rand::random::<u64>()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("UserIdBans.txt");
    fs::write(
        &path,
        "\u{feff}old;123;9223372036854775807;original;admin;1\nbad\nexpired;2;100;;;1\nbad;3;x;;;y",
    )
    .unwrap();
    let store = BanHandler::open(&dir).unwrap();
    assert_eq!(store.query(UserId, "123@steam").unwrap().reason, "original");
    let before = utc_ticks();
    store
        .issue(UserId, "123@steam", "A;🦀", "Mód;", "new;\r\nreason", 60)
        .unwrap();
    store.issue(Ip, "localClient", "a", "b", "", 60).unwrap();
    assert!(store.query(Ip, "localClient").is_none());
    store
        .issue(Ip, "192.0.2.1", "a", "b", "ip reason", 120)
        .unwrap();
    let reopened = BanHandler::open(&dir).unwrap();
    let data = fs::read_to_string(&path).unwrap();
    assert_eq!(data.lines().count(), 1);
    assert!(data.starts_with("A:??;123@steam;"));
    assert!(data.contains(";new:reason;M?d:;"));
    let user = reopened.query(UserId, "123@steam").unwrap();
    assert!((before + 600_000_000..=utc_ticks() + 600_000_000).contains(&user.expires));
    assert_eq!(reopened.query(Ip, "192.0.2.1").unwrap().reason, "ip reason");
    reopened.remove(UserId, "someone@steam").unwrap();
    assert!(reopened.query(UserId, "123@steam").is_some());
    reopened.remove(UserId, "123@steam").unwrap();
    assert!(reopened.query(UserId, "123@steam").is_none());
    fs::remove_dir_all(dir).unwrap();
}
