//! A terminal's picture: the lines that its own thread writes, in a grid of text (LLP 1009).
#![forbid(unsafe_code)]

mod source;

use exact_gpu_cells::{Cell, Grid, PIPELINES, Selection};
use exact_gpu_surface::*;
use source::Source;
use std::time::Duration;

const INK: [u8; 4] = [222, 222, 222, 255];
const FAILED: [u8; 4] = [255, 120, 110, 255];
const GROUND: [f32; 4] = [0.05, 0.05, 0.07, 1.0];
/// The columns and rows that a measurement fills, whatever the canvas shows of them.
const MEASURED: [usize; 2] = [200, 60];
const MEASURES_FOR: Duration = Duration::from_secs(60);

pub struct Terminal {
    grid: Grid,
    line: String,
    draft: String,
    marked: [u32; 2],
    glyphs: Box<dyn Glyphs>,
    source: Source,
    waker: Waker,
    /// The number of the line at the top of the canvas, with the part of it that is out of
    /// sight. None stays with the newest lines.
    top: Option<f64>,
    /// The number of the line in the grid's first row.
    first: usize,
    /// The height of a line in points, and how many lines the canvas shows.
    page: Option<(f64, usize)>,
    /// Where the finger that scrolls was last.
    held: Option<f32>,
    /// The anchor and moving end, in log lines and columns.
    selection: Option<[[usize; 2]; 2]>,
    /// The times of a measurement's frames.
    measure: Option<Vec<Duration>>,
}

impl Terminal {
    /// Scrolls by points. Positive numbers go to newer lines.
    fn scroll(&mut self, points: f32) {
        let Some((height, shown)) = self.page else {
            return;
        };
        let log = self.source.log.lock().unwrap();
        let end = log.count.saturating_sub(shown) as f64;
        let top = self.top.unwrap_or(end) + f64::from(points) / height;
        self.top = (top < end).then(|| top.max(log.first() as f64));
    }

    fn select(&mut self, pointer: Pointer) {
        let (Some((height, _)), Some([w, h])) = (self.page, self.grid.cell()) else {
            return;
        };
        let scale = h as f64 / height;
        let [x, y] = pointer.at.map(|v| f64::from(v) * scale);
        let row = ((y + f64::from(self.grid.offset)) / f64::from(h)) as usize;
        let column = (x / f64::from(w)).round() as usize;
        let at = [
            self.first + row.min(self.grid.rows()),
            column.min(self.grid.columns()),
        ];
        match pointer.phase {
            Phase::Down => self.selection = Some([at, at]),
            Phase::Move | Phase::Up => {
                if let Some([_, end]) = &mut self.selection {
                    *end = at;
                }
            }
            Phase::Cancel => self.selection = None,
            _ => {}
        }
    }

    /// Puts the lines that the canvas shows in the grid.
    fn fill(&mut self, view: &View, [width, height]: [u32; 2]) {
        let shown = (view.size[1] / height).max(1) as usize;
        self.page = Some((f64::from(height) / f64::from(view.scale), shown));
        let log = self.source.log.lock().unwrap();
        let end = log.count.saturating_sub(shown) as f64;
        let top = self.top.unwrap_or(end).max(log.first() as f64);
        // A line that is cut at the top leaves room for a part of two below.
        let (columns, rows) = ((view.size[0] / width).max(1) as usize, shown + 2);
        if [columns, rows] != [self.grid.columns(), self.grid.rows()] {
            self.grid.resize(columns, rows);
        }
        let first = top as usize;
        // Rows that only move are not uploaded again.
        self.grid.scroll(first as isize - self.first as isize);
        self.first = first;
        self.grid.selection = self.selection.map(|ends| {
            let [a, b] = ends.map(|[line, column]| {
                if line < first {
                    [0, 0]
                } else {
                    [line - first, column]
                }
            });
            Selection {
                start: a.min(b),
                end: a.max(b),
                color: [55, 95, 170, 255],
            }
        });
        self.grid.offset = (top.fract() * f64::from(height)).round() as f32;
        for row in 0..rows {
            let line = log.line(first + row).unwrap_or_default();
            let foreground = if line.contains(" 500 ") { FAILED } else { INK };
            let mut cells = vec![Cell::default(); columns];
            for (cell, letter) in cells.iter_mut().zip(line.chars()) {
                *cell = Cell {
                    glyph: letter.into(),
                    foreground,
                    ..Cell::default()
                };
            }
            self.grid.set(row, 0, &cells);
        }
        if self.top.is_none() {
            let mut column = 0;
            if !self.line.is_empty() || !self.draft.is_empty() {
                let (cells, end) = self.prompt(columns);
                self.grid.set(shown - 1, 0, &cells);
                column = end;
            }
            let x = (column as u32 * width).min(view.size[0].saturating_sub(1));
            let y = (shown as u32 - 1) * height;
            self.waker.set_text_cursor(
                [x as f32 / view.scale, y as f32 / view.scale],
                height as f32 / view.scale,
            );
        }
    }

