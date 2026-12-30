//! A linked presenter accepts only its own app and provider inputs (LLP 1231.000 D29).
use super::*;
use exact_module_schema::local::{
    clipboard, links_call, local_network, provider_interface, request_slice, NOTIFICATIONS,
};

pub fn reminders(plan: &Plan) -> bool {
    plan.modules
        .iter()
        .any(|m| provider_interface(plan.str(m.package)) == NOTIFICATIONS)
}

/// Whether the app calls the clipboard package or `copyText`.
pub fn clipboard(plan: &Plan) -> bool {
    let mut modules = plan.modules.iter();
    exact_core_plan::clipboard_writer_required(plan)
        || modules.any(|m| provider_interface(plan.str(m.package)) == clipboard::PACKAGE_ID)
}

pub fn describe(root: &Path, p: &Plan, dev: bool, input: [u8; 32]) -> Result<App, Refusals> {
    Linked {
        input,
        ..Default::default()
    }
    .describe(root, p, dev)
}

#[derive(Clone, Debug, Default)]
pub struct Linked {
    pub input: [u8; 32],
    pub collection: Option<Vec<u8>>,
    pub module: Option<Vec<u8>>,
    /// The worker that answers the other sources of the app.
    #[cfg(feature = "queries")]
    pub queries: Option<live::Receipt>,
}

impl Linked {
    pub fn describe(self, root: &Path, plan: &Plan, dev: bool) -> Result<App, Refusals> {
        describe_inner(root, plan, dev, Some(Payload::Providers(self)))
    }

    pub fn envelope(&self) -> Result<Option<exact_plan::collection::CollectionPlan>, String> {
        self.collection
            .as_deref()
            .map(|bytes| origin::validated(bytes, self.module.is_some(), true))
            .transpose()
    }

    /// Whether a worker answers the sources that no package does.
    pub(super) fn has_queries(&self) -> bool {
        #[cfg(feature = "queries")]
        return self.queries.is_some();
        #[cfg(not(feature = "queries"))]
        false
    }

    pub(super) fn encode(&self, body: &mut Vec<u8>, plan: &Plan) -> Result<(), String> {
        body.extend_from_slice(&self.input);
        body.push(match self.has_queries() {
            true => QUERIES,
            false => self.collection.is_some() as u8,
        });
        let module = self.module.as_deref().unwrap_or_default();
        body.extend_from_slice(&(module.len() as u64).to_le_bytes());
        body.extend_from_slice(module);
        #[cfg(feature = "queries")]
        if let Some(receipt) = &self.queries {
            return live::encode(body, receipt, plan);
        }
        if let Some(bytes) = &self.collection {
            body.extend_from_slice(bytes);
        } else {
            body.extend_from_slice(&plan.encode());
        }
        Ok(())
    }
}

/// Says that the receipt of a query worker precedes the plan.
const QUERIES: u8 = 2;

/// The digest of the sources that the presenter of `app` links.
pub fn input(app: &App) -> Option<[u8; 32]> {
    match &app.payload {
        Some(Payload::Providers(data)) => Some(data.input),
        #[cfg(feature = "account")]
        Some(Payload::Account(account)) => Some(account.linked.as_ref()?.input),
        _ => None,
    }
}

/// Bind `app` to the finished presenter.
pub fn bind(app: &mut App, input: [u8; 32]) {
    match &mut app.payload {
        Some(Payload::Providers(data)) => data.input = input,
        #[cfg(feature = "account")]
        Some(Payload::Account(account)) => {
            if let Some(linked) = &mut account.linked {
                linked.input = input;
            }
        }
        _ => {}
    }
}

/// How a window with reminders or a collection links its services.
pub struct WindowServices {
    pub features: &'static [&'static str],
    pub lock: &'static str,
    /// What the app uses, for a refusal.
    pub uses: &'static str,
}

impl WindowServices {
    /// A collection without reminders uses the clipboard.
    pub fn select(reminders: bool, collection: bool, script: bool) -> Self {
        if !reminders {
            let (features, lock): (&[_], _) = match script {
                false => (&["commands", "origin"], "commands-origin-Provider.lock"),
                true => (
                    &["commands", "script", "origin"],
                    "script-origin-Provider.lock",
                ),
            };
            return Self {
                features,
                lock,
                uses: "the clipboard in an app with a collection",
            };
        }
        let (features, lock): (&[_], _) = match (collection, script) {
            (false, false) => (&["notifications"], "Provider.lock"),
            (true, false) => (&["notifications", "origin"], "origin-Provider.lock"),
            (false, true) => (&["notifications", "script"], "script-Provider.lock"),
            (true, true) => (
                &["notifications", "script", "origin"],
                "script-origin-Provider.lock",
            ),
        };
        Self {
            features,
            lock,
            uses: "scheduleLocal, cancelLocal or setAppBadge",
        }
    }

