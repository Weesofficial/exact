use super::*;
impl<D: DataSource> Bridge<D> {
    /// Unlike a running boot this path never endows I/O, reads secrets, opens
    /// delivery, or installs an executor. The refresh explicitly reads later.
    #[allow(clippy::too_many_arguments)]
    pub fn boot_entry(
        &mut self,
        plan: usize,
        kind: usize,
        props: usize,
        configuration: usize,
        data: D,
        hooks: Hooks,
        width: f32,
        height: f32,
    ) -> u32 {
        let Some(total) = plan
            .checked_add(kind)
            .and_then(|n| n.checked_add(props))
            .and_then(|n| n.checked_add(configuration))
        else {
            return self.refuse("entry input overflow");
        };
        if total > self.input.len() {
            return self.refuse("entry input truncated");
        }
        let bytes = self.input[..total].to_vec();
        let Ok(kind_name) = std::str::from_utf8(&bytes[plan..plan + kind]) else {
            return self.refuse("entry kind is not UTF-8");
        };
        if let Err(reason) = crate::watch_sync::startup(data.grants(), data.app_id()) {
            return self.refuse(&reason);
        }
        // Snapshot admission has no controls. Stage 2 must install field/button
        // chrome, measurement revisions and control_text::prepare with intents.
        let measurer: Box<dyn TextMeasurer> = match hooks.measure {
            Some(f) => Box::new(CallbackMeasurer::of(f, &hooks)),
            None => Box::new(MonospaceMeasurer::default()),
        };
        let launch = self.launch_facts.clone();
        let fonts = self.fonts;
        let fonts_ctx = self.fonts_ctx;
        let result = exact_runner::time::launching_with(launch, || {
            Host::boot_stored_after_decode(
                PlanBytes::Entry(
                    &bytes[..plan],
                    kind_name,
                    (props > 0).then_some(&bytes[plan + kind..plan + kind + props]),
                    (configuration > 0).then_some(&bytes[plan + kind + props..]),
                ),
                data,
                measurer,
                self.launch_layout.clone(),
                self.boot_viewport(width, height),
                None,
                Vec::new(),
                None,
                None,
                None,
                None,
                "/",
                false,
                None,
                self.links.clone(),
                self.fonts.map(|f| (f, self.fonts_ctx)),
                move |runner| {
                    if let Some(callback) = fonts {
                        let stacks = runner.runtime_font_stacks();
                        install_fonts(runner.plan(), &stacks, callback, fonts_ctx);
                    }
                    Ok(())
                },
            )
        });
        match result {
            Ok((mut host, batch)) => {
                self.executor = None;
                hooks.console_into(host.runner_mut());
                let batch = self.replace_host(host, batch);
                self.launch_layout.clear_geometry();
                self.parked.clear();
                self.emit(batch)
            }
            Err(e) => self.refuse(&format!("{e:?}")),
        }
    }
    /// Query the declared refresh source in the already booted entry. A test's
    /// fake source answers at once, but a test binary under a full parallel run
    /// can be starved past the extension's 900 ms; the deadline is not what
    /// these tests check.
    #[cfg(test)]
    pub fn entry_timeline(&mut self, now: f64) -> u32 {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        self.entry_timeline_until(now, 0, deadline, "", &[])
    }
    /// The placement's configuration JSON is the input buffer's first
    /// `configuration` bytes, none when zero. Borrow the pinned pair for
    /// admission; no bridge input or concatenation.
    pub fn entry_timeline_module(
        &mut self,
        now: f64,
        remaining_ms: f64,
        configuration: usize,
        receipt: &[u8],
        module: &[u8],
    ) -> u32 {
        if !remaining_ms.is_finite() || remaining_ms <= 0.0 || remaining_ms > 900.0 {
            return self.invalid();
        }
        let deadline =
            std::time::Instant::now() + std::time::Duration::from_secs_f64(remaining_ms / 1000.0);
        self.entry_timeline_module_until(now, configuration, deadline, receipt, module)
    }
    /// The same until `deadline`, not within WidgetKit's 900 ms: a test of
    /// admission bounds only a hang.
    #[doc(hidden)]
    pub fn entry_timeline_module_until(
        &mut self,
        now: f64,
        configuration: usize,
        deadline: std::time::Instant,
        receipt: &[u8],
        module: &[u8],
    ) -> u32 {
        if receipt.len() > 1 << 20
            || module.len() > 32 << 20
            || receipt.is_empty() != module.is_empty()
        {
            return self.invalid();
        }
        let Ok(text) = std::str::from_utf8(receipt) else {
            return self
                .emit(serde_json::json!({"error":"invalid snapshot module receipt"}).to_string());
        };
        self.entry_timeline_until(now, configuration, deadline, text, module)
    }
    fn invalid(&mut self) -> u32 {
        self.emit(
            serde_json::json!({"error":"invalid snapshot input or expired deadline"}).to_string(),
        )
    }
    fn entry_timeline_until(
        &mut self,
        now: f64,
        configuration: usize,
        deadline: std::time::Instant,
        receipt: &str,
        module: &[u8],
    ) -> u32 {
        if configuration > self.input.len() {
            return self.invalid();
        }
        let configuration = (configuration > 0).then(|| self.input[..configuration].to_vec());
        let result = self
            .host
            .as_mut()
            .ok_or_else(|| "not booted".to_owned())
            .and_then(|host| {
                host.entry_timeline(
                    now,
                    configuration.as_deref(),
                    self.links.io,
                    (!receipt.is_empty()).then_some((receipt, module)),
                    deadline,
                )
            });
        self.emit(match result {
            Ok(json) => json,
            Err(e) => serde_json::json!({"error":e}).to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_runner::{Answer, DataError, Store, Value};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    struct Data {
        asks: Arc<AtomicUsize>,
        writes: bool,
        unlinked: bool,
    }
    impl DataSource for Data {
        fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
            Err(DataError::UnknownSource(name.into()))
        }
        fn grants(&self) -> &str {
            "secret.keep test"
        }
        fn answer(
            &mut self,
            store: &mut Store,
            name: &str,
            args: &[Value],
        ) -> Result<Answer, DataError> {
            assert_eq!(name, "refresh");
            self.asks.fetch_add(1, Ordering::Relaxed);
            if self.unlinked {
                assert!(store.get("test").is_none());
                assert!(store.set("test", "refused").is_err());
            }
            if self.writes {
                store.set("test", "never persisted").unwrap();
            }
            // A configured widget's refresh titles its entry with the chosen rows.
            let title = match args.get(1) {
                Some(Value::Record(chosen)) => chosen[0].clone(),
                _ => Value::str("fresh"),
            };
            Ok(Answer::Now(Value::list(vec![Value::record(vec![
                args[0].clone(),
                Value::record(vec![title]),
            ])])))
        }
    }
    fn entry() -> Vec<u8> {
        contract::snapshot::compile("shape Props\n  title: string\ncomponent Card\n  props\n    title: string\n  view\n    text title\n", &contract::Widget { requires_secrets: false,
            kind: "card".into(), title: None, description: None, families: vec!["systemSmall".into()], watch_families: vec![], component: "Card".into(), props: "Props".into(), refresh: "refresh".into(), preview: serde_json::json!({"title":"preview"}), configuration: None
        }).unwrap().encode()
    }
    #[test]
    fn refresh_without_io_links_cannot_endow_or_validate_store_grants() {
        let entry = entry();
        let asks = Arc::new(AtomicUsize::new(0));
        let mut bridge = Bridge::with_links(crate::link::Links::of(crate::link::Uses::NONE));
        let mut bytes = entry.clone();
        bytes.extend_from_slice(b"card");
        bridge.input_write(&bytes);
        bridge.boot_entry(
            entry.len(),
            4,
            0,
            0,
            Data {
                asks: asks.clone(),
                writes: false,
                unlinked: true,
            },
            Hooks::none(),
            160.0,
            160.0,
        );
        bridge.entry_timeline(1234.0);
        assert_eq!(asks.load(Ordering::Relaxed), 1);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bridge.output).unwrap(),
            serde_json::json!([{"date":1234,"props":{"title":"fresh"}}])
        );
    }
    #[test]
    fn entry_boot_is_pure_and_typed_refresh_never_writes() {
        let entry = entry();
        let asks = Arc::new(AtomicUsize::new(0));
        let mut bridge = Bridge::new();
        for (props, expected) in [("", "preview"), ("{\"title\":\"supplied\"}", "supplied")] {
            let mut bytes = entry.clone();
            bytes.extend_from_slice(b"card");
            bytes.extend_from_slice(props.as_bytes());
            bridge.input_write(&bytes);
            bridge.boot_entry(
                entry.len(),
                4,
                props.len(),
                0,
                Data {
                    asks: asks.clone(),
                    writes: false,
                    unlinked: false,
                },
                Hooks::none(),
                160.0,
                160.0,
            );
            assert!(String::from_utf8_lossy(&bridge.output).contains(expected));
            assert_eq!(asks.load(Ordering::Relaxed), 0);
        }
        bridge.entry_timeline(1234.0);
        let timeline: serde_json::Value = serde_json::from_slice(&bridge.output).unwrap();
        assert_eq!(
            timeline,
            serde_json::json!([{"date":1234,"props":{"title":"fresh"}}])
        );
        assert_eq!(asks.load(Ordering::Relaxed), 1);
        bridge.host.as_mut().unwrap().runner_mut().data().writes = true;
        bridge.entry_timeline(1234.0);
        assert!(String::from_utf8_lossy(&bridge.output).contains("cannot write"));
        let mut bytes = entry.clone();
        bytes.extend_from_slice(b"card{\"title\":3}");
        bridge.input_write(&bytes);
        bridge.boot_entry(
            entry.len(),
            4,
            11,
            0,
            Data {
                asks: asks.clone(),
                writes: false,
                unlinked: false,
            },
            Hooks::none(),
            160.0,
            160.0,
        );
        assert!(String::from_utf8_lossy(&bridge.output).contains("declared shape"));
        bridge.boot(
            &entry,
            Data {
                asks,
                writes: false,
                unlinked: false,
            },
            Hooks::none(),
            160.0,
            160.0,
        );
        assert!(String::from_utf8_lossy(&bridge.output).contains("error"));
    }

