const F32_LIMIT_MS: f64 = f32::MAX as f64 * 1000.0;

#[derive(Default)]
pub(crate) struct Timeline {
    last_ms: Option<f64>,
    elapsed_ms: f64,
    rate: f64,
    resuming: bool,
}

#[cfg(test)]
mod tests {
    use super::Timeline;

    #[test]
    fn an_unstamped_resume_excludes_time_without_paused_draws() {
        let mut timeline = Timeline::default();
        timeline.play(1., None);
        assert_eq!(timeline.at(0.), 0.);
        assert_eq!(timeline.at(1000.), 1.);
        timeline.play(0., None);
        timeline.play(1., None);
        assert_eq!(timeline.at(61000.), 1.);
        assert_eq!(timeline.at(62000.), 2.);
        timeline.play(1., None);
        assert_eq!(timeline.at(63000.), 3.);
        timeline.play(0., None);
        timeline.play(1., None);
        timeline.play(2., Some(70000.));
        assert_eq!(timeline.at(71000.), 5.);
        timeline.play(0., None);
        timeline.play(1., None);
        timeline.play(2., None);
        assert_eq!(timeline.at(80000.), 5.);
        assert_eq!(timeline.at(81000.), 7.);
    }

    #[test]
    fn a_frame_older_than_a_paused_draw_does_not_count_the_pause() {
        let mut timeline = Timeline::default();
        timeline.play(1., None);
        timeline.at(0.);
        timeline.play(0., Some(1000.));
        assert_eq!(timeline.at(3000.), 1.);
        timeline.play(1., None);
        assert_eq!(timeline.at(1500.), 1.);
        assert_eq!(timeline.at(4000.), 1.);
        assert_eq!(timeline.at(5000.), 2.);
    }

    #[test]
    fn a_stamp_that_keeps_the_rate_is_a_moment_the_clock_has_reached() {
        let mut running = Timeline::default();
        running.play(1., None);
        running.at(0.);
        running.play(1., Some(3000.));
        running.play(0., Some(500.));
        assert_eq!(running.at(4000.), 3.);
        let mut paused = Timeline::default();
        paused.play(1., None);
        paused.at(0.);
        paused.play(0., Some(1000.));
        paused.play(0., Some(3000.));
        paused.play(1., None);
        assert_eq!(paused.at(2000.), 1.);
        assert_eq!(paused.at(3500.), 1.);
        assert_eq!(paused.at(4500.), 2.);
    }

