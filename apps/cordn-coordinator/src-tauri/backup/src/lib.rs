use age::{scrypt, Decryptor, Encryptor};
use anyhow::{ensure, Context, Result};
use flate2::{bufread::GzDecoder, write::GzEncoder, Compression};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::{NamedTempFile, TempDir};
use zeroize::Zeroizing;

const JSON_MAX: u64 = 65536;
const DB_MAX: u64 = 8 * 1024 * 1024 * 1024 - 1;
const TOTAL_MAX: u64 = 16 * 1024 * 1024 * 1024;
pub const MAX: usize = 5;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub app: String,
    pub timestamp: u64,
    pub count: usize,
    pub instances: Vec<Entry>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub config: u64,
    pub database: u64,
    pub schedule: bool,
}

pub struct Record {
    pub name: String,
    pub config: Vec<u8>,
    pub key: Zeroizing<String>,
    pub database: PathBuf,
}
pub struct Staged {
    pub manifest: Manifest,
    pub records: Vec<Record>,
    _dir: TempDir,
}

fn private(root: &Path) -> Result<TempDir> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    Ok(builder.prefix(".setup-").tempdir_in(root)?)
}

impl Manifest {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1
                && self.count == self.instances.len()
                && (1..=MAX).contains(&self.count)
                && !self.app.is_empty()
                && self.app.len() <= 64
                && !self.app.chars().any(char::is_control),
            "Unsupported or invalid backup manifest"
        );
        let mut total = 0;
        for e in &self.instances {
            ensure!(
                !e.schedule
                    && !e.name.trim().is_empty()
                    && e.name.len() <= 512
                    && !e.name.chars().any(char::is_control)
                    && (1..=JSON_MAX).contains(&e.config)
                    && (1..=DB_MAX).contains(&e.database),
                "Invalid coordinator metadata"
            );
            total += e.database + e.config + 64;
        }
        ensure!(total <= TOTAL_MAX, "Backup too large");
        Ok(())
    }
}

fn validate(r: &Record) -> Result<()> {
    ensure!(
        r.key.len() == 64
            && r.key.bytes().all(|b| b.is_ascii_hexdigit())
            && r.key.parse::<secp256k1::SecretKey>().is_ok(),
        "Invalid identity"
    );
    let v: serde_json::Value = serde_json::from_slice(&r.config)?;
    let urls = v["relayUrls"].as_array().context("Missing relays")?;
    ensure!(
        !urls.is_empty()
            && urls.iter().all(|u| u
                .as_str()
                .and_then(|s| url::Url::parse(s).ok())
                .is_some_and(|u| matches!(u.scheme(), "ws" | "wss") && u.has_host()))
            && v["serverName"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
            && v["isAnnounced"].is_boolean()
            && v["maxAgeDays"]
                .as_u64()
                .is_some_and(|n| n <= u32::MAX as u64)
            && ["serverAbout", "serverWebsite"]
                .iter()
                .all(|k| v[*k].is_null() || v[*k].is_string())
            && v.as_object().unwrap().keys().all(|s| matches!(
                s.as_str(),
                "serverName"
                    | "serverAbout"
                    | "serverWebsite"
                    | "isAnnounced"
                    | "maxAgeDays"
                    | "relayUrls"
            )),
        "Invalid configuration"
    );
    let db = Connection::open_with_flags(&r.database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")?;
    let integrity: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    let unsafe_schema: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view') OR sql LIKE 'CREATE VIRTUAL TABLE%')",
        [], |r| r.get(0))?;
    ensure!(
        integrity == "ok" && !unsafe_schema,
        "Invalid coordinator database"
    );
    for sql in [
        "SELECT id,stable_pubkey,key_package_ref,key_package_bytes,is_last_resort,published_at,publication_event_json FROM key_packages",
        "SELECT id,target_stable_pubkey,key_package_reference,welcome_bytes,created_at FROM welcomes",
        "SELECT id,group_id,requester_stable_pubkey,key_package_ref,created_at FROM join_requests",
        "SELECT group_id,last_message_cursor FROM group_routing",
        "SELECT id,cursor,group_id,opaque_message,created_at FROM group_messages",
    ] {
        db.prepare(sql).context("Incompatible coordinator schema")?;
    }
    Ok(())
}

fn header(path: &str, size: u64) -> Result<tar::Header> {
    let mut h = tar::Header::new_ustar();
    h.set_path(path)?;
    h.set_mode(0o600);
    h.set_size(size);
    h.set_entry_type(tar::EntryType::Regular);
    h.set_cksum();
    Ok(h)
}

pub fn export(
    root: &Path,
    mut records: Vec<Record>,
    app: String,
    password: String,
    output: &Path,
) -> Result<()> {
    ensure!(
        !password.is_empty() && (1..=MAX).contains(&records.len()),
        "Passphrase and coordinators required"
    );
    ensure!(!output.try_exists()?, "Destination already exists");
    let mut recipient = scrypt::Recipient::new(password.into());
    recipient.set_work_factor(16);
    let dir = private(root)?;
    let mut manifest = Manifest {
        version: 1,
        app,
        timestamp: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        count: records.len(),
        instances: vec![],
    };
    for (i, r) in records.iter_mut().enumerate() {
        let db = Connection::open_with_flags(&r.database, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .context("Missing database; initialize each coordinator first")?;
        ensure!(
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row
                .get::<_, i32>(0))?
                == 0,
            "Database busy"
        );
        r.database = dir.path().join(i.to_string());
        db.backup(rusqlite::MAIN_DB, &r.database, None)?;
        validate(r)?;
        manifest.instances.push(Entry {
            name: r.name.clone(),
            config: r.config.len() as u64,
            database: r.database.metadata()?.len(),
            schedule: false,
        });
    }
    manifest.validate()?;
    let mut tmp = NamedTempFile::new_in(output.parent().context("Invalid destination")?)?;
    let stream = Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))?
        .wrap_output(&mut tmp)?;
    let mut tar = tar::Builder::new(GzEncoder::new(stream, Compression::fast()));
    let json = serde_json::to_vec(&manifest)?;
    tar.append(&header("manifest.json", json.len() as u64)?, &json[..])?;
    for (i, r) in records.iter().enumerate() {
        let base = format!("instances/{i:02}");
        tar.append(
            &header(&format!("{base}/config.json"), r.config.len() as u64)?,
            &r.config[..],
        )?;
        tar.append(
            &header(&format!("{base}/identity.key"), 64)?,
            r.key.as_bytes(),
        )?;
        tar.append(
            &header(
                &format!("{base}/coordinator.sqlite"),
                manifest.instances[i].database,
            )?,
            File::open(&r.database)?,
        )?;
    }
    tar.into_inner()?.finish()?.finish()?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(output)?;
    Ok(())
}