    /// An account signs in with the client that also reads its profile.
    #[cfg(feature = "account")]
    fn account(script: bool) -> Self {
        let (features, lock): (&[_], _) = match script {
            false => (&["commands", "account"], "commands-account-Provider.lock"),
            true => (
                &["commands", "script", "account"],
                "script-account-Provider.lock",
            ),
        };
        Self {
            features,
            lock,
            uses: "the clipboard in an app with an account",
        }
    }

    pub fn for_app(app: &App, plan: &Plan) -> Option<Self> {
        let data = match &app.payload {
            Some(Payload::Providers(data)) => data,
            #[cfg(feature = "account")]
            Some(Payload::Account(account)) => {
                let linked = account.linked.as_ref()?;
                return Some(Self::account(linked.script));
            }
            _ => return None,
        };
        let (reminds, collection) = (reminders(plan), data.collection.is_some());
        (reminds || collection).then(|| Self::select(reminds, collection, data.module.is_some()))
    }

    pub(super) fn collection(&self) -> bool {
        let mut features = self.features.iter();
        features.any(|f| matches!(*f, "origin" | "account"))
    }

    // The script feature compiles command support even for windows that never attach it.
    pub fn commands(&self) -> bool {
        self.features.contains(&"commands")
    }

    pub fn check(&self, plan: &Plan, remote_images: bool) -> Result<(), String> {
        let uses = |other: &dyn Fn(&str) -> bool| {
            let mut modules = plan.modules.iter();
            modules.any(|m| other(provider_interface(plan.str(m.package))))
        };
        let omit = if reads_page(plan) {
            "exactPage"
        } else if remote_images || !self.features.contains(&"account") && !plan.fetches.is_empty() {
            "network requests and remote images"
        } else if !self.commands()
            && (presenter::commands(plan).open_window || origin::commands(plan))
        {
            "commands such as openWindow, checkbox, select, title and aria-keyshortcuts"
        } else if self.features.contains(&"account") && images::pastes(plan) {
            "readImage"
        } else if presenter::commands(plan).open_window {
            "openWindow"
        } else if !plan.views.is_empty()
            || uses(&|package| !matches!(package, NOTIFICATIONS | clipboard::PACKAGE_ID))
        {
            "other native modules and views"
        } else {
            return Ok(());
        };
        Err(format!("To use {} on Linux, omit {omit}.", self.uses))
    }
}

pub(super) fn validate(app: &App, plan: &Plan) -> Result<(), String> {
    check_modules(app, plan)?;
    let data = match &app.payload {
        Some(Payload::Providers(data)) => data,
        // `Account::plan` has checked its requests and app.ts.
        #[cfg(feature = "account")]
        Some(Payload::Account(_)) => return Ok(()),
        _ => return Err("Missing Linux module binding".into()),
    };
    if data.has_queries() {
        if data.collection.is_some() || data.module.is_some() || reminders(plan) {
            return Err(
                "Linux Rust queries need an app without a collection, app.ts and reminders.".into(),
            );
        }
        if !exact_core_plan::has_app_sources(plan) {
            return Err("Linux live Rust expects declared resource queries".into());
        }
    }
    if data.collection.is_some() || data.module.is_some() {
        if data.collection.is_some() && !reminders(plan) && !clipboard(plan) {
            return Err(
                "Use only local reminders and the clipboard with Linux collections.".into(),
            );
        }
        #[cfg(not(feature = "script"))]
        if data.module.is_some() {
            return Err("Use a Linux provider linked with app.ts.".into());
        }
        #[cfg(feature = "script")]
        if let Some(module) = &data.module {
            if data.collection.is_some() {
                script::verify(plan, module, &[])?;
            } else if app.images.remote() || !plan.fetches.is_empty() {
                return Err("To use app.ts beside the clipboard or native modules on Linux, omit network requests and remote images.".into());
            } else {
                script::validate(app, plan, module, &[])?;
            }
        }
        return Ok(());
    }
    network(app, plan)
}