    #[test]
    fn no_order_of_frames_and_binds_adds_time_its_rates_do_not_allow() {
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = |bound: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % bound
        };
        for _ in 0..20_000 {
            let mut timeline = Timeline::default();
            let (mut reached, mut rate, mut allowed_ms) = (None::<f64>, 0., 0.);
            let (mut clock, mut shown, mut log) = (0., 0., Vec::new());
            for _ in 0..12 {
                clock += next(4) as f64 * 250.;
                let time = (clock - (next(3) * next(5)) as f64 * 250.).max(0.);
                let to = [0., 0., 0.5, 1., 2.][next(5) as usize];
                let event = next(4);
                if event != 0 {
                    allowed_ms += rate * (time - reached.unwrap_or(time)).max(0.);
                    reached = Some(reached.map_or(time, |reached: f64| reached.max(time)));
                }
                match event {
                    0 => {
                        log.push(format!("play {to}"));
                        timeline.play(to, None);
                        rate = to;
                    }
                    1 => {
                        log.push(format!("play {to} at {time}"));
                        timeline.play(to, Some(time));
                        rate = to;
                    }
                    _ => {
                        log.push(format!("frame {time}"));
                        let now = timeline.at(time);
                        assert!(now >= shown && now <= allowed_ms / 1000., "{now}: {log:?}");
                        shown = now;
                    }
                }
            }
        }
    }

    #[test]
    fn a_stamped_bind_at_the_same_rate_ends_an_unstamped_resume() {
        let mut timeline = Timeline::default();
        timeline.play(1., None);
        timeline.at(0.);
        assert_eq!(timeline.at(1000.), 1.);
        timeline.play(0., None);
        timeline.play(1., None);
        timeline.play(1., Some(5000.));
        assert_eq!(timeline.at(6000.), 2.);
    }

    #[test]
    fn a_pause_cancels_an_unstamped_resume_no_frame_has_seen() {
        for pause in [None, Some(None), Some(Some(1000.))] {
            let mut timeline = Timeline::default();
            timeline.play(1., None);
            timeline.at(0.);
            timeline.play(0., None);
            assert_eq!(timeline.at(3000.), 0.);
            if let Some(stamp) = pause {
                timeline.play(1., None);
                timeline.play(0., stamp);
            }
            timeline.play(1., Some(2000.));
            assert_eq!(timeline.at(4000.), 1., "{pause:?}");
        }
    }

    #[test]
    fn a_time_that_is_not_finite_is_no_frame_and_no_stamp() {
        for time in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut timeline = Timeline::default();
            assert_eq!(timeline.at(time), 0.);
            timeline.play(1., None);
            assert_eq!(timeline.at(1000.), 0., "{time}");
            assert_eq!(timeline.at(time), 0., "{time}");
            assert_eq!(timeline.at(2000.), 1., "{time}");
            timeline.play(0., Some(2000.));
            timeline.play(1., Some(time));
            assert_eq!(timeline.at(5000.), 1., "{time}");
            assert_eq!(timeline.at(5500.), 1.5, "{time}");
        }
    }

    #[test]
    fn a_changed_rate_keeps_the_time_it_has_reached() {
        let mut timeline = Timeline::default();
        timeline.play(1., None);
        assert_eq!(timeline.at(0.), 0.);
        assert_eq!(timeline.at(1000.), 1.);
        timeline.play(2., Some(2000.));
        assert_eq!(timeline.at(2000.), 2.);
        assert_eq!(timeline.at(3000.), 4.);
        timeline.play(0.5, None);
        assert_eq!(timeline.at(5000.), 5.);
        timeline.play(4., Some(4000.));
        assert_eq!(timeline.at(5000.), 5.);
        timeline.play(0., Some(4500.));
        assert_eq!(timeline.at(6000.), 5.);
        timeline.play(1., Some(5500.));
        assert_eq!(timeline.at(7000.), 6.);
    }

    #[test]
    fn time_never_goes_back() {
        let mut timeline = Timeline::default();
        timeline.play(1., None);
        timeline.at(0.);
        assert_eq!(timeline.at(1000.), 1.);
        timeline.play(10., Some(1010.));
        assert_eq!(timeline.at(1001.), 1.01);
        assert_eq!(timeline.at(1010.), 1.01);
        assert_eq!(timeline.at(1020.), 1.11);
        timeline.play(0., Some(1520.));
        timeline.play(1., Some(1270.));
        assert_eq!(timeline.at(1620.), 6.21);
        timeline.play(3., Some(1500.));
        assert_eq!(timeline.at(1520.), 6.21);
        assert_eq!(timeline.at(1720.), 6.51);
    }

    #[test]
    fn a_frame_between_two_changes_does_not_move_the_second() {
        let held = |draw: bool| {
            let mut timeline = Timeline::default();
            timeline.play(1., None);
            timeline.at(0.);
            timeline.at(1000.);
            timeline.play(100., Some(1100.));
            if draw {
                timeline.at(1001.);
            }
            timeline.play(0., Some(1005.));
            timeline.at(1200.)
        };
        assert_eq!(held(false), 1.1);
        assert_eq!(held(true), 1.1);
    }

    #[test]
    fn time_stops_at_the_largest_f32() {
        let mut timeline = Timeline::default();
        timeline.play(f64::MAX, None);
        timeline.at(0.);
        assert_eq!(timeline.at(1000.), f64::from(f32::MAX));
        timeline.play(1., Some(1000.));
        assert_eq!(timeline.at(999.), f64::from(f32::MAX));
        assert_eq!(timeline.at(2000.), f64::from(f32::MAX));
        let mut rounded = Timeline::default();
        rounded.play(f64::from(f32::MAX) * (1. - 2f64.powi(-27)), None);
        rounded.at(0.);
        let time = rounded.at(1000.);
        assert!(time < f64::from(f32::MAX));
        assert_eq!(time as f32, f32::MAX);
        assert!(rounded.stopped());
    }

    #[test]
    fn a_span_that_is_not_a_number_adds_no_time() {
        let mut timeline = Timeline::default();
        timeline.play(1., None);
        timeline.at(0.);
        assert_eq!(timeline.at(f64::NAN), 0.);
        assert_eq!(timeline.at(1000.), 1.);
        let mut resting = Timeline::default();
        resting.at(f64::MIN);
        assert_eq!(resting.at(f64::MAX), 0.);
    }
}

impl Timeline {
    pub fn play(&mut self, rate: f64, at_ms: Option<f64>) {
        match at_ms.filter(|at| at.is_finite()) {
            Some(at) => {
                self.at(at);
            }
            // A resting host need not draw between pause and resume.
            None if self.rate == 0.0 => self.resuming = true,
            None => {}
        }
        self.resuming &= rate != 0.0;
        self.rate = rate;
    }

    pub fn at(&mut self, now_ms: f64) -> f64 {
        if now_ms.is_finite() {
            let last = self.last_ms.unwrap_or(now_ms);
            let gained = self.rate * (now_ms - last);
            if !self.resuming {
                if gained > 0.0 {
                    self.elapsed_ms = (self.elapsed_ms + gained).min(F32_LIMIT_MS);
                }
            } else if now_ms >= last {
                self.resuming = false;
            }
            self.last_ms = Some(now_ms.max(last));
        }
        self.elapsed_ms / 1000.0
    }

    pub fn stopped(&self) -> bool {
        (self.elapsed_ms / 1000.0) as f32 >= f32::MAX
    }
}
