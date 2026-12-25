use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use penumbra_core::config::Config;
use penumbra_ipc::PenumbraError;
use serde::Deserialize;
use tempfile::NamedTempFile;
use tokio::sync::mpsc;
use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

pub(crate) struct FileContent(Option<String>);

impl FileContent {
    pub(crate) fn parse(&self) -> Result<Config> {
        Ok(Config::from_toml_str(
            self.0.as_deref().unwrap_or_default(),
        )?)
    }

    pub(crate) fn fingerprint(&self) -> u64 {
        fingerprint(self.0.as_deref())
    }
}

fn fingerprint(content: Option<&str>) -> u64 {
    let mut hash = DefaultHasher::new();
    content.hash(&mut hash);
    hash.finish()
}

pub(crate) fn read(path: &Path) -> Result<FileContent> {
    match std::fs::read_to_string(path) {
        Ok(content) => Ok(FileContent(Some(content))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(FileContent(None)),
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
    }
}

fn directory(path: &Path) -> Result<&Path> {
    path.parent().context("config path has no parent directory")
}

pub(crate) fn watch(path: PathBuf) -> Result<(RecommendedWatcher, mpsc::Receiver<()>)> {
    let dir = directory(&path)?.to_owned();
    std::fs::create_dir_all(&dir)?;
    let (sender, receiver) = mpsc::channel(1);
    let mut watcher =
        notify::recommended_watcher(move |event: notify::Result<Event>| match event {
            Ok(event) if !event.kind.is_access() && event.paths.contains(&path) => {
                if let Err(mpsc::error::TrySendError::Closed(_)) = sender.try_send(()) {
                    tracing::trace!("config watch stopped");
                }
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "could not watch the config file"),
        })?;
    watcher.watch(&dir, RecursiveMode::NonRecursive)?;
    Ok((watcher, receiver))
}

pub(crate) struct PendingWrite {
    path: PathBuf,
    temp: NamedTempFile,
    previous: u64,
    next: u64,
}

impl PendingWrite {
    pub(crate) fn prepare(
        path: PathBuf,
        mut effective: Config,
        key: &str,
        text: &str,
    ) -> Result<(Self, Config), PenumbraError> {
        let item: Value = text.parse().map_err(PenumbraError::invalid_argument)?;
        let value = toml::de::ValueDeserializer::parse(text)
            .and_then(toml::Value::deserialize)
            .map_err(PenumbraError::invalid_argument)?;
        effective
            .set(key, value)
            .map_err(PenumbraError::invalid_argument)?;
        Self::prepare_validated(path, key, item).map_err(PenumbraError::config)
    }

    fn prepare_validated(path: PathBuf, key: &str, item: Value) -> Result<(Self, Config)> {
        let current = read(&path)?;
        let previous = current.fingerprint();
        let mut doc = match current.0 {
            Some(content) => content.parse::<DocumentMut>()?,
            None => Config::default().to_toml_string().parse::<DocumentMut>()?,
        };
        replace(doc.as_table_mut(), key, item)?;
        let text = doc.to_string();
        let config = Config::from_toml_str(&text)?;
        let next = fingerprint(Some(&text));
        let dir = directory(&path)?;
        std::fs::create_dir_all(dir)?;
        let mut temp = NamedTempFile::new_in(dir)?;
        match std::fs::metadata(&path) {
            Ok(metadata) => temp.as_file().set_permissions(metadata.permissions())?,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        temp.write_all(text.as_bytes())?;
        temp.as_file().sync_all()?;
        Ok((
            Self {
                path,
                temp,
                previous,
                next,
            },
            config,
        ))
    }

    pub(crate) fn commit(self) -> Result<u64> {
        if read(&self.path)?.fingerprint() != self.previous {
            bail!("config changed while saving {}", self.path.display());
        }
        self.temp.persist(&self.path)?;
        Ok(self.next)
    }
}

fn replace(table: &mut dyn TableLike, key: &str, mut value: Value) -> Result<()> {
    if let Some((section, rest)) = key.split_once('.') {
        let section = table.entry(section).or_insert(Item::Table(Table::new()));
        let table = section
            .as_table_like_mut()
            .context("config section is not a table")?;
        return replace(table, rest, value);
    }
    if let Some(item) = table.get_mut(key) {
        if let Some(old) = item.as_value() {
            *value.decor_mut() = old.decor().clone();
        }
        *item = Item::Value(value);
    } else {
        table.insert(key, Item::Value(value));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_one_key_without_losing_comments_or_inline_tables() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# shared notes\nglow = { thickness = 5, spread = 17 } # keep this\n";
        std::fs::write(&path, original).unwrap();
        let config = read(&path).unwrap().parse().unwrap();
        let (pending, saved) =
            PendingWrite::prepare(path.clone(), config, "glow.thickness", "9").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        let hash = pending.commit().unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            original.replace("thickness = 5", "thickness = 9")
        );
        assert_eq!(saved.glow.thickness, 9);
        assert_eq!(hash, read(&path).unwrap().fingerprint());
    }

    #[test]
    fn rejects_an_invalid_update_and_does_not_overwrite_external_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(matches!(
            PendingWrite::prepare(path.clone(), Config::default(), "glow.thickness", "80"),
            Err(PenumbraError::InvalidArgument(_))
        ));
        assert!(!path.exists());
        let (pending, _) =
            PendingWrite::prepare(path.clone(), Config::default(), "glow.thickness", "9").unwrap();
        std::fs::write(&path, "# external edit\n").unwrap();
        assert!(pending.commit().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# external edit\n");
    }
}
