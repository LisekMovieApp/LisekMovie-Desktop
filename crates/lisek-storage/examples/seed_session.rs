//! Developer tool: signs in to the server from `LISEK_TEST_URL` with
//! `LISEK_TEST_USER` / `LISEK_TEST_PASS` and saves it like the app would
//! (server list in `LISEK_CONFIG_DIR`, token in the OS keyring), so the GUI
//! can be checked with a signed-in session without typing a password.
//! Prints nothing secret.
//!
//! `cargo run -p lisek-storage --example seed_session`

use lisek_core::{ApiClient, ClientInfo, SecretStore, connect};
use lisek_storage::{Account, Installation, KeyringStore, ServerRecord, ServerStore};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let env = |k: &str| std::env::var(k).map_err(|_| format!("{k} is not set"));
    let config = std::path::PathBuf::from(env("LISEK_CONFIG_DIR")?);
    let installation = Installation::load_or_create(&config)?;
    let info = ClientInfo::new("LisekMovie Desktop", "seed", installation.device_id);

    let probe = connect(&env("LISEK_TEST_URL")?, &info).await?;
    let mut client = ApiClient::new(probe.identity.address.clone(), info)?;
    let login = client
        .login(&env("LISEK_TEST_USER")?, &env("LISEK_TEST_PASS")?)
        .await?;

    let mut store = ServerStore::load(&config)?;
    let id = store.upsert(ServerRecord::new("Serwer testowy", &probe.identity));
    let record = store.get_mut(&id).expect("just added");
    record.last_username = Some(login.user.username.clone());
    record.account = Some(Account {
        user_id: login.user.id.clone(),
        username: login.user.username.clone(),
        is_admin: login.user.is_admin,
    });
    KeyringStore::open()?.set(&record.secret_key(), login.token.expose())?;
    store.save()?;
    println!("seeded server entry {id}");
    Ok(())
}