    /// A configured widget renders the values the host supplies, its
    /// defaults when it supplies none, and defaults removed values and parameters.
    /// Its refresh receives the same values.
    #[test]
    fn entry_boot_and_refresh_read_the_chosen_configuration() {
        let manifest = contract::Manifest {
            json: serde_json::json!({"widgets":[{"kind":"card","families":["systemSmall"],"component":"Card",
                "props":"Props","refresh":"refresh","preview":{"title":"preview"},
                "configuration":{"title":"Card","parameters":[{"name":"rows","type":"enum","title":"Rows","default":"three",
                    "values":[{"value":"one","title":"1"},{"value":"three","title":"3"}]}]}}]}),
            id: "test.app".into(),
            name: "Test".into(),
            declared: true,
        };
        let widget = manifest.widgets().unwrap().remove(0);
        for field in ["string", "enum<\"one\", \"three\">"] {
            let entry = contract::snapshot::compile(&"shape Props\n  title: string\nshape Rows\n  rows: enum<\"one\", \"three\">\ncomponent Card\n  props\n    title: string\n  inject\n    snapshot_configuration: Rows\n  view\n    text `${title} rows=${snapshot_configuration.rows}`\n".replace("enum<\"one\", \"three\">", field), &widget).unwrap().encode();
            let mut bridge = Bridge::new();
            for (props, configuration, title, rows) in [
                ("", "", "preview", "three"),
                ("", "{\"rows\":\"one\"}", "preview", "one"),
                (
                    "",
                    "{\"rows\":\"one\",\"removed\":\"old\"}",
                    "preview",
                    "one",
                ),
                ("", "{}", "preview", "three"),
                (
                    "{\"title\":\"supplied\"}",
                    "{\"rows\":\"one\"}",
                    "supplied",
                    "one",
                ),
                ("", "{\"rows\":\"seven\"}", "preview", "three"),
                ("", "{\"columns\":\"one\"}", "preview", "three"),
            ] {
                let mut bytes = entry.clone();
                bytes.extend_from_slice(b"card");
                bytes.extend_from_slice(props.as_bytes());
                bytes.extend_from_slice(configuration.as_bytes());
                bridge.input_write(&bytes);
                bridge.boot_entry(
                    entry.len(),
                    4,
                    props.len(),
                    configuration.len(),
                    Data {
                        asks: Arc::new(AtomicUsize::new(0)),
                        writes: false,
                        unlinked: false,
                    },
                    Hooks::none(),
                    160.0,
                    160.0,
                );
                let output = String::from_utf8_lossy(&bridge.output);
                let expected = format!("{title} rows={rows}");
                assert!(output.contains(&expected), "{configuration}: {output}");
                bridge.input_write(configuration.as_bytes());
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
                bridge.entry_timeline_module_until(1234.0, configuration.len(), deadline, &[], &[]);
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&bridge.output).unwrap(),
                    serde_json::json!([{"date":1234,"props":{"title":rows}}]),
                    "{configuration}"
                );
            }
        }
    }
}
