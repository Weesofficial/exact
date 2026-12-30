//! Publish once per app and open a fresh private desktop for each case.
use super::*;
use crate::test_driver::{expect, TestResult};
use contract_syntax::{Step, TapForm};
use std::collections::BTreeMap;
use test_files::Case;
use web_test::{Problem, Unpublished};

/// A crop in the window's own pixels, of which a logical pixel can have several.
pub struct Shot {
    pub width: usize,
    /// Three bytes for each pixel, in rows from the top.
    pub rgb: Vec<u8>,
}

pub trait WindowsTestHost {
    fn tap(&mut self, id: &str) -> Result<(), Problem>;
    fn expect_text(&mut self, id: &str, value: &str) -> Result<(), Problem>;
    /// `rect` has the left, top, width and height in logical pixels of the element.
    fn screenshot(&mut self, id: &str, rect: [u32; 4]) -> Result<Shot, Problem>;
}

pub type Start = Box<dyn Fn() -> Result<Box<dyn WindowsTestHost>, String>>;
pub(super) type Publish = fn(&Path, &Path) -> Result<Start, Unpublished>;

pub fn windows_test(request: &Request, publish: Publish) -> Outcome {
    run_tests(request, None, Some(Driver::Windows(publish)))
}

enum Action<'a> {
    Tap(&'a str),
    Text(&'a str, &'a str),
    Screenshot(&'a str, [u32; 4], &'a str, Option<u8>),
}

impl<'a> Action<'a> {
    /// Whether later steps can run after this one finds a mismatch.
    fn is_independent(&self) -> bool {
        matches!(self, Self::Text(..) | Self::Screenshot(.., Some(_)))
    }

    fn execute(
        &self,
        window: &mut dyn WindowsTestHost,
        inputs: &mut Vec<String>,
        screenshots: &mut BTreeMap<&'a str, Shot>,
    ) -> Result<(), Problem> {
        match *self {
            Self::Tap(id) => window.tap(id).map(|()| inputs.push(format!("tap {id}"))),
            Self::Text(id, value) => window.expect_text(id, value),
            Self::Screenshot(id, rect, name, within) => {
                let shot = window.screenshot(id, rect)?;
                let Some(tolerance) = within else {
                    screenshots.insert(name, shot);
                    return Ok(());
                };
                let Some(saved) = screenshots
                    .get(name)
                    .filter(|s| (s.width, s.rgb.len()) == (shot.width, shot.rgb.len()))
                else {
                    return Err(Problem::Incomplete(format!(
                        "The window's scale changed after screenshot {name:?}."
                    )));
                };
                let why = expect::screenshot(
                    (id, name, tolerance),
                    (&saved.rgb, &shot.rgb),
                    (shot.width, 3),
                    (rect[2], rect[3]),
                );
                why.map_or(Ok(()), |why| Err(Problem::Failed(why)))
            }
        }
    }
}

fn admit(
    test: &contract_syntax::TestDecl,
) -> Result<Vec<Action<'_>>, (contract_syntax::Span, String)> {
    if !test.hosts.is_empty() && !test.hosts.iter().any(|host| host == "windows") {
        return Err((
            test.span,
            format!("requires a host from {}", test.hosts.join(", ")),
        ));
    }
    test.steps
        .iter()
        .map(|step| match step {
            Step::Tap {
                target,
                form: TapForm::Press,
                modifiers,
                ..
            } if modifiers.is_empty() => Ok(Action::Tap(target)),
            Step::ExpectText { target, value, .. } if !target.is_empty() => {
                Ok(Action::Text(target, value))
            }
            Step::ScreenshotRegion {
                target,
                rect,
                name,
                within,
                ..
            } => Ok(Action::Screenshot(target, *rect, name, *within)),
            _ => {
                if let Some(why) = step.host_refusal("windows") {
                    return Err((step.span(), why));
                }
                let why = format!(
                    "Windows tests do not support `{}`. Use plain `tap`, `expect text` or a screenshot comparison with a testId.",
                    step.kind()
                );
                Err((step.span(), why))
            }
        })
        .collect()
}

