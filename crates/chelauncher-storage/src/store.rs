use std::{
    fs,
    path::{Path, PathBuf},
};

use async_trait::async_trait;
use chelauncher_core::{InstanceRepository, ProfileRepository, SettingsRepository};
use chelauncher_domain::{
    DomainError, Result,
    instance::InstanceManifest,
    profile::Profile,
    settings::{GameWindow, GlobalSettings, JavaPreference, VanillaMode},
};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::migrations;

#[derive(Debug, Clone)]
pub struct SqliteStore {
    database_path: PathBuf,
    instances_directory: PathBuf,
}

impl SqliteStore {
    pub async fn open(database_path: PathBuf, instances_directory: PathBuf) -> Result<Self> {
        let database = database_path.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            if let Some(parent) = database.parent() {
                fs::create_dir_all(parent).map_err(io_error)?;
            }
            let mut connection = Connection::open(database).map_err(db_error)?;
            migrations::migrate(&mut connection).map_err(db_error)
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))??;
        Ok(Self {
            database_path,
            instances_directory,
        })
    }

    /// Called only on an isolated, byte-verified library copy before switching
    /// the live pointer. Never create or silently migrate a malformed file.
    pub fn check_transfer(path: &Path) -> Result<()> {
        let connection =
            Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(db_error)?;
        let check: String = connection
            .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
            .map_err(db_error)?;
        let tables: i32 = connection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name IN ('profiles', 'instances', 'settings', 'schema_migrations')",
            [], |r| r.get(0)
        ).map_err(db_error)?;
        if check != "ok" || tables != 4 {
            return Err(DomainError::Conflict(
                "Не удалось проверить базу профилей и сборок.".into(),
            ));
        }
        Ok(())
    }

    fn connection(path: &Path) -> Result<Connection> {
        let connection = Connection::open(path).map_err(db_error)?;
        connection
            .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
            .map_err(db_error)?;
        Ok(connection)
    }
}

