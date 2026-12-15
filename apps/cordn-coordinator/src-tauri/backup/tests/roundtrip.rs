use cordn_backup::{desktop::*, *};
use std::{fs, io::Cursor};

#[test]
fn encrypted_batch() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let _lock = lock(root)?;
    assert!(lock(root).is_err());
    let db = root.join("source");
    let conn = rusqlite::Connection::open(&db)?;
    conn.execute_batch("PRAGMA journal_mode=WAL;
        CREATE TABLE key_packages(id,stable_pubkey,key_package_ref,key_package_bytes,is_last_resort,published_at,publication_event_json);
        CREATE TABLE welcomes(id,target_stable_pubkey,key_package_reference,welcome_bytes,created_at);
        CREATE TABLE join_requests(id,group_id,requester_stable_pubkey,key_package_ref,created_at);
        CREATE TABLE group_routing(group_id,last_message_cursor);
        CREATE TABLE group_messages(id,cursor,group_id,opaque_message,created_at);
        INSERT INTO group_messages(opaque_message) VALUES ('private payload');")?;
    let path = root.join("test.age");
    let key = "ab".repeat(32);
    let records = || {
        (0..2).map(|_|Record{name:"Home".into(),key:key.clone().into(),database:db.clone(),config:br#"{"relayUrls":["wss://example.org"],"serverName":"Test","isAnnounced":true,"maxAgeDays":30}"#.to_vec()}).collect()
    };
    export(root, records(), "test".into(), "password".into(), &path)?;
    let bytes = fs::read(&path)?;
    assert!(!bytes.windows(64).any(|w| w == key.as_bytes()));
    let read = |b: &[u8], p: &str| inspect(root, Cursor::new(b), p.to_owned());
    assert!(read(&bytes, "wrong").is_err());
    assert!(read(&bytes[..bytes.len() - 1], "password").is_err());
    let stage = || read(&bytes, "password");
    let added = install(root, stage()?)?;
    assert_eq!(added[1].name, "Home (2)");
    assert_ne!(added[0].id, added[1].id);
    let dir = root.join("instances").join(&added[0].id);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            dir.join("cordn-identity.json")
                .metadata()?
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    let copy = rusqlite::Connection::open(dir.join("cordn.sqlite"))?;
    assert_eq!(
        copy.query_row("SELECT opaque_message FROM group_messages", [], |r| r
            .get::<_, String>(0))?,
        "private payload"
    );
    let broken = stage()?;
    fs::remove_file(&broken.records[1].database)?;
    assert!(install(root, broken).is_err());
    assert_eq!(fs::read_dir(root.join("instances"))?.count(), 2);
    install(root, stage()?)?;
    let before = fs::read(root.join("instances.json"))?;
    assert!(install(root, stage()?).is_err());
    assert_eq!(before, fs::read(root.join("instances.json"))?);
    assert!(save(root, &path, "new".into(), "test").is_err());
    assert_eq!(bytes, fs::read(path)?);
    assert!(fs::read_dir(root)?.all(|f| !f
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".setup-")));
    Ok(())
}
