use super::*;
use crate::{plan::ConstantDerives, prepare_recorded, Prepared};

/// The first page handles two events on one element. A page of a document gets a heading only
/// after a press.
const GUIDE: &str = r##"type Doc = { slug: string, title: string, body: string }
fn allDocs() -> Doc[] = [ROWS].map(i => Doc(
  slug=`doc-${i}`,
  title=`Guide ${i}`,
  body=`Detailed technical reference guide ${i} covering multi-page static publication caching, CSS sheet replay, and transactional route splitting.`
))
routes nav
  home "/" render=build
  doc "/docs/:slug" render=build pages=allDocs().map(d => d.slug)
  notfound render=build
component App
  state q = ""
  state tab = "a"
  derive docs = allDocs()
  derive cur = top(nav)
  derive active = cur.name == "doc" ? first(docs.filter(d => d.slug == cur.params.slug)) : none
  action follow(u: string)
    nav = go(nav, u)
  action editQ(v: string)
    q = v
  action pick(t: string)
    tab = t
  view
    column navigationKey=`${cur.id}` navigate=follow padding=16 background-color="#ffffff"
      header padding=12 background-color="#f8fafc" backgroundMaterial=(tab == "a" ? "sidebar" : "regular")
        link href=path("home")
          text "Home"
        input type="text" value=q input=editQ aria-label="Search" padding=8
      if cur.name == "home"
        column gap=8 padding=12
          h1 "Portal Home"
          button press=pick("a") focus=pick("b")
            text "Both"
          for d in docs key=d.slug
            link href=path("doc", d.slug) padding=8
              text d.title
      elif cur.name == "doc":
        match active
          case some(d)
            column gap=8 padding=12
              head title=d.title description=d.body
              text d.title
              text d.body
              row role="tablist" gap=8
                button role="tab" press=pick("a") padding=8
                  text "A"
                button role="tab" press=pick("b") padding=8
                  :active
                    background-color=(tab == "a" ? "#112233" : "#445566")
                  text "B"
              text (tab == "a" ? d.title : d.body)
              if tab == "b"
                h2 "Details"
          case none
            text "Missing"
      else
        text "404"
"##;

fn guide(pages: usize) -> String {
    let rows: Vec<_> = (1..=pages).map(|n| n.to_string()).collect();
    GUIDE.replace("ROWS", &rows.join(", "))
}

