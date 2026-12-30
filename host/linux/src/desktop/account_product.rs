//! Load a signed-in origin without opening storage during verification or callback forwarding.
use super::*;
use api::account as package_api;
use exact_auth_door::{DoorConfig, SharedStore};
use exact_secrets::LinuxStore;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

pub(super) fn installed(id: &str) -> PathBuf {
    Path::new("/usr/lib").join(id).join("app")
}

fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path.with_file_name("app.exact")).map_err(|_| "Missing Linux account package".into())
}

fn owned(path: &Path) -> bool {
    path.canonicalize().is_ok_and(|real| real == path)
        && path
            .metadata()
            .is_ok_and(|m| m.uid() == 0 && m.mode() & 0o022 == 0)
}

pub(super) fn verify_install(id: &str, login: &package_api::AuthConfig) -> Result<(), String> {
    let path = installed(id);
    if !owned(path.parent().unwrap()) || !owned(&path) || !owned(&path.with_file_name("app.exact"))
    {
        return Err(format!(
            "Install the {id} Debian package to enable browser sign-in."
        ));
    }
    signs_in_alike(&bytes(&path)?, id, login)
}

pub(super) fn signs_in_alike(
    installed: &[u8],
    id: &str,
    login: &package_api::AuthConfig,
) -> Result<(), String> {
    // This build cannot read the record of one that links other features.
    let app = package_api::decode(installed).ok();
    let alike = app.is_some_and(|app| {
        let account = package_api::get(&app);
        app.id == id && !app.dev && account.is_ok_and(|account| &account.auth == login)
    });
    alike.then_some(()).ok_or_else(|| {
        format!("Rebuild and reinstall {id} with the features and sign-in settings of this build.")
    })
}

pub fn run(commands: bool) -> Result<(), String> {
    let provider = api::Provider::account(commands && cfg!(feature = "commands"));
    run_with(
        provider,
        commands,
        #[cfg(feature = "providers")]
        None,
    )
}

#[cfg(feature = "script")]
pub fn run_script() -> Result<(), String> {
    run_with(
        api::Provider::AccountScript,
        true,
        #[cfg(feature = "providers")]
        None,
    )
}

/// The program that an app with the clipboard builds for itself. `identity` is the digest of its
/// package.
#[cfg(feature = "providers")]
pub(in crate::desktop) fn run_linked(
    identity: [u8; 32],
    linked: start::Linked,
) -> Result<(), String> {
    run_with(api::Provider::Providers, true, Some((identity, linked)))
}

fn run_with(
    provider: api::Provider,
    commands: bool,
    #[cfg(feature = "providers")] linked: Option<([u8; 32], start::Linked)>,
) -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (entry, args) = super::LaunchUrl::split(&args)?;
    let arg = match args {
        [] => None,
        [one] => Some(one.to_str().ok_or("Invalid Linux account argument")?),
        _ => return Err("Unexpected Linux account arguments".into()),
    };
    if arg == Some("--protocol") {
        entry::print_protocol(provider);
        return Ok(());
    }
    let path = std::env::current_exe().map_err(|e| e.to_string())?;
    let bytes = bytes(&path)?;
    #[cfg(feature = "providers")]
    if let Some((identity, _)) = &linked {
        api::providers::check_identity(&bytes, *identity)?;
    }
    let (app, plan) = package_api::decode_with_plan(&bytes)?;
    if app.provider(&plan) != provider {
        return Err("wrong Linux account presenter".into());
    }
    entry.check(&plan)?;
    #[cfg(feature = "providers")]
    let connected = linked
        .map(|(_, linked)| start::connect(&app, &plan, linked))
        .transpose()?;
    if arg == Some("--verify") {
        return Ok(());
    }
    super::fonts::load(&plan)?;
    let dev = arg == Some("--dev");
    if dev && !app.dev {
        return Err("Use a development build for --dev".into());
    }
    let callback = arg.filter(|_| !dev);
    // The browser starts a process with its answer, which goes to the copy that asked.
    let entry = match callback {
        Some(_) => entry,
        None => match entry.first(&plan, dev)? {
            Some(entry) => entry,
            None => return Ok(()),
        },
    };
    let turns = exact_core_plan::plan_reads_orientation(&plan);
    let mut options = Options::collection(&app.id, commands, &plan, dev);
    options.entry = entry.clone();
    options.hint_delays = app.hint_delays;
    #[cfg(feature = "event-streams")]
    options.streams.clone_from(&app.streams);
    let system = installed(&app.id) == path;
    if !system && callback.is_some() {
        return Err("Only the installed app receives browser links".into());
    }
    let record = package_api::get(&app)?;
    if system {
        verify_install(&app.id, &record.auth)?;
    }
    let transport = package_api::Transport::for_issuer(&record.auth.issuer)?;
    let namespace = record.namespace(&app.id, system, &path)?;
    let Some(api::Payload::Account(record)) = app.payload else {
        unreachable!()
    };
    #[cfg(feature = "script")]
    let script = record.module.map(|module| (plan, module));
    #[cfg(feature = "providers")]
    let services = connected.map(|connected| {
        options.editors = connected.editors;
        connected.calls
    });
    let answers = Answers {
        #[cfg(feature = "script")]
        script,
        #[cfg(feature = "providers")]
        services,
    };
    let package_api::Account { auth, envelope, .. } = *record;
    browser::launch(&app.id, auth.clone(), callback, move |browser| {
        let root = data_root()?.join("accounts");
        let config = DoorConfig {
            second_client: None,
            grants: vec![auth.access_secret.clone()],
            auth,
            envelope,
            read: exact_plan::collection::CollectionPlan::decode_extended,
            base: root.join(&namespace),
            url: entry.url().into(),
            silent: Duration::from_secs(10),
        };
        let open = move || {
            let store = match transport {
                package_api::Transport::Https => LinuxStore::open_service(&root, &namespace),
                package_api::Transport::Loopback => {
                    let journal = Arc::new(Mutex::new(Vec::new()));
                    let store = LinuxStore::open(&root, &namespace, journal.clone());
                    if !journal.lock().unwrap().is_empty() {
                        eprintln!(
                            "Using private 0600 credential files for this account application."
                        );
                    }
                    store
                }
            };
            store.map(SharedStore::new).map_err(|error| match error {
                exact_secrets::SecretError::Unavailable(_) => {
                    "Start your desktop keyring service, then reopen this app.".into()
                }
                other => other.to_string(),
            })
        };
        present(config, open, browser, app.name, options, answers, turns)
    })
}