pub(super) fn run(
    publish: Publish,
    app: &Path,
    cases: &[Case<'_>],
    findings: &mut Vec<Diagnostic>,
) -> Vec<(TestResult, Vec<String>)> {
    let mut built = None;
    let mut rows: Vec<_> = cases
        .iter()
        .map(|_| (TestResult::default(), Vec::new()))
        .collect();
    for (case, (result, inputs)) in cases.iter().zip(&mut rows) {
        let test = case.test;
        let steps = match admit(test) {
            Ok(steps) => steps,
            Err(reason) => {
                result.unknown = Some(reason);
                continue;
            }
        };
        let published =
            built.get_or_insert_with(|| case.publish(app, "windows", findings, publish));
        let mut window = match published
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|(start, _)| start())
        {
            Ok(window) => window,
            Err(why) => {
                result.unknown = Some((test.span, why));
                continue;
            }
        };
        let mut screenshots = BTreeMap::new();
        for (step, action) in test.steps.iter().zip(steps) {
            if let Err(problem) = action.execute(&mut *window, inputs, &mut screenshots) {
                let independent = action.is_independent() && matches!(problem, Problem::Failed(_));
                problem.record(step.span(), result);
                if !independent {
                    break;
                }
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Window;

    impl WindowsTestHost for Window {
        fn tap(&mut self, _: &str) -> Result<(), Problem> {
            Err(Problem::Failed("missed".into()))
        }

        fn expect_text(&mut self, id: &str, _: &str) -> Result<(), Problem> {
            Err(Problem::Failed(id.into()))
        }

        fn screenshot(&mut self, _: &str, _: [u32; 4]) -> Result<Shot, Problem> {
            Err(Problem::Incomplete("no picture".into()))
        }
    }

    /// A meter at 150% whose bar ends at the left of the crop until a tap on `high`.
    struct Meter(u8);

    impl WindowsTestHost for Meter {
        fn tap(&mut self, id: &str) -> Result<(), Problem> {
            self.0 = if id == "high" { 90 } else { self.0 };
            Ok(())
        }

        fn expect_text(&mut self, _: &str, _: &str) -> Result<(), Problem> {
            Ok(())
        }

        fn screenshot(&mut self, _: &str, [.., w, h]: [u32; 4]) -> Result<Shot, Problem> {
            let [width, height] = [w, h].map(|n| n as usize * 3 / 2);
            let mut rgb = vec![204; width * height * 3];
            // The fourth row and column in the window's pixels.
            rgb[(3 * width + 3) * 3 + 2] = 204 - self.0;
            Ok(Shot { width, rgb })
        }
    }

    #[test]
    fn a_crop_is_compared_with_the_one_of_its_name() {
        let source = r#"test "same":
  remember screenshot "meter" at 144 12 size 32 24 as before
  tap "meter"
  expect screenshot "meter" at 144 12 size 32 24 matches before
test "moved":
  remember screenshot "meter" at 144 12 size 32 24 as before
  tap "high"
  expect screenshot "meter" at 144 12 size 32 24 matches before within 90
  expect screenshot "meter" at 144 12 size 32 24 matches before within 89
  expect screenshot "meter" at 144 12 size 32 24 matches before
"#;
        let file = contract_syntax::parse(source).unwrap();
        let root = Path::new(".");
        let cases: Vec<_> = file
            .tests
            .iter()
            .map(|test| Case { root, source, test })
            .collect();
        let rows = run(
            |_, _| Ok(Box::new(|| Ok(Box::new(Meter(0))))),
            root,
            &cases,
            &mut vec![],
        );
        assert!(rows.iter().all(|(result, _)| result.unknown.is_none()));
        assert!(rows[0].0.failures.is_empty());
        let failures = &rows[1].0.failures;
        assert_eq!(
            failures
                .iter()
                .map(|(_, why)| why.as_str())
                .collect::<Vec<_>>(),
            [
                r#"screenshot "meter" differs from "before" at crop pixel (2, 2) by more than 89"#,
                r#"screenshot "meter" differs from "before" at crop pixel (2, 2) by more than 0"#,
            ]
        );
    }

    #[test]
    fn admit_before_launch_and_continue_only_independent_checks() {
        let source = r#"test "excluded" on ios
  tap "title"
test "unsupported":
  tap "title"
  expect tree has "title"
test "checks" on windows
  expect text "one" == "1"
  expect text "two" == "2"
  tap "missing"
  expect text "three" == "3"
test "secret":
  expect stored secret "token" none
"#;
        let file = contract_syntax::parse(source).unwrap();
        let root = Path::new(".");
        let cases: Vec<_> = file
            .tests
            .iter()
            .map(|test| Case { root, source, test })
            .collect();
        let rows = run(
            |_, _| Ok(Box::new(|| Ok(Box::new(Window)))),
            root,
            &cases,
            &mut vec![],
        );
        assert!(rows[0].0.unknown.as_ref().unwrap().1.contains("ios"));
        assert!(rows[1]
            .0
            .unknown
            .as_ref()
            .unwrap()
            .1
            .contains("`ExpectTree`"));
        assert_eq!(
            rows[3].0.unknown.as_ref().unwrap().1,
            file.tests[3].steps[0].host_refusal("windows").unwrap()
        );
        assert_eq!(
            rows[2]
                .0
                .failures
                .iter()
                .map(|(_, why)| why.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "missed"]
        );
    }

    #[test]
    fn refusals_name_the_windows_build() {
        let source = "test \"check\":\n  tap \"title\"\n";
        let test = &contract_syntax::parse(source).unwrap().tests[0];
        let root = Path::new(".");
        let rows = run(
            |_, _| Err(Unpublished::Refused(vec![])),
            root,
            &[Case { root, source, test }],
            &mut vec![],
        );
        assert!(rows[0].0.unknown.as_ref().unwrap().1.contains("Windows"));
    }
}