// Version 1 accepts only canonical headers, in order. Never interpret archive paths or extensions.
fn entry(input: &mut impl Read, path: &str, size: Option<u64>, mut out: impl Write) -> Result<()> {
    let mut block = [0; 512];
    input.read_exact(&mut block)?;
    let n = tar::Header::from_byte_slice(&block).size()?;
    ensure!(
        size.map_or(n <= JSON_MAX, |s| s == n) && header(path, n)?.as_bytes() == &block,
        "Unexpected backup entry"
    );
    ensure!(
        io::copy(&mut input.take(n), &mut out)? == n,
        "Truncated entry"
    );
    let pad = &mut block[..((512 - n % 512) % 512) as usize];
    input.read_exact(pad)?;
    ensure!(pad.iter().all(|b| *b == 0), "Invalid padding");
    Ok(())
}

pub fn inspect(root: &Path, input: impl Read, password: String) -> Result<Staged> {
    ensure!(!password.is_empty(), "Passphrase required");
    let mut id = scrypt::Identity::new(password.into());
    id.set_max_work_factor(16);
    let dec = Decryptor::new(input)?;
    ensure!(dec.is_scrypt(), "Expected passphrase encryption");
    let stream = dec
        .decrypt(std::iter::once(&id as &dyn age::Identity))
        .map_err(|_| anyhow::anyhow!("Wrong passphrase or damaged backup"))?;
    let mut gz = GzDecoder::new(BufReader::new(stream));
    let mut json = vec![];
    entry(&mut gz, "manifest.json", None, &mut json)?;
    let manifest: Manifest = serde_json::from_slice(&json)?;
    manifest.validate()?;
    let dir = private(root)?;
    let mut records = vec![];
    for (i, e) in manifest.instances.iter().enumerate() {
        let base = format!("instances/{i:02}");
        let mut config = vec![];
        let mut key = Zeroizing::new(Vec::new());
        entry(
            &mut gz,
            &format!("{base}/config.json"),
            Some(e.config),
            &mut config,
        )?;
        entry(
            &mut gz,
            &format!("{base}/identity.key"),
            Some(64),
            &mut *key,
        )?;
        let database = dir.path().join(i.to_string());
        let mut db = File::create_new(&database)?;
        entry(
            &mut gz,
            &format!("{base}/coordinator.sqlite"),
            Some(e.database),
            &mut db,
        )?;
        db.sync_all()?;
        records.push(Record {
            name: e.name.clone(),
            config,
            key: Zeroizing::new(std::str::from_utf8(&key)?.to_owned()),
            database,
        });
    }
    let mut end = [0; 1024];
    gz.read_exact(&mut end)?;
    ensure!(
        end == [0; 1024] && gz.read(&mut [0])? == 0 && gz.into_inner().read(&mut [0])? == 0,
        "Unexpected trailing data"
    );
    for r in &records {
        validate(r)?;
    }
    Ok(Staged {
        manifest,
        records,
        _dir: dir,
    })
}

#[cfg(not(target_os = "android"))]
pub mod desktop;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_canonical_regular_entries_are_accepted() {
        for kind in [
            tar::EntryType::Link,
            tar::EntryType::Symlink,
            tar::EntryType::Directory,
            tar::EntryType::Fifo,
            tar::EntryType::XHeader,
        ] {
            let mut h = header("manifest.json", 0).unwrap();
            h.set_entry_type(kind);
            h.set_cksum();
            assert!(entry(&mut &h.as_bytes()[..], "manifest.json", None, io::sink()).is_err());
        }
        for path in [
            b"../x".as_slice(),
            b"/x",
            b"\xff",
            b"instances/01/identity.key",
        ] {
            let mut h = header("manifest.json", 0).unwrap();
            h.as_mut_bytes()[..path.len()].copy_from_slice(path);
            h.set_cksum();
            assert!(entry(&mut &h.as_bytes()[..], "manifest.json", None, io::sink()).is_err());
        }
        let h = header("manifest.json", JSON_MAX + 1).unwrap();
        assert!(entry(&mut &h.as_bytes()[..], "manifest.json", None, io::sink()).is_err());
    }
}
