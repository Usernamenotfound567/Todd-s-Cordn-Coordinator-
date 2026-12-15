use super::*;
use std::fs;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub created_at: u64,
}

pub fn lock(root: &Path) -> Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(".coordinator.lock"))?;
    fs2::FileExt::try_lock_exclusive(&file)
        .context("Close the other coordinator process before continuing")?;
    Ok(file)
}

pub fn registry(root: &Path) -> Result<Vec<Info>> {
    let path = root.join("instances.json");
    if !path.try_exists()?
        && !root.join("instances").try_exists()?
        && !root.join("cordn.sqlite").try_exists()?
        && !root.join("cordn-identity.json").try_exists()?
        && !root.join("cordn-config.json").try_exists()?
        && !root.join("cordn-status.json").try_exists()?
    {
        return Ok(vec![]);
    }
    let items: Vec<Info> = serde_json::from_reader(File::open(path)?)?;
    let mut ids = std::collections::HashSet::new();
    ensure!(
        (1..=MAX).contains(&items.len())
            && items.iter().all(|i| ids.insert(&i.id)
                && !i.id.is_empty()
                && i.id.len() <= 64
                && i.id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))),
        "Invalid registry"
    );
    Ok(items)
}

#[derive(Deserialize, Serialize)]
struct Identity {
    private_key_hex: String,
}

pub fn save(root: &Path, path: &Path, pass: String, version: &str) -> Result<()> {
    let mut records = vec![];
    for item in registry(root)? {
        let dir = root.join("instances").join(item.id);
        let identity: Identity = serde_json::from_reader(
            File::open(dir.join("cordn-identity.json"))
                .context("Missing identity; initialize every coordinator before export")?,
        )?;
        records.push(Record {
            name: item.name,
            config: fs::read(dir.join("cordn-config.json"))?,
            key: Zeroizing::new(identity.private_key_hex),
            database: dir.join("cordn.sqlite"),
        });
    }
    export(root, records, version.into(), pass, path)
}

pub fn preview(stage: &Staged, current: usize) -> String {
    format!(
        "Backup from v{}: {} of {} free slots needed.\n{}",
        stage.manifest.app,
        stage.records.len(),
        MAX.saturating_sub(current),
        stage
            .records
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    )
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(dir.join(name))?;
    Ok(())
}

pub fn install(root: &Path, stage: Staged) -> Result<Vec<Info>> {
    let mut list = registry(root)?;
    let start = list.len();
    ensure!(
        start + stage.records.len() <= MAX,
        "Not enough free slots; nothing imported"
    );
    let parent = root.join("instances");
    fs::create_dir_all(&parent)?;
    let mut pending = vec![];
    for record in stage.records {
        let dir = tempfile::Builder::new()
            .prefix("c")
            .rand_bytes(20)
            .tempdir_in(&parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
        }
        let id = dir
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        ensure!(!list.iter().any(|x| x.id == id), "ID collision");
        let mut name = record.name.clone();
        let mut suffix = 2;
        while list.iter().any(|x| x.name.eq_ignore_ascii_case(&name)) {
            name = format!("{} ({suffix})", record.name);
            suffix += 1;
        }
        write(dir.path(), "cordn-config.json", &record.config)?;
        let secret = Zeroizing::new(serde_json::to_vec(&Identity {
            private_key_hex: record.key.to_string(),
        })?);
        write(dir.path(), "cordn-identity.json", &secret)?;
        fs::rename(record.database, dir.path().join("cordn.sqlite"))?;
        list.push(Info {
            id,
            name,
            created_at: SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64,
        });
        pending.push(dir);
    }
    // The registry rename is the only commit point. TempDir rolls back every earlier failure.
    let mut index = NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut index, &list)?;
    index.as_file().sync_all()?;
    index.persist(root.join("instances.json"))?;
    for dir in pending {
        let _ = dir.keep();
    }
    Ok(list.split_off(start))
}

pub fn cli(args: &[String], version: &str) -> Result<()> {
    let (op, path) = match args {
        [op, flag, file] if op == "export" && flag == "--output" => (op, Path::new(file)),
        [op, file] if op == "inspect" || op == "import" => (op, Path::new(file)),
        _ => anyhow::bail!(
            "Usage: cordn-coordinator backup export --output FILE | inspect FILE | import FILE"
        ),
    };
    let root = dirs::data_local_dir()
        .context("No local data directory")?
        .join("com.toddsmith456.cordn.coordinator");
    fs::create_dir_all(&root)?;
    let _lock = lock(&root)?;
    eprintln!("Anyone with the backup and passphrase controls all identities and stored data.");
    let pass = rpassword::prompt_password("Passphrase: ")?;
    if op == "export" {
        ensure!(
            pass == rpassword::prompt_password("Repeat passphrase: ")?,
            "Passphrases do not match"
        );
        save(&root, path, pass, version)?;
        println!("Export complete");
        return Ok(());
    }
    let stage = inspect(&root, File::open(path)?, pass)?;
    let count = registry(&root)?.len();
    println!("{}", preview(&stage, count));
    if op == "import" {
        ensure!(
            count + stage.records.len() <= MAX,
            "Not enough free slots; nothing imported"
        );
        eprintln!("Add all as new, stopped coordinators? Type yes to proceed:");
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        ensure!(line.trim() == "yes", "Cancelled");
        for item in install(&root, stage)? {
            println!("Added {}", item.name);
        }
    }
    Ok(())
}