fn check_modules(app: &App, plan: &Plan) -> Result<(), String> {
    if app.provider(plan) != Provider::Providers
        || plan
            .views
            .iter()
            .any(|v| !plan.str(v.package).starts_with("local/"))
        || app.workspace.is_some()
        || plan.modules.iter().any(|m| {
            if provider_interface(plan.str(m.package)) == NOTIFICATIONS {
                return !plan.str(m.package).starts_with("local/")
                    || m.live
                    || !m.send
                    || match plan.str(m.declared) {
                        "scheduleLocal" => !plan.str(m.request).starts_with("schema:local:"),
                        "cancelLocal" => !plan.str(m.request).starts_with("schema:dismiss:"),
                        "setAppBadge" | "clearAppBadge" => {
                            !plan.str(m.request).starts_with("schema:badge:")
                        }
                        _ => true,
                    };
            }
            let declared = plan.str(m.declared);
            if plan.str(m.package) == format!("local/{}", clipboard::PACKAGE_ID) {
                let slice = request_slice(plan.str(m.request)).unwrap_or_default();
                return m.live != (declared == clipboard::CHANGES)
                    || !links_call(clipboard::PACKAGE_ID, slice, declared, "linux");
            }
            if provider_interface(plan.str(m.package)) == local_network::PACKAGE_ID {
                return !plan.str(m.package).starts_with("local/")
                    || !m.live
                    || declared != local_network::NEARBY
                    || !plan.str(m.request).starts_with("schema:core:");
            }
            let own = plan.str(m.package).starts_with("local/");
            (m.live && !own)
                || !(own || exact_core_plan::clipboard_module(plan, m))
                || !plan.str(m.request).starts_with("schema:core:")
        })
    {
        return Err(
            "Use Linux providers for the operations, streams and views of local modules, for local reminders and app badges, for the clipboard or for nearbyServices.".into(),
        );
    }
    Ok(())
}

pub fn links(plan: &Plan) -> exact_core_plan::Links {
    exact_core_plan::Links {
        clipboard: Some(exact_core_plan::admit_clipboard::<true>),
        ..window_links(plan)
    }
    .with_clipboard_writer(exact_core_plan::clipboard_writer_required(plan))
}

#[derive(Clone, Copy)]
pub enum Transport {
    Offline,
    Reads,
    Sends,
}

pub fn transport(app: &App, plan: &Plan) -> Transport {
    if plan.fetches.iter().any(|f| plan.str(f.method) != "GET") {
        Transport::Sends
    } else if app.images.remote() || !plan.fetches.is_empty() {
        Transport::Reads
    } else {
        Transport::Offline
    }
}

pub fn check_identity(bytes: &[u8], expected: [u8; 32]) -> Result<(), String> {
    if Sha256::digest(bytes)[..] != expected {
        return Err("Linux executable and application come from different builds".into());
    }
    Ok(())
}

pub fn decode(bytes: &[u8], expected: [u8; 32]) -> Result<(App, Plan), String> {
    check_identity(bytes, expected)?;
    let (mut header, payload) = unpack(bytes)?;
    let (input, rest) = payload
        .split_first_chunk::<32>()
        .ok_or("missing Linux module identity")?;
    let (&collection, rest) = rest
        .split_first()
        .filter(|(flag, _)| **flag <= 1 || cfg!(feature = "queries") && **flag == QUERIES)
        .ok_or("invalid Linux provider payload")?;
    let (size, rest) = rest
        .split_first_chunk::<8>()
        .ok_or("missing Linux module size")?;
    let (code, bytes) = rest
        .split_at_checked(u64::from_le_bytes(*size) as usize)
        .ok_or("truncated Linux module")?;
    #[cfg(feature = "queries")]
    let (queries, bytes) = if collection == QUERIES {
        let (receipt, bytes) = live::Receipt::parse(bytes, Provider::Providers)?;
        (Some(receipt), bytes)
    } else {
        (None, bytes)
    };
    let linked = Linked {
        #[cfg(feature = "queries")]
        queries,
        input: *input,
        module: (!code.is_empty()).then(|| code.to_vec()),
        collection: (collection == 1).then(|| bytes.to_vec()),
    };
    let plan = match linked.envelope()? {
        Some(envelope) => envelope.into_plan(),
        None => Plan::decode(bytes).map_err(|e| format!("{e:?}"))?,
    };
    header.app.payload = Some(Payload::Providers(linked));
    Ok((validate_header::<false, true>(header, &plan)?, plan))
}

/// Files the app can show, and the decoder of each module that owns them.
#[derive(Clone)]
pub struct Saved {
    pub root: std::path::PathBuf,
    pub decoders: std::collections::BTreeMap<String, Decoder>,
}

pub type Decoder = std::sync::Arc<
    dyn Fn(&[u8], (u32, u32)) -> Option<Result<(Raster, (u32, u32)), String>> + Send + Sync,
>;

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Saved").field(&self.root).finish()
    }
}

impl Saved {
    pub fn decoder(&self, source: &str) -> Option<Decoder> {
        let (slug, _) = source.strip_prefix("app:/data/modules/")?.split_once('/')?;
        self.decoders.get(slug).cloned()
    }

    /// A recognized file stays with its decoder even if damaged or over budget.
    pub fn accepts(bytes: &[u8]) -> bool {
        use image::ImageFormat::*;
        if heif(bytes) {
            return heif_fits(bytes).is_ok() && heif_size(bytes).is_ok();
        }
        bytes.len() <= STILL_BYTES && !matches!(image::guess_format(bytes), Ok(Png | Jpeg | WebP))
    }
}