    fn prompt(&self, columns: usize) -> (Vec<Cell>, usize) {
        let mut cells = vec![Cell::default(); columns];
        let mut offset = 0;
        let draft = self.draft.chars().map(|letter| {
            let marked = (self.marked[0]..self.marked[1]).contains(&offset);
            offset += letter.len_utf16() as u32;
            (letter, marked)
        });
        let line = "$ ".chars().chain(self.line.chars());
        let length = line.clone().count() + self.draft.chars().count();
        let skip = length.saturating_sub(columns);
        let letters = line.map(|c| (c, false)).chain(draft).skip(skip);
        for (cell, (letter, marked)) in cells.iter_mut().zip(letters) {
            cell.glyph = letter.into();
            cell.foreground = INK;
            if marked {
                cell.flags = exact_gpu_cells::cell_flag::UNDERLINE;
            }
        }
        (cells, length.min(columns))
    }

    /// The prompt stays at the end of the line, so a forward delete has no target.
    fn edit(&mut self, edit: &Edit) {
        self.top = None;
        match edit {
            Edit::Compose { text, marked } => {
                self.draft.clone_from(text);
                self.marked = *marked;
            }
            Edit::Commit(text) => {
                self.draft.clear();
                for letter in text.chars() {
                    if letter == '\n' {
                        self.source
                            .log
                            .lock()
                            .unwrap()
                            .add(format!("$ {}", self.line));
                        self.line.clear();
                    } else if self.line.len() < 4096 {
                        self.line.push(letter);
                    }
                }
            }
            Edit::Delete {
                before,
                code_points,
                ..
            } => {
                let mut left = *before;
                while left > 0 {
                    let Some(letter) = self.line.pop() else { break };
                    left = left.saturating_sub(if *code_points {
                        1
                    } else {
                        letter.len_utf16() as u32
                    });
                }
            }
        }
    }

    /// A hardware key edits the line as the software keyboard does.
    fn key(&mut self, key: Key<'_>) {
        let edit = match (key.text(), key.key) {
            (Some(text), _) => Edit::Commit(text.into()),
            (None, "Enter") if key.down => Edit::Commit("\n".into()),
            (None, "Backspace") if key.down => Edit::Delete {
                before: 1,
                after: 0,
                code_points: true,
            },
            _ => return,
        };
        self.edit(&edit);
    }

    fn zoom(&mut self, scale: f32) {
        self.grid.size = (self.grid.size * scale).clamp(6.0, 40.0);
    }

    /// Changes every cell, and says after a minute how many of the display's updates had no
    /// frame. Answers whether the measurement goes on.
    fn measure(&mut self, now: Duration) -> bool {
        let Some(times) = &mut self.measure else {
            return false;
        };
        times.push(now);
        let [columns, rows] = MEASURED;
        if [columns, rows] != [self.grid.columns(), self.grid.rows()] {
            self.grid.resize(columns, rows);
        }
        self.grid.offset = 0.0;
        let count = times.len();
        for row in 0..rows {
            let cells: Vec<Cell> = (0..columns)
                .map(|column| Cell {
                    glyph: 33 + ((row * 31 + column * 7 + count) % 94) as u32,
                    foreground: INK,
                    background: [
                        (row * 4) as u8,
                        (count % 128) as u8,
                        (column / 2) as u8,
                        255,
                    ],
                    flags: 0,
                })
                .collect();
            self.grid.set(row, 0, &cells);
        }
        if now - times[0] < MEASURES_FOR {
            return true;
        }
        let mut gaps: Vec<_> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
        gaps.sort_unstable();
        let (update, longest) = (gaps[gaps.len() / 2], gaps[gaps.len() - 1]);
        let updates = ((now - times[0]).as_secs_f64() / update.as_secs_f64()).round() as usize;
        let _ = self.waker.send(format!(
            "{count} frames, {} missed, longest gap {} ms",
            (updates + 1).saturating_sub(count),
            longest.as_millis(),
        ));
        self.measure = None;
        false
    }
}