#[test]
fn seeded_activation_cache_tx_split_constant_derives_matches_uncached() {
    let source = guide(6);
    let (_dir, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    let mut c_on = Census::default();
    let on = prepare_recorded(&request, &mut c_on).unwrap();

    let mut c_off = Census::default();
    std::rc::Rc::get_mut(&mut c_off.publication_work)
        .unwrap()
        .disable_activation_cache = true;
    let off = prepare_recorded(&request, &mut c_off).unwrap();

    assert_eq!(c_on.publication_work.row_label_scans.get(), 1);
    assert_eq!(c_off.publication_work.row_label_scans.get(), 1);
    let cache = c_on.activation_cache.as_ref().unwrap().lock();
    assert!(
        cache.hits >= 5,
        "6 concrete /docs/:slug pages with folded tx_constant_derives must hit ActivationCache (hits={}, misses={})",
        cache.hits,
        cache.misses
    );
    assert_eq!(
        on.files, off.files,
        "ActivationCache output must be 100% byte-identical to uncached build"
    );

    // Seeded mutation (W1): differing tx_constant_derives must produce distinct cache keys.
    let compiled = contract::compile(&source).unwrap();
    let mut p1 = Plan::new(&compiled);
    let mut p2 = Plan::new(&compiled);
    p1.facts.tx_constant_derives = ConstantDerives::new(BTreeMap::from([(0u32, "[1]".into())]));
    p2.facts.tx_constant_derives = ConstantDerives::new(BTreeMap::from([(0u32, "[2]".into())]));
    let (mut page, mut census) = (Page::default(), Census::default());
    assert_ne!(
        ActivationCache::key(&p1, &mut page, &mut census),
        ActivationCache::key(&p2, &mut page, &mut census),
        "different folded constant derives must never share an ActivationCache entry"
    );
}

const DESIGN: &str = "forma pins

axes
  density = compact | roomy

theme
  ink = #112233 scheme=fixed
    when density=roomy: #aabbcc
";

fn publish(source: &str, development: bool, threads: usize, cached: bool) -> (Prepared, Census) {
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    std::fs::write(request.app.join("app.forma"), DESIGN).unwrap();
    request.development = development;
    let mut census = Census::default();
    let work = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
    work.available_threads = Some(threads);
    work.disable_activation_cache = !cached;
    let prepared = prepare_recorded(&request, &mut census).unwrap();
    let used = census.publication_work.projection_threads.borrow().len();
    assert_eq!(used, if threads == 1 { 0 } else { threads });
    (prepared, census)
}

#[test]
fn route_workers_compute_each_script_once() {
    let source = guide(30);
    let counts = [1, 4].map(|threads| {
        let (uncached, _) = publish(&source, false, threads, false);
        for n in 1..=30 {
            let page = &uncached.files[&format!("docs/doc-{n}/index.html")];
            let page = String::from_utf8_lossy(page);
            for rule in ["[data-exact-layout=h]){margin-block:0}", ":active{"] {
                assert!(page.contains(rule), "page {n} has no {rule}");
            }
        }
        let (prepared, census) = publish(&source, false, threads, true);
        assert_eq!(prepared.files, uncached.files, "{threads} threads");
        let cache = census.activation_cache.as_ref().unwrap().lock();
        (cache.hits, cache.misses)
    });
    assert_eq!(counts[0], counts[1]);
    assert!(counts[0].0 >= 29, "{counts:?}");
}

/// Two pages of one component. Each has a part of its own after the shared ones.
fn two_pages(shared: &str, home: &str, other: &str) -> String {
    let lines = |text: &str, indent: &str| {
        let lines = text.lines().map(|line| format!("{indent}{line}\n"));
        lines.collect::<String>()
    };
    let (shared, home, other) = (
        lines(shared, "      "),
        lines(home, "          "),
        lines(other, "          "),
    );
    format!(
        r##"routes nav
  home "/" render=build
    other "/other" render=build
  notfound render=build
component App
  state on = false
  state height = 320
  action flip
    on = !on
  action open
    nav = push(nav, "/other")
  action snap(next: number, velocity: number)
    height = next + velocity * 0
  view
    main navigationKey=`${{top(nav).id}}`
{shared}      for visit in stack(nav) key=visit.id
        if visit.name == "home"
          column navigationKey=`${{visit.id}}` position="absolute" inset=0
            button "Open" press=open
{home}        if visit.name == "other"
          column navigationKey=`${{visit.id}}` position="absolute" inset=0
            text "Other"
{other}"##
    )
}

#[test]
fn a_page_with_a_shared_script_keeps_its_own_rules() {
    let shadow = |pressed: &str| {
        format!(
            r##"  button "Lift" press=flip box-shadow=(on ? "0px 2px 4px {pressed}" : "0px 2px 4px #aaaaaa")"##
        )
    };
    let samples = [
        (
            "covering",
            include_str!("../tests/route-loading/stack-routes/app.contract").to_owned(),
            "about",
            "visibility:hidden",
        ),
        (
            "height drag",
            two_pages(
                r#"column id="sheet" height=height width=260 box-sizing="border-box"
  column heightDragFor="sheet" heightrelease=snap height=40"#,
                "",
                "",
            ),
            "other",
            "[data-exact-height-handle]",
        ),
        (
            "ink order",
            two_pages(
                r#"column color="ink"
  button "Pin" press=flip
  column -exact-mode=(on ? "density=roomy" : "density=compact")
    text "Pinned""#,
                "",
                "",
            ),
            "other",
            "data-exact-layers",
        ),
        (
            "shadow",
            two_pages(
                "",
                &shadow("#555555"),
                &shadow("light-dark(#555555, #dddddd)"),
            ),
            "other",
            "color-scheme:light dark",
        ),
        (
            "scheme",
            two_pages(
                r##"button "Tint" press=flip color=(on ? "light-dark(#111111, #eeeeee)" : "#222222")"##,
                "",
                "",
            ),
            "other",
            "color-scheme:light dark",
        ),
    ];
    for (name, source, page, rule) in samples {
        for development in [true, false] {
            let (uncached, _) = publish(&source, development, 1, false);
            let (prepared, _) = publish(&source, development, 1, true);
            let html = &uncached.files[&format!("{page}/index.html")];
            let html = String::from_utf8_lossy(html);
            assert!(html.contains(rule), "{name}: {rule}");
            assert_eq!(prepared.files, uncached.files, "{name}, {development}");
        }
    }
}

#[test]
fn development_pages_share_a_script() {
    let source = guide(6);
    let (uncached, _) = publish(&source, true, 1, false);
    let (prepared, census) = publish(&source, true, 1, true);
    assert_eq!(prepared.files, uncached.files);
    let cache = census.activation_cache.as_ref().unwrap().lock();
    assert!(cache.hits >= 5, "{} hits", cache.hits);
}

/// A worker whose script fails, or that panics, lets a waiting worker compute it.
#[test]
fn a_failed_script_wakes_the_waiting_workers() {
    let compiled = contract::compile(&guide(1)).unwrap();
    let plan = Plan::new(&compiled);
    let key = ActivationCache::key(&plan, &mut Page::default(), &mut Census::default());
    for panics in [false, true] {
        let cache = Arc::new(SharedActivationCache::default());
        let claim = cache.output(key.clone()).err().unwrap();
        let (done, waited) = std::sync::mpsc::channel();
        let (shared, wanted) = (cache.clone(), key.clone());
        std::thread::spawn(move || {
            let claimed = shared.output(wanted).is_err();
            done.send(claimed).unwrap();
        });
        let limit = std::time::Duration::from_secs(20);
        let start = std::time::Instant::now();
        while cache.lock().waiting == 0 {
            assert!(start.elapsed() < limit, "the second worker never waited");
            std::thread::yield_now();
        }
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _claim = claim;
            assert!(!panics, "the script fails");
        }));
        assert_eq!(failed.is_err(), panics);
        assert_eq!(waited.recv_timeout(limit), Ok(true), "panics: {panics}");
    }
}
