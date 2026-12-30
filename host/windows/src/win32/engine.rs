//! The engine thread of one window: it takes the messages, wakes for timers and shows each frame.
use super::*;

pub(super) fn tick(window: &Targets, sender: &Option<std::sync::Weak<Sender<Message>>>) {
    if let Some(tx) = sender.as_ref().and_then(std::sync::Weak::upgrade) {
        // A full channel already has a turn waiting to drain the mailbox.
        let _ = tx.try_send(window.capture(Input::Tick));
    }
}

pub(super) fn engine<C: crate::Sources>(
    handle: usize,
    mut app: App<C>,
    size: (u32, u32),
    dpi: u32,
    targets: Targets,
    rx: Receiver<Message>,
    sender: Option<std::sync::Weak<Sender<Message>>>,
    #[cfg(feature = "before-unload")] decisions: Option<closing::Decisions>,
    #[cfg(all(feature = "titlebar", not(feature = "warp")))] cutout: Option<
        crate::titlebar::Cutout,
    >,
) -> Result<(), String> {
    #[cfg(feature = "player")]
    let audio = app.calls.media();
    #[cfg(feature = "outside")]
    let preview = exact_core_plan::show_file_required(app.program.app.plan())
        .then(|| app.calls.preview_files())
        .flatten();
    #[cfg(feature = "controls")]
    let mut files = exact_core_plan::needs_file_picker(app.program.app.plan())
        .then(Box::<crate::files::Files>::default);
    let window = targets.clone();
    let wake = {
        let sender = sender.clone();
        move || tick(&window, &sender)
    };
    let mut display = Display::start(
        &app.program,
        app.calls,
        size,
        dpi,
        targets.clone(),
        wake.clone(),
    )?;
    #[cfg(all(windows, feature = "uniform"))]
    let elsewhere = display.present_uniform(handle, wake.clone())?;
    #[cfg(not(all(windows, feature = "uniform")))]
    let elsewhere = false;
    #[cfg(feature = "picker-result")]
    if let Some((slot, _)) = &app.choice {
        if display.host.root_string(slot) != Some("") {
            return Err(format!("Start the picker with an empty string in {slot}."));
        }
    }
    #[cfg(feature = "quads")]
    if app.animation.is_none() {
        app.animation = Animation::from_contract(&mut display.host);
    }
    #[cfg(feature = "copy-text")]
    let press = {
        let current = std::rc::Rc::new(std::cell::Cell::new(None));
        // A report of an `iframe` brings the press of its link, which the message does not have.
        let press = {
            let message = current.clone();
            #[cfg(feature = "web")]
            let targets = targets.clone();
            move || {
                let press = message.get();
                #[cfg(feature = "web")]
                let press = targets.told_press().or(press);
                press
            }
        };
        #[cfg(feature = "text-export")]
        if C::TEXT_EXPORT {
            let press = press.clone();
            let copies = targets.copies.clone();
            display.host.on_text_export(move |name, text| {
                copies
                    .lock()
                    .unwrap()
                    .offer(press(), name, text, || unsafe {
                        PostMessageW(handle as HWND, save::PICK, 0, 0) != 0
                    });
            });
        }
        #[cfg(feature = "outside")]
        let file_press = press.clone();
        let copies = targets.copies.clone();
        let queue = move |output| {
            let queued = copies.lock().unwrap().queue(press(), output, || unsafe {
                PostMessageW(handle as HWND, WRITE, 0, 0) != 0
            });
            if !queued {
                eprintln!("Windows declined a stale, invalid or excess clipboard write or link");
            }
        };
        #[cfg(feature = "outside")]
        if C::OUTSIDE {
            let queue = queue.clone();
            let show = preview.map(|files| {
                let copies = targets.copies.clone();
                preview::worker(files, move |press, file| {
                    if let Err(reason) = copies::preview(
                        &copies,
                        press,
                        move || file.launch(),
                        || unsafe { PostMessageW(handle as HWND, WRITE, 0, 0) != 0 },
                    ) {
                        eprintln!("showFile: {reason}");
                    }
                })
            });
            use display::host::Launch;
            display.host.on_launch(move |request| match request {
                Launch::Web(address) => queue(copies::Output::Open(address.into())),
                Launch::File { path, title } => {
                    let (Some(worker), Some(token)) = (&show, file_press()) else {
                        return eprintln!("showFile: no current press or file viewer");
                    };
                    if !worker.offer((token, path.to_owned(), title.to_owned())) {
                        eprintln!("showFile: viewer queue unavailable");
                    }
                }
            });
        }
        display
            .host
            .on_copy(move |text| queue(copies::Output::Copy(text.into())));
        current
    };
    #[cfg(all(feature = "titlebar", not(feature = "warp")))]
    let cutout = cutout.as_ref();
    #[cfg(feature = "system-theme")]
    let mut shade = None;
    #[cfg(feature = "system-theme")]
    let title_bar = |dark| unsafe {
        #[cfg(all(feature = "titlebar", not(feature = "warp")))]
        if let Some(cutout) = cutout {
            return cutout.set_dark(handle as _, dark);
        }
        theme::title_bar(handle as _, dark);
    };
    let start = Instant::now();
    #[cfg(feature = "place")]
    let start = display.host.origin().unwrap_or(start);
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    display.host.lend_clock(Box::new(now))?;

    #[cfg(feature = "warp")]
    let premultiplied = cfg!(feature = "quads")
        && retained::input_driven(&mut display.host, app.animation.as_ref());

    // One frame in flight. Only the engine thread waits for the result.
    let (frames, incoming) = mpsc::sync_channel::<(Frame, Vec<Quad>, (u32, u32), TextLayer)>(0);
    let (results, done) = mpsc::sync_channel(0);
    thread::scope(|scope| {
        #[cfg(feature = "player")]
        let playback = audio.map(|files| {
            let slot = targets.playback.clone();
            let publish = move |paused| transport::publish(handle, slot.as_deref(), paused);
            let playback = playback::Playback::start(
                scope,
                handle,
                files,
                C::MEDIA_TIME,
                C::MEDIA_SEEK,
                wake,
                publish,
            );
            if C::MEDIA_SEEK {
                display.host.on_media_seek(playback.seeker());
            }
            if C::VIDEO {
                display.host.pictures_with(playback.pictures());
            }
            playback
        });
        scope.spawn(move || {
            let aware =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            if aware.is_null() {
                let failure = error("SetThreadDpiAwarenessContext");
                if incoming.recv().is_ok() {
                    let _ = results.send(Err(failure));
                }
                return;
            }
            #[cfg(feature = "warp")]
            let mut present = composition::presenter(handle, premultiplied);
            #[cfg(not(feature = "warp"))]
            let present = |frame: &Frame, _: &[Quad], pixels, _: &TextLayer| {
                blit(
                    handle as HWND,
                    frame,
                    pixels,
                    #[cfg(feature = "titlebar")]
                    cutout,
                )
            };
            for (frame, batch, pixels, text) in incoming {
                if results
                    .send(present(&frame, &batch, pixels, &text).map(|_| (frame, batch)))
                    .is_err()
                {
                    break;
                }
            }
        });
        let show = move |frame: Frame, batch: Vec<Quad>, pixels, text| {
            if elsewhere {
                return Ok((frame, batch));
            }
            frames
                .send((frame, batch, pixels, text))
                .map_err(|_| "presenter stopped")?;
            done.recv().map_err(|_| "presenter stopped")?
        };
        #[cfg(feature = "authored-tests")]
        let (mut buttons, mut hold) = (Some(0), None);
        let mut input = targets.capture(Input::Tick);
        let mut pending = None;
        let mut minimized = false;
        #[cfg(feature = "resident")]
        let mut page = size;
        #[cfg(feature = "post-attention")]
        let mut minimized_at = 0;
        #[cfg(feature = "tray")]
        let (mut icons, mut commands) = (tray::Painter::default(), None);
        #[cfg(feature = "tray")]
        let mut needs_icon =
            targets.look.kept.now().0 && !app.shell.as_ref().is_some_and(|s| s.keep);
        let mut caption = String::new();
        #[cfg(not(feature = "shell"))]
        let untitled = "Exact".to_owned();
        #[cfg(feature = "shell")]
        let (untitled, mut opened) = match app.shell.take() {
            Some(shell) => shell.start(&mut display),
            None => ("Exact".to_owned(), None),
        };
        loop {
            #[cfg(feature = "authored-tests")]
            {
                hold = input.hold.take().or(hold);
            }
            #[cfg(feature = "slider")]
            if let Some(drag) = input.drag.take() {
                if let Some(x) = drag.lock().unwrap().take() {
                    input.input = Input::Drag(x);
                }
            }
            #[cfg(feature = "shell")]
            shell::latest(&mut input);
            #[cfg(feature = "text-export")]
            if let Some(job) = input.save.take() {
                job.write(handle, &targets)?;
            }
            #[cfg(feature = "controls")]
            if let Some(files) = &mut files {
                if files.finish(&mut display.host)?
                    && unsafe { PostMessageW(handle as HWND, options::FAILED, 0, 0) } == 0
                {
                    return Err(error("posting a file import error"));
                }
            }
            #[cfg(feature = "system-theme")]
            display
                .host
                .set_dark(targets.dark.load(std::sync::atomic::Ordering::Acquire));
            #[cfg(feature = "post-attention")]
            if matches!(input.input, Input::Size(..) | Input::Resize(..)) {
                minimized_at = input.minimized_at;
            }
            match input.input {
                Input::Size(w, h) | Input::Resize((w, h), _) => minimized = w == 0 || h == 0,
                _ => (),
            }
            // A hidden window draws nothing, as a minimized one.
            #[cfg(feature = "resident")]
            let minimized = minimized || targets.look.kept.now().0;
            #[cfg(feature = "appearance")]
            targets.look.apply(&mut display, minimized)?;
            if app.animation.is_none() {
                input = display.sample(input, &mut pending, || rx.try_recv().ok())?;
            }
            // `sample` can have taken a later size.
            #[cfg(feature = "resident")]
            {
                match input.input {
                    Input::Resize((w, h), _) if w != 0 && h != 0 => page = (w, h),
                    _ => (),
                }
                display.host.follow_screen(targets.look.fills(page))?;
            }
            #[cfg(feature = "text-drag")]
            let down = outgoing::receive(handle, &mut display, &mut input);
            #[cfg(feature = "copy-text")]
            press.set(input.press);
            #[cfg(feature = "tray")]
            if let Some((node, generation)) = input.status.take() {
                display.host.press_placed(node, generation)?;
            }
            #[cfg(feature = "shortcut-menu")]
            let request = shortcut::receive(&mut display, &mut input)?;
            #[cfg(feature = "before-unload")]
            let requested = matches!(input.input, Input::Close);
            #[cfg(feature = "picker-result")]
            let accepts = input.picker_acceptance();
            #[cfg(feature = "player")]
            if let (Input::Expose, Some(player)) = (&input.input, &playback) {
                player.expose();
            }
            #[cfg(feature = "authored-tests")]
            if observations::button(&input.input) {
                let accepted = display.view.accept_for::<C>(&input);
                buttons = if accepted.as_ref().is_some_and(observations::button) {
                    buttons.map(|n| n + 1)
                } else {
                    None
                };
            }
            let running = if cfg!(feature = "quads") {
                let animation = app.animation.as_mut().map(|a| (a, start.elapsed()));
                display.composed_text(input, animation, &show)?
            } else {
                display.deliver(input, |frame, pixels| {
                    show(frame, Vec::new(), pixels, TextLayer::default()).map(|(f, _)| f)
                })?
            };
            #[cfg(feature = "shell")]
            {
                shell::point(handle, &targets, display.host.cursor());
                if let Some(opened) = opened.take() {
                    opened(shell::Window::new(handle));
                }
            }
            #[cfg(feature = "text-drag")]
            if let Some(ticket) = down {
                ticket.arm(targets.version.load(std::sync::atomic::Ordering::Acquire));
            }
            #[cfg(feature = "copy-text")]
            press.set(None);
            #[cfg(feature = "system-theme")]
            if shade.replace(display.host.dark()) != Some(display.host.dark()) {
                title_bar(display.host.dark());
            }
            if !running {
                #[cfg(feature = "before-unload")]
                if let Some(decisions) = &decisions {
                    if !closing::commit(handle, decisions, &display)? {
                        display.host.take_close();
                        input = targets.capture(Input::Tick);
                        continue;
                    }
                }
                #[cfg(feature = "picker-result")]
                if let Some((slot, tx)) = app.choice {
                    if let Some(key) = display.host.root_string(slot).filter(|key| accepts(key)) {
                        let _ = tx.send(key.to_owned());
                    }
                }
                break;
            }
            // The window hides only once an icon can bring it back.
            #[cfg(feature = "tray")]
            {
                // Only the first frame can tell whether a conditional status item is present.
                if std::mem::take(&mut needs_icon) && display.host.statuses().is_empty() {
                    resident::ask(handle, true);
                }
                icons.publish(&display.host, &targets.tray);
                bar::publish(&display.host, &targets.bar, &mut commands, handle);
            }
            #[cfg(feature = "resident")]
            if let Some(show) = display.host.take_window() {
                resident::ask(handle, show);
            }
            #[cfg(feature = "resident")]
            if let Some(full) = display.host.take_screen() {
                resident::fill(handle, full);
            }
            #[cfg(feature = "post-attention")]
            if let Some(slot) = &targets.attention {
                if display.host.take_post_attention()
                    && minimized
                    && slot.lock().unwrap().request(minimized_at)
                {
                    if unsafe { PostMessageW(handle as HWND, ATTENTION, 0, 0) } == 0 {
                        slot.lock().unwrap().take(true);
                    }
                }
            }
            if let Some(slot) = &targets.caption {
                let title = display
                    .host
                    .title()
                    .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.contains('\0'))
                    .unwrap_or(&untitled);
                if title != caption {
                    title.clone_into(&mut caption);
                    let wide = title.encode_utf16().chain([0]).collect();
                    let notify = slot.lock().unwrap().replace(wide).is_none();
                    if notify && unsafe { PostMessageW(handle as HWND, CAPTION, 0, 0) } == 0 {
                        return Err(error("posting the window title"));
                    }
                }
            }
            #[cfg(feature = "fields")]
            if !minimized {
                entry::publish(handle, &mut display)?;
            }
            // A document goes on behind a minimized window.
            #[cfg(feature = "web")]
            frames::publish(handle, &mut display)?;
            #[cfg(feature = "controls")]
            if minimized {
                targets.options.lock().unwrap().hide(&mut display.host);
            } else {
                options::queue(handle, &mut display, files.as_deref_mut(), &sender);
            }
            #[cfg(feature = "hints")]
            let active = !minimized && targets.look.active();
            #[cfg(feature = "hints")]
            hints::publish(handle, &mut display, start.elapsed(), active)?;
            #[cfg(feature = "before-unload")]
            if requested {
                closing::notify(handle)?;
            }
            #[cfg(feature = "shortcut-menu")]
            if let Some(at) = request {
                shortcut::queue(handle, &display, at)?;
            }
            #[cfg(feature = "player")]
            if let Some(player) = &playback {
                let companion = display.host.companion();
                let mut tracks = companion.audio.values();
                let track = tracks.next();
                if tracks.next().is_some() {
                    return Err("Windows supports one active media element.".into());
                }
                let video = track.map(|t| t.node).filter(|node| {
                    let meta = companion.nodes.get(node);
                    C::VIDEO && meta.is_some_and(|m| m.semantic_tag.as_deref() != Some("audio"))
                });
                let video = video.map(|node| {
                    let room = display.box_size(node);
                    let shown = display.host.presented().and_then(|p| p.video);
                    let target = if room.0 == 0 || room.1 == 0 {
                        playback::Target::Hidden
                    } else {
                        let grid =
                            display::frame::Grid::new(display.host.size(), display.view.shown);
                        playback::Target::for_video(shown.filter(|v| v.node == node), grid)
                    };
                    (room, target)
                });
                let timed = C::MEDIA_TIME || C::MEDIA_RATE;
                let admission = targets.buttons.media().filter(|_| timed);
                let pressed = display.host.pointer_pressed();
                let idle = || {
                    if timed && pending.is_none() {
                        pending = rx.try_recv().ok();
                    }
                    timed && pending.is_none() && !pressed
                };
                let volume = track.and_then(|t| companion.audio_volume.get(&t.node).copied());
                let rate = track
                    .filter(|_| C::MEDIA_RATE)
                    .map(|t| companion.audio_rate.get(&t.node).copied().unwrap_or(1.));
                let (event, clear) =
                    player.update(track, volume, rate, video, minimized, admission, idle);
                if let Some(track) = track.filter(|_| clear || event.is_some()).cloned() {
                    if clear {
                        display.host.forget_picture(&track.source);
                    }
                    let redraw = event.is_some() || display.host.stale();
                    if let Some(event) = event {
                        display.host.audio_event(&track, event)?;
                    }
                    if redraw {
                        pending.get_or_insert_with(|| targets.capture(Input::Tick));
                    }
                }
            }
            // The window has its messages about fields and documents by now.
            #[cfg(feature = "authored-tests")]
            if observations::publish(&display, handle, buttons, !elsewhere, hold)? {
                observations::keep_still(hold.take())?;
            }
            let clock = start.elapsed();
            let deadline = display
                .host
                .deadline()
                .map(|at| Duration::from_secs_f64(at / 1000.0));
            let sample = app
                .animation
                .as_ref()
                .filter(|_| !minimized)
                .and_then(Animation::deadline);
            #[cfg(feature = "hints")]
            let sample = sample.into_iter().chain(display.hint_due());
            input = if let Some(event) = pending.take() {
                event
            } else {
                match deadline.into_iter().chain(sample).min() {
                    Some(at) => {
                        let wait = at.saturating_sub(clock);
                        match rx.recv_timeout(wait) {
                            Ok(event) => event,
                            Err(RecvTimeoutError::Timeout) => targets.capture(Input::Tick),
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    None => match rx.recv() {
                        Ok(event) => event,
                        Err(_) => break,
                    },
                }
            };
            // Neither a continuous input stream nor a timer faster than
            // the display should starve the other.
            display.host.wake(now())?;
        }
        Ok(())
    })
}