#[async_trait]
impl ProfileRepository for SqliteStore {
    async fn list(&self) -> Result<Vec<Profile>> {
        let database = self.database_path.clone();
        tokio::task::spawn_blocking(move || {
            let connection = Self::connection(&database)?;
            let mut statement = connection
                .prepare("SELECT profile_json FROM profiles ORDER BY created_at")
                .map_err(db_error)?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(db_error)?;
            rows.map(|row| {
                let json = row.map_err(db_error)?;
                serde_json::from_str(&json).map_err(json_error)
            })
            .collect()
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn get(&self, id: Uuid) -> Result<Option<Profile>> {
        let database = self.database_path.clone();
        tokio::task::spawn_blocking(move || {
            let connection = Self::connection(&database)?;
            let json: Option<String> = connection
                .query_row(
                    "SELECT profile_json FROM profiles WHERE profile_id = ?1",
                    [id.to_string()],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_error)?;
            json.map(|value| serde_json::from_str(&value).map_err(json_error))
                .transpose()
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn save(&self, profile: &Profile) -> Result<()> {
        let database = self.database_path.clone();
        let profile = profile.clone();
        tokio::task::spawn_blocking(move || {
            let connection = Self::connection(&database)?;
            let json = serde_json::to_string(&profile).map_err(json_error)?;
            connection
                .execute(
                    "INSERT INTO profiles(profile_id, nickname, profile_json, created_at)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(profile_id) DO UPDATE SET
                       nickname = excluded.nickname,
                       profile_json = excluded.profile_json",
                    params![
                        profile.profile_id.to_string(),
                        profile.nickname,
                        json,
                        profile.created_at.to_rfc3339(),
                    ],
                )
                .map_err(db_error)?;
            Ok(())
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn delete(&self, id: Uuid) -> Result<()> {
        let database = self.database_path.clone();
        tokio::task::spawn_blocking(move || {
            let connection = Self::connection(&database)?;
            connection
                .execute(
                    "DELETE FROM profiles WHERE profile_id = ?1",
                    [id.to_string()],
                )
                .map_err(db_error)?;
            Ok(())
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }
}

#[async_trait]
impl InstanceRepository for SqliteStore {
    async fn list(&self) -> Result<Vec<InstanceManifest>> {
        let database = self.database_path.clone();
        tokio::task::spawn_blocking(move || read_all_instances(&database))
            .await
            .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn get(&self, id: Uuid) -> Result<Option<InstanceManifest>> {
        let database = self.database_path.clone();
        tokio::task::spawn_blocking(move || {
            let connection = Self::connection(&database)?;
            let json: Option<String> = connection
                .query_row(
                    "SELECT manifest_json FROM instances WHERE instance_id = ?1",
                    [id.to_string()],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_error)?;
            json.map(|value| serde_json::from_str(&value).map_err(json_error))
                .transpose()
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn create_atomic(&self, instance: &InstanceManifest) -> Result<()> {
        instance.validate()?;
        let database = self.database_path.clone();
        let instances = self.instances_directory.clone();
        let instance = instance.clone();
        tokio::task::spawn_blocking(move || {
            fs::create_dir_all(&instances).map_err(io_error)?;
            let final_path = instances.join(&instance.directory_name);
            if final_path.exists() {
                return Err(DomainError::Conflict(format!(
                    "instance directory already exists: {}",
                    final_path.display()
                )));
            }
            let staging = instances.join(format!(".install-{}", instance.id));
            if staging.exists() {
                fs::remove_dir_all(&staging).map_err(io_error)?;
            }
            create_instance_layout(&staging)?;
            write_manifest(&staging, &instance)?;
            fs::rename(&staging, &final_path).map_err(io_error)?;
            if let Err(error) = index_instance(&database, &instance) {
                let _ = fs::rename(&final_path, &staging);
                let _ = fs::remove_dir_all(&staging);
                return Err(error);
            }
            Ok(())
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn save_manifest(&self, instance: &InstanceManifest) -> Result<()> {
        instance.validate()?;
        let database = self.database_path.clone();
        let directory = self.instances_directory.join(&instance.directory_name);
        let instance = instance.clone();
        tokio::task::spawn_blocking(move || {
            if !directory.is_dir() {
                return Err(DomainError::NotFound {
                    entity: "instance directory",
                    id: directory.display().to_string(),
                });
            }
            let previous = fs::read(directory.join("instance.json")).map_err(io_error)?;
            write_manifest(&directory, &instance)?;
            if let Err(error) = index_instance(&database, &instance) {
                fs::write(directory.join("instance.json"), previous).map_err(io_error)?;
                return Err(error);
            }
            Ok(())
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn clone_atomic(&self, source: Uuid, clone: &InstanceManifest) -> Result<()> {
        clone.validate()?;
        let database = self.database_path.clone();
        let instances = self.instances_directory.clone();
        let clone = clone.clone();
        tokio::task::spawn_blocking(move || {
            let source_manifest =
                read_instance(&database, source)?.ok_or_else(|| DomainError::NotFound {
                    entity: "instance",
                    id: source.to_string(),
                })?;
            let source_path = instances.join(source_manifest.directory_name);
            let destination = instances.join(&clone.directory_name);
            if destination.exists() {
                return Err(DomainError::Conflict(format!(
                    "clone destination already exists: {}",
                    destination.display()
                )));
            }
            let staging = instances.join(format!(".clone-{}", clone.id));
            if staging.exists() {
                fs::remove_dir_all(&staging).map_err(io_error)?;
            }
            copy_tree_without_links(&source_path, &staging)?;
            write_manifest(&staging, &clone)?;
            fs::rename(&staging, &destination).map_err(io_error)?;
            if let Err(error) = index_instance(&database, &clone) {
                let _ = fs::rename(&destination, &staging);
                let _ = fs::remove_dir_all(&staging);
                return Err(error);
            }
            Ok(())
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn create_from_directory_atomic(
        &self,
        instance: &InstanceManifest,
        prepared: &Path,
    ) -> Result<()> {
        instance.validate()?;
        let database = self.database_path.clone();
        let instances = self.instances_directory.clone();
        let instance = instance.clone();
        let prepared = prepared.to_path_buf();
        tokio::task::spawn_blocking(move || {
            fs::create_dir_all(&instances).map_err(io_error)?;
            let destination = instances.join(&instance.directory_name);
            if destination.exists() {
                return Err(DomainError::Conflict(
                    "instance directory already exists".into(),
                ));
            }
            let staging = instances.join(format!(".content-{}", instance.id));
            // A unique directory is owned by this operation; never reuse user data.
            fs::create_dir(&staging).map_err(io_error)?;
            let result = (|| {
                copy_tree_without_links(&prepared, &staging)?;
                create_instance_layout(&staging)?;
                write_manifest(&staging, &instance)?;
                fs::rename(&staging, &destination).map_err(io_error)?;
                if let Err(error) = index_instance(&database, &instance) {
                    fs::rename(&destination, &staging).map_err(io_error)?;
                    return Err(error);
                }
                Ok(())
            })();
            if staging.exists() {
                let _ = fs::remove_dir_all(&staging);
            }
            result
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn delete(&self, id: Uuid) -> Result<()> {
        let database = self.database_path.clone();
        let instances = self.instances_directory.clone();
        tokio::task::spawn_blocking(move || {
            let instance = read_instance(&database, id)?.ok_or_else(|| DomainError::NotFound {
                entity: "instance",
                id: id.to_string(),
            })?;
            // A valid name is one path segment, so the removed folder never lies outside the library.
            instance.validate()?;
            let directory = instances.join(&instance.directory_name);
            let trash = instances.join(format!(".delete-{id}"));
            // The folder moves aside first: a locked file fails the rename and leaves the pack whole.
            if directory.exists() {
                if trash.exists() {
                    fs::remove_dir_all(&trash).map_err(io_error)?;
                }
                fs::rename(&directory, &trash).map_err(io_error)?;
            }
            if let Err(error) = unindex_instance(&database, id) {
                if trash.exists() {
                    let _ = fs::rename(&trash, &directory);
                }
                return Err(error);
            }
            if trash.exists() {
                fs::remove_dir_all(&trash).map_err(io_error)?;
            }
            Ok(())
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }
}

#[async_trait]
impl SettingsRepository for SqliteStore {
    async fn load(&self) -> Result<GlobalSettings> {
        let database = self.database_path.clone();
        let instances_directory = self.instances_directory.clone();
        tokio::task::spawn_blocking(move || {
            let connection = Self::connection(&database)?;
            let json: Option<String> = connection
                .query_row(
                    "SELECT settings_json FROM settings WHERE settings_key = 'global'",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_error)?;
            match json {
                Some(value) => {
                    let mut settings: GlobalSettings =
                        serde_json::from_str(&value).map_err(json_error)?;
                    // A database copied between drives may still contain the old absolute directory.
                    settings.instances_directory = instances_directory;
                    Ok(settings)
                }
                None => Ok(GlobalSettings {
                    instances_directory,
                    memory_mib: 4096,
                    memory_auto: true,
                    vanilla_mode: VanillaMode::default(),
                    measure_vanilla: false,
                    java: JavaPreference::Auto,
                    concurrent_downloads: 4,
                    check_updates_on_startup: true,
                    game_window: GameWindow::default(),
                    extra_jvm_args: Vec::new(),
                }),
            }
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    async fn save(&self, settings: &GlobalSettings) -> Result<()> {
        settings.validate(None)?;
        let database = self.database_path.clone();
        let settings = settings.clone();
        tokio::task::spawn_blocking(move || {
            let connection = Self::connection(&database)?;
            let json = serde_json::to_string(&settings).map_err(json_error)?;
            connection
                .execute(
                    "INSERT INTO settings(settings_key, settings_json) VALUES ('global', ?1)
                     ON CONFLICT(settings_key) DO UPDATE SET
                       settings_json = excluded.settings_json,
                       updated_at = CURRENT_TIMESTAMP",
                    [json],
                )
                .map_err(db_error)?;
            Ok(())
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }
}

fn create_instance_layout(root: &Path) -> Result<()> {
    fs::create_dir_all(root).map_err(io_error)?;
    for directory in [
        "minecraft",
        "minecraft/mods",
        "minecraft/config",
        "minecraft/resourcepacks",
        "minecraft/shaderpacks",
        "minecraft/saves",
        "minecraft/screenshots",
    ] {
        fs::create_dir_all(root.join(directory)).map_err(io_error)?;
    }
    Ok(())
}

fn write_manifest(root: &Path, instance: &InstanceManifest) -> Result<()> {
    let destination = root.join("instance.json");
    let part = root.join("instance.json.part");
    let json = serde_json::to_vec_pretty(instance).map_err(json_error)?;
    fs::write(&part, json).map_err(io_error)?;
    if destination.exists() {
        fs::remove_file(&destination).map_err(io_error)?;
    }
    fs::rename(part, destination).map_err(io_error)
}

fn index_instance(database: &Path, instance: &InstanceManifest) -> Result<()> {
    let connection = SqliteStore::connection(database)?;
    let json = serde_json::to_string(instance).map_err(json_error)?;
    connection
        .execute(
            "INSERT INTO instances(instance_id, directory_name, display_name, manifest_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(instance_id) DO UPDATE SET
               directory_name = excluded.directory_name,
               display_name = excluded.display_name,
               manifest_json = excluded.manifest_json,
               updated_at = excluded.updated_at",
            params![
                instance.id.to_string(),
                instance.directory_name,
                instance.display_name,
                json,
                instance.updated_at.to_rfc3339(),
            ],
        )
        .map_err(db_error)?;
    Ok(())
}

fn unindex_instance(database: &Path, id: Uuid) -> Result<()> {
    let connection = SqliteStore::connection(database)?;
    connection
        .execute(
            "DELETE FROM instances WHERE instance_id = ?1",
            [id.to_string()],
        )
        .map_err(db_error)?;
    Ok(())
}

fn read_all_instances(database: &Path) -> Result<Vec<InstanceManifest>> {
    let connection = SqliteStore::connection(database)?;
    let mut statement = connection
        .prepare("SELECT manifest_json FROM instances ORDER BY display_name COLLATE NOCASE")
        .map_err(db_error)?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(db_error)?;
    rows.map(|row| {
        let json = row.map_err(db_error)?;
        serde_json::from_str(&json).map_err(json_error)
    })
    .collect()
}

fn read_instance(database: &Path, id: Uuid) -> Result<Option<InstanceManifest>> {
    let connection = SqliteStore::connection(database)?;
    let json: Option<String> = connection
        .query_row(
            "SELECT manifest_json FROM instances WHERE instance_id = ?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_error)?;
    json.map(|value| serde_json::from_str(&value).map_err(json_error))
        .transpose()
}

fn copy_tree_without_links(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination).map_err(io_error)?;
    for entry in fs::read_dir(source).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let file_type = entry.file_type().map_err(io_error)?;
        if file_type.is_symlink() {
            return Err(DomainError::IntegrityFailure {
                artifact: entry.path().display().to_string(),
                reason: "symbolic links are not allowed in instance clones".into(),
            });
        }
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_tree_without_links(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), target).map_err(io_error)?;
        }
    }
    Ok(())
}

#[allow(clippy::needless_pass_by_value)]
fn db_error(error: rusqlite::Error) -> DomainError {
    DomainError::Io(format!("SQLite: {error}"))
}

#[allow(clippy::needless_pass_by_value)]
fn io_error(error: std::io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

#[allow(clippy::needless_pass_by_value)]
fn json_error(error: serde_json::Error) -> DomainError {
    DomainError::IntegrityFailure {
        artifact: "local JSON state".into(),
        reason: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use chelauncher_domain::profile::Profile;
    use chrono::Utc;
    use tempfile::TempDir;

    use super::*;

    #[tokio::test]
    async fn persists_offline_profile_across_reopen() {
        let temp = TempDir::new().unwrap();
        let database = temp.path().join("state.db");
        let instances = temp.path().join("instances");
        let store = SqliteStore::open(database.clone(), instances.clone())
            .await
            .unwrap();
        let profile = Profile::offline("Alex_123", Utc::now()).unwrap();
        ProfileRepository::save(&store, &profile).await.unwrap();
        drop(store);

        let reopened = SqliteStore::open(database, instances).await.unwrap();
        let loaded = ProfileRepository::get(&reopened, profile.profile_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.profile_id, profile.profile_id);
        assert_eq!(loaded.nickname, "Alex_123");
    }

    #[tokio::test]
    async fn delete_removes_instance_record_and_folder() {
        use chelauncher_domain::instance::{
            INSTANCE_MANIFEST_VERSION, InstanceChangeSet, InstanceOrigin, InstanceOverrides,
            InstanceState, LoaderSpec,
        };

        let temp = TempDir::new().unwrap();
        let instances = temp.path().join("instances");
        let store = SqliteStore::open(temp.path().join("state.db"), instances.clone())
            .await
            .unwrap();
        let now = Utc::now();
        let instance = InstanceManifest {
            manifest_version: INSTANCE_MANIFEST_VERSION,
            id: Uuid::new_v4(),
            display_name: "Pack".into(),
            directory_name: "Pack".into(),
            created_at: now,
            updated_at: now,
            minecraft_version: "1.21.1".into(),
            loader: LoaderSpec::vanilla(),
            origin: InstanceOrigin::Local,
            icon: None,
            state: InstanceState::Ready,
            managed_mods: Vec::new(),
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        };
        InstanceRepository::create_atomic(&store, &instance)
            .await
            .unwrap();
        fs::write(instances.join("Pack/minecraft/saves/world.dat"), b"world").unwrap();

        InstanceRepository::delete(&store, instance.id)
            .await
            .unwrap();

        assert_eq!(InstanceRepository::list(&store).await.unwrap().len(), 0);
        assert_eq!(fs::read_dir(&instances).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn persists_global_memory_across_reopen() {
        let temp = TempDir::new().unwrap();
        let database = temp.path().join("state.db");
        let instances = temp.path().join("instances");
        let store = SqliteStore::open(database.clone(), instances.clone())
            .await
            .unwrap();
        let mut settings = SettingsRepository::load(&store).await.unwrap();
        settings.memory_mib = 8192;
        SettingsRepository::save(&store, &settings).await.unwrap();
        drop(store);

        let reopened = SqliteStore::open(database, instances).await.unwrap();
        let loaded = SettingsRepository::load(&reopened).await.unwrap();
        assert_eq!(loaded.memory_mib, 8192);
    }
}