impl Surface for Terminal {
    const ARGS: &'static [Arg] = &[Arg::string("name"), Arg::string("work")];
    const PIPELINES: &'static [Pipeline] = &PIPELINES;

    fn new(cx: &mut Cx) -> Result<Self, Refusal> {
        Ok(Self {
            grid: Grid::new(80, 24),
            line: String::new(),
            draft: String::new(),
            marked: [0, 0],
            glyphs: cx.glyphs(),
            source: Source::new(cx.waker()),
            waker: cx.waker(),
            top: None,
            first: 0,
            page: None,
            held: None,
            selection: None,
            measure: None,
        })
    }

    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        Ok(())
    }

    fn args(&mut self, args: &Args, _cx: &mut Cx) -> Result<(), Refusal> {
        let work = args.string("work")?;
        let writes = (work == "lines").then(|| args.string("name").map(str::to_owned));
        self.source.write(writes.transpose()?);
        self.measure = (work == "measure").then(Vec::new);
        Ok(())
    }

    fn input(&mut self, input: Input<'_>, _cx: &mut Cx) {
        match input {
            Input::Wheel(wheel) if wheel.modifiers.control => {
                self.zoom((-wheel.delta[1] / 400.0).exp())
            }
            Input::Wheel(wheel) => self.scroll(wheel.delta[1]),
            Input::Pinch(pinch) => self.zoom(pinch.scale),
            Input::Key(key) => self.key(key),
            Input::Pointer(p)
                if p.contact == 0 && matches!(p.kind, PointerKind::Mouse | PointerKind::Pen) =>
            {
                if p.button == 0 {
                    self.select(p);
                }
            }
            Input::Pointer(finger) if finger.contact == 0 => {
                let at = finger.at[1];
                if let (Phase::Move, Some(last)) = (finger.phase, self.held) {
                    self.scroll(last - at);
                }
                let down = matches!(finger.phase, Phase::Down | Phase::Move);
                self.held = down.then_some(at);
            }
            Input::Edit(edit) => self.edit(edit),
            Input::Message("newest") => self.top = None,
            _ => {}
        }
    }

    fn draw(&mut self, view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        let goes_on = self.measure(view.time);
        let mut next = loop {
            let cell = self.grid.cell();
            if let Some(cell) = cell.filter(|_| !goes_on) {
                self.fill(view, cell);
            }
            let next = self.grid.upload(view, gpu, &mut self.glyphs)?;
            // The first upload measures the font, and so does one after a new size.
            if self.grid.cell() == cell {
                break next;
            }
        };
        gpu.pass(GROUND, |pass| self.grid.paint(pass))?;
        if goes_on {
            next = Next::Frame;
        }
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use source::KEPT;
    use std::sync::Arc;
    use std::time::Instant;

    const SECOND: Duration = Duration::from_secs(1);

    fn work(work: &str) -> Args {
        Args::default()
            .with_string("name", "a")
            .with_string("work", work)
    }
    fn stage(does: &str) -> Stage<Terminal> {
        let mut stage = Stage::new().unwrap();
        stage.args(&work(does)).unwrap();
        stage
    }
    /// A terminal whose thread rests, with `count` lines that the test wrote.
    fn written(count: usize) -> Stage<Terminal> {
        let mut stage = stage("rest");
        write(&mut stage, count);
        stage
    }
    fn write(stage: &mut Stage<Terminal>, count: usize) {
        let terminal = stage.surface();
        let mut log = terminal.source.log.lock().unwrap();
        (0..count).for_each(|_| log.add("x".into()));
        drop(log);
        terminal.waker.wake();
        stage.run(SECOND).unwrap();
    }
    fn wheel(stage: &mut Stage<Terminal>, points: f32) {
        stage.input(Input::Wheel(Wheel {
            at: [1.0; 2],
            delta: [0.0, points],
            precise: true,
            phase: None,
            momentum: false,
            modifiers: Modifiers::default(),
        }));
        stage.run(SECOND).unwrap();
    }
    /// What the thread did, or a failure after ten seconds.
    fn until<T>(mut ask: impl FnMut() -> Option<T>) -> T {
        let end = Instant::now() + 10 * SECOND;
        loop {
            if let Some(found) = ask() {
                return found;
            }
            assert!(Instant::now() < end, "The thread did nothing.");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_prompt_keeps_the_end_in_view_and_marks_only_the_range() {
        let mut stage = stage("rest");
        stage.input(Input::Edit(&Edit::Compose {
            text: "a🙂éb".into(),
            marked: [3, 4],
        }));
        let (cells, end) = stage.surface().prompt(3);
        assert_eq!(end, 3);
        assert_eq!(stage.surface().prompt(10).1, 6);
        assert_eq!(cells[0].glyph, '🙂' as u32);
        assert_eq!(cells[1].glyph, 'é' as u32);
        assert_eq!(cells[2].glyph, 'b' as u32);
        assert_eq!(
            cells.iter().map(|c| c.flags).collect::<Vec<_>>(),
            [0, exact_gpu_cells::cell_flag::UNDERLINE, 0]
        );
    }

    #[test]
    fn typing_after_scrolling_places_the_caret_in_canvas_points() {
        let link = Link::new(Arc::new(|| {}));
        let mut terminal = Runner::<Terminal>::new(|| {}, link.clone(), || Box::new(Boxes))
            .unwrap()
            .surface;
        let view = View {
            size: [120, 95],
            scale: 3.0,
            time: SECOND,
            focused: true,
            read: false,
        };
        for _ in 0..10 {
            terminal.source.log.lock().unwrap().add("x".into());
        }
        terminal.fill(&view, [12, 24]);
        terminal.scroll(-12.);
        terminal.fill(&view, [12, 24]);
        assert_eq!(terminal.grid.offset, 12.);
        terminal.edit(&Edit::Compose {
            text: "にほん".into(),
            marked: [0, 3],
        });
        terminal.fill(&view, [12, 24]);
        assert_eq!(terminal.grid.offset, 0.);
        assert_eq!(link.text_cursor(), Some([20., 16., 8.]));
        terminal.fill(&view, [30, 42]);
        assert_eq!(link.text_cursor(), Some([119. / 3., 14., 14.]));
    }

    #[test]
    fn a_draft_replaces_its_preview_and_commits_once() {
        let mut stage = stage("rest");
        let input = |stage: &mut Stage<Terminal>, edit| stage.input(Input::Edit(&edit));
        input(&mut stage, Edit::Commit("a🙂".into()));
        input(
            &mut stage,
            Edit::Delete {
                before: 2,
                after: 0,
                code_points: false,
            },
        );
        for text in ["e", "é"] {
            input(
                &mut stage,
                Edit::Compose {
                    text: text.into(),
                    marked: [0, 1],
                },
            );
            assert_eq!(stage.surface().line, "a");
            assert_eq!(stage.surface().draft, text);
        }
        input(&mut stage, Edit::Commit("é".into()));
        assert!(stage.surface().draft.is_empty());
        input(&mut stage, Edit::Commit("\n".into()));
        assert_eq!(
            stage.surface().source.log.lock().unwrap().line(0),
            Some("$ aé")
        );
    }

    #[test]
    fn a_hardware_keyboard_edits_the_same_line() {
        let mut stage = stage("rest");
        let mut press = |name: &str, key: &str| {
            for down in [true, false] {
                stage.input(Input::Key(Key {
                    key,
                    ..Key::new(name, down)
                }));
            }
        };
        press("KeyA", "a");
        press("Quote", "Dead");
        press("KeyE", "é");
        press("KeyX", "x");
        press("Backspace", "Backspace");
        press("Enter", "Enter");
        assert_eq!(
            stage.surface().source.log.lock().unwrap().line(0),
            Some("$ aé")
        );
    }

    #[test]
    fn a_wheel_with_control_zooms() {
        let mut stage = stage("rest");
        let size = stage.surface().grid.size;
        stage.input(Input::Wheel(Wheel {
            at: [1.0; 2],
            delta: [0.0, -40.0],
            precise: false,
            phase: None,
            momentum: false,
            modifiers: Modifiers {
                control: true,
                ..Modifiers::default()
            },
        }));
        assert!(stage.surface().grid.size > size);
    }

    #[test]
    fn a_scrolled_terminal_stays_at_its_lines() {
        let mut stage = written(KEPT);
        let (height, shown) = stage.surface().page.unwrap();
        let last = KEPT - shown;
        assert_eq!(stage.surface().first, last);
        wheel(&mut stage, -2.5 * height as f32);
        assert_eq!(stage.surface().first, last - 3);
        assert_eq!(f64::from(stage.surface().grid.offset), height.round());
        write(&mut stage, 100);
        assert_eq!(stage.surface().first, last - 3);
        stage.input(Input::Message("newest"));
        stage.run(SECOND).unwrap();
        assert_eq!(stage.surface().first, last + 100);
        // The oldest line takes the view along when it goes.
        wheel(&mut stage, f32::MIN);
        assert_eq!(stage.surface().first, 100);
        write(&mut stage, 1);
        assert_eq!(stage.surface().first, 101);
    }

    #[test]
    fn a_new_line_uploads_one_row() {
        let mut stage = written(KEPT);
        let row = stage.surface().grid.columns() * size_of::<Cell>();
        write(&mut stage, 1);
        // The row that comes in below the last line is blank, and so was the one that left.
        let bytes = stage.frames().last().unwrap().bytes.len();
        assert!(bytes < 4 * row, "{bytes} bytes for rows of {row}");
    }

    #[test]
    fn a_mouse_or_pen_selects_in_reading_order_without_scrolling() {
        for kind in [PointerKind::Mouse, PointerKind::Pen] {
            let mut stage = written(100);
            let last = stage.surface().first;
            let height = stage.surface().page.unwrap().0 as f32;
            for (phase, row) in [(Phase::Down, 4.), (Phase::Move, 2.), (Phase::Up, 1.)] {
                stage.input(Input::Pointer(Pointer {
                    kind,
                    ..Pointer::new(phase, [0., row * height])
                }));
            }
            stage.run(SECOND).unwrap();
            let selection = stage.surface().grid.selection.unwrap();
            assert_eq!((selection.start, selection.end), ([1, 0], [4, 0]));
            assert_eq!(stage.surface().first, last);
        }
    }

    #[test]
    fn a_finger_scrolls_and_a_pinch_sets_the_size() {
        let mut stage = written(100);
        let (columns, last) = (stage.surface().grid.columns(), stage.surface().first);
        let (height, _) = stage.surface().page.unwrap();
        for (phase, at) in [(Phase::Down, 0.0), (Phase::Move, 4.0), (Phase::Up, 4.0)] {
            let at = [1.0, at * height as f32];
            stage.input(Input::Pointer(Pointer {
                kind: PointerKind::Touch,
                ..Pointer::new(phase, at)
            }));
        }
        stage.run(SECOND).unwrap();
        assert_eq!(stage.surface().first, last - 4);
        let (at, scale, phase) = ([1.0; 2], 2.0, Phase::Down);
        stage.input(Input::Pinch(Pinch { at, scale, phase }));
        stage.run(SECOND).unwrap();
        assert_eq!(stage.surface().grid.columns(), columns / 2);
    }

    #[test]
    fn a_measurement_uploads_every_cell_and_ends_at_rest() {
        let mut stage = stage("measure");
        stage.run(90 * SECOND).unwrap();
        let told = stage.message().unwrap();
        assert_eq!(told, "3602 frames, 0 missed, longest gap 16 ms");
        let frames = stage.frames();
        let cells = MEASURED[0] * MEASURED[1] * size_of::<Cell>();
        let full = frames.iter().filter(|frame| frame.bytes.len() >= cells);
        assert_eq!(full.count(), 3601);
        let count = frames.len();
        stage.run(60 * SECOND).unwrap();
        assert_eq!(stage.frames().len(), count);
    }

    #[test]
    fn the_thread_writes_names_itself_and_ends_with_the_surface() {
        let mut stage = stage("lines");
        assert_eq!(until(|| stage.message()), "a: 10000 lines");
        let log = stage.surface().source.log.clone();
        until(|| (log.lock().unwrap().count > KEPT).then_some(()));
        stage.args(&work("rest")).unwrap();
        drop(stage);
        until(|| (Arc::strong_count(&log) == 1).then_some(()));
    }
}
