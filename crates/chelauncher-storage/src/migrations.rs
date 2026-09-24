use rusqlite::{Connection, Result};

const MIGRATIONS: &[(i64, &str)] = &[(
    1,
    r"
    CREATE TABLE profiles (
        profile_id TEXT PRIMARY KEY NOT NULL,
        nickname TEXT NOT NULL,
        profile_json TEXT NOT NULL,
        created_at TEXT NOT NULL
    );

    CREATE TABLE instances (
        instance_id TEXT PRIMARY KEY NOT NULL,
        directory_name TEXT NOT NULL UNIQUE,
        display_name TEXT NOT NULL,
        manifest_json TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );

    CREATE TABLE settings (
        settings_key TEXT PRIMARY KEY NOT NULL,
        settings_json TEXT NOT NULL,
        updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
    );

    CREATE TABLE skin_history (
        skin_id TEXT PRIMARY KEY NOT NULL,
        profile_id TEXT NOT NULL,
        relative_path TEXT NOT NULL,
        sha256 TEXT NOT NULL,
        model TEXT NOT NULL,
        created_at TEXT NOT NULL,
        FOREIGN KEY(profile_id) REFERENCES profiles(profile_id) ON DELETE CASCADE
    );

    CREATE TABLE cache_entries (
        cache_key TEXT PRIMARY KEY NOT NULL,
        relative_path TEXT NOT NULL,
        expires_at TEXT,
        sha256 TEXT,
        size INTEGER
    );

    CREATE TABLE install_intents (
        intent_id TEXT PRIMARY KEY NOT NULL,
        operation TEXT NOT NULL,
        target_id TEXT NOT NULL,
        staging_path TEXT NOT NULL,
        state TEXT NOT NULL,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );

    CREATE INDEX idx_profiles_nickname ON profiles(nickname);
    CREATE INDEX idx_instances_display_name ON instances(display_name);
    CREATE INDEX idx_install_intents_state ON install_intents(state);
    ",
)];

pub fn migrate(connection: &mut Connection) -> Result<()> {
    connection.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS schema_migrations (
             version INTEGER PRIMARY KEY NOT NULL,
             applied_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
         );",
    )?;

    for (version, sql) in MIGRATIONS {
        let applied: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
            [version],
            |row| row.get(0),
        )?;
        if applied {
            continue;
        }
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.execute(
            "INSERT INTO schema_migrations(version) VALUES (?1)",
            [version],
        )?;
        transaction.commit()?;
    }
    Ok(())
}
