#!/usr/bin/env bun
// The app CLI's help (LLP 1116 D4): one text per verb of the `exact.mjs` that
// `exact new` writes (game/new.mjs `commandsFor`), with every flag the verb's
// script takes, the ports it opens, whether it stays in the foreground, and an
// example. The generated file forwards `--help`, `-h`, `help` and no verb here,
// so `exact.mjs update` never carries help text. The scripts a verb runs call
// `guardFlags` first: `--help`/`-h` prints the verb's help and exits 0, and a
// flag the script does not take is refused, naming the ones it does, before
// anything builds or starts. Builders replay these texts in context: keep each
// short, and never name a flag its script does not parse (help.test.mjs checks).
// A verb with `more` (LLP 1116.003 D5) shows what a first build needs; `--help all`
// adds its other flags and `bodyAll`'s lines (the ports, the rarer forms).
//
//   bun scripts/help.mjs [<verb>] [all]      a verb's help (all: every flag and the ports), or the index
import { writeSync } from 'node:fs';

/** A flag's spec is its name, then its argument if it takes one (`--port <n>`); one row may hold
 * several, joined by " · ". */
const specs = (row) => row.split(' · ');
const name = (spec) => spec.split(' ')[0];
const takesValue = (spec) => spec.includes(' ');
/** Whether the argument after a flag that takes a value is none: absent, or another flag (`--archive --unsigned`).
 * A negative number is a value. */
export const missingValue = (arg) => arg === undefined || /^-[^\d.]/.test(arg);

// The drive flags `scripts/agent-launch.mjs` `parseFlags` takes, shared by `agent` and `test`
// (`runTests` reads all but those `test` lists as internal). A default said as exact.mjs's is the app
// launcher's (app-cli.mjs): scripts/agent.mjs run alone paints the bars and keeps the device's pixels,
// which the repository's smokes and pixel fixtures are written against.
const DRIVE = [
  ['--port <n>', 'web: the page’s port (or EXACT_PORT); backend origins remain those app.ts grants'],
  ['--backend <url>', "select the backend for this build: app.ts needs one top-level const origin, a literal or import.meta.env.NAME ?? '<literal>', used in net.fetch ${origin}"],
  ['--storage <name>', 'a scratch store, kept on native hosts; Chrome\'s starts empty'],
  ['--keep-storage · --reset-storage', 'reopen a named store (Chrome, or a compare) · empty a named store first, on any host'],
  ['--size <w>x<h>', 'viewport; Linux: unrotated panel; 90/270 swap layout'],
  ['--scale <n>', 'screenshots at n pixels per point (exact.mjs agent on ios, macos: 1; an iPhone\'s own: 3)'],
  ['--chrome platform|agent', 'UIKit\'s bars (exact.mjs on iOS); agent paints the header'],
  ['--attach [pid] · --stdin · --live · --display <name|index> · --timing platform · --bind <extension>', 'macOS, the iOS simulator and a web dev loop\'s tab: read the development app a person has open, after its Enable Agent Attach (Develop menu; iOS developer menu; ⌥⇧A in the tab, whose code goes on stdin) and their Allow; on Apple, tap, type and call after their Allow Agent Input · read operations from stdin, one per line, over one live connection · wall clock on macOS, iOS and Android reader · the Mac display a drive\'s window opens on (NSScreen name or index; a live one stays in front there, never activated) · Apple native transitions · use a module implementation'],
  ['--touch platform', 'iOS simulator or paired iPhone: send taps and drags through XCTest'],
  ['--epoch <ISO|ms|now> · --login [hidden]', 'the date at the clock\'s zero (default 2026-01-01) · a launch the login item made, hidden: with no window'],
  ['--locale <tag> · --format-locale <tag> · --time-zone <zone> · --seed <n>', 'default en-US, the locale (the Region\'s format, exactTime().formatLocale), UTC, 1'],
  ['--fail-fetch <prefix> · --permission <name>=<state> · --notification <entry> · --wake <entry> · --call \'<tool> <json>\'', 'each fetch whose URL starts with it fails, from the first data load · a module\'s permission at the start (geolocation=granted) · a relaunch handed a listed entry, as state.notifications printed it · a cold wake for a registration, as state.backgroundSync printed it · a cold call of a tool, as a system\'s call that started the app'],
  ['--process <target>=<file>|script:<file.json>|real · --login-env NAME=value · --home <dir>', 'macOS, Linux: what a child process is (none runs unnamed; `all=real` runs every one), the login shell\'s variables, home:/ for the data code (LLP 1133.007 §7)'],
  ['--url <url> · --browser chrome|firefox|webkit', 'web: drive a page already served (the dev loop\'s) instead of building · web (default chrome; bunx playwright@1.65.1 install firefox webkit)'],
  ['--sim <udid|name> · --variant <name>', 'iOS: which simulator (default: booted) · which app variant'],
  ['--device · --phone <udid|name> · --reader · --headless', 'a connected iPhone (built with ios --device), and which · Android: the APK (an `exact new` app\'s default) · the Linux host under adb shell'],
  ['--plan <file>', 'a compiled plan (contract build -o) in place of the app\'s'],
  ['--world <file> · --open <file>', 'a game: a saved world to load · macOS: a document on its command line'],
  ['--family <name> · --mode fullColor|accented|vibrant · --scheme light|dark · --props <json> · --configuration <json> · --placement <name> · --state <json>', 'gallery: widget variant/props/configuration choices or activity placement/state; --size large|xxxl is widget text size'],
  ['--json', 'one compact JSON object per op reply, one per line (default: short text)'],
];
const TEST_IGNORES = ['--attach [pid]', '--stdin', '--live', '--display <name|index>', '--bind <extension>', '--timing <v>', '--world <file>', '--open <file>', '--json', '--family <name>', '--mode <name>', '--scheme <name>', '--props <json>', '--configuration <json>', '--placement <name>', '--state <json>'];
// The drive flags a first build reaches for; `--help all` shows the rest.
const DRIVE_FIRST = ['--storage', '--size', '--chrome', '--epoch', '--sim', '--json'];
const naming = (names, keep) => ([row]) => specs(row).some((spec) => names.includes(name(spec))) === keep;
const DRIVE_INTERNAL = ['--app <name>', '--session <label>', '--pid <pid>', '--out <file>'];
const NATIVE_PORTS = 'iOS simulator: a Unix socket; --device: a free TCP port; macOS, Linux, Android: stdio.';

// host/apple/build.mjs's flags, which `ios` and `mac` both run: each documents its own, and takes the rest.
const APPLE = ['--painted-benchmark', '--watchos', '--watch-sim <udid>', '--ios', '--tvos', '--device', '--run', '--no-install', '--prebuild', '--release', '--host', '--embed', '--bundle', '--distribution', '--appstore', '--ad-hoc', '--sandbox', '--unsigned', '--development', '--extensions <kinds>', '--test', '--only <Class,…>',
  '--archive <out.ipa>', '--sim <udid|name>', '--phone <udid|name>', '--url <url>', '--optimize <speed|size|balanced>', '--link <plan>', '--widget-gallery', '--no-live', '--rebuild', '--logs', '--pick'];
const appleRest = (documented) => APPLE.filter((spec) => !documented.some(([row]) => specs(row).some((d) => name(d) === name(spec))));
const OPTIMIZE = ['--optimize speed|size|balanced', 'production Rust and ExactKit; default balanced on iOS/tvOS, size for embeds, speed on Mac; a game keeps speed and refuses size and balanced; app.json host.ios|macos.optimize overrides the default'];
const PREBUILD = ['--prebuild', 'start the build apart from this shell and return; its log: .exact/<ios|macos>-build.log'];
/** A build verb's `--json` (`reportBuilt`), with what else its object names and the flags it refuses. */
const jsonBuilt = (more = '', refuses = '') => ['--json', `one JSON object on stdout, its last line: the artifact's path, target, trust${more} (a failure: code, error); the build's own output on stderr${refuses}`];
const RELEASE = ['--release', 'the build that ships, as EXACT_UPDATE_TRUST=production: it ignores EXACT_AGENT and EXACT_MODULES, so drive the development build; a first is minutes: --prebuild --release early, then --release waits for it and takes seconds; an iOS agent drive installs over it, saying how to put it back'];

export const HELP = {
  backend: {
    line: 'run the Snapback backend',
    usage: 'bun exact.mjs backend [dev|serve <release>] [flags]',
    flags: [],
    body: 'Runs the backend package installed above the app, on app.ts’s loopback origin. Use snapback --port <n> to move it.',
    example: 'bun exact.mjs backend',
  },
  snapback: {
    line: 'wire Snapback',
    usage: 'bun exact.mjs snapback [--port <n>] [--rebuild]',
    flags: [['--port <n>', 'select a local backend origin for the bake without source edits'],
      ['--online', 'use the server without a local device'],
      ['--artifact-only', 'with --rebuild: repair the device without changing wiring'],
      ['--rebuild', 'rebuild a missing or stale device after updating Snapback4']],
    body: 'Mounts the driver and generated operations, builds assets/snapback4.wasm, and names the server to start.',
    example: 'bun exact.mjs snapback --port 4410',
  },
  status: {line:'the game\'s web and prove runs: phase and elapsed time', usage:'bun exact.mjs status', flags:[], body:'Lists the game\'s web and prove invocations with their phase, elapsed time, previous duration and exit status.', example:'bun exact.mjs status'},
  dev: {
    line: 'dev server with live reload and platform keys',
    usage: 'bun exact.mjs dev [--ios|--mac|--android|--open] [--sim <udid|name>] [--port <n>] [--lan] [--no-interactive]',
    get flags() { return HELP.web.flags; },
    get more() { return HELP.web.more; },
    get internal() { return HELP.web.internal; },
    body: `Runs the development loop in the foreground until q or ^C, printing its URL and single-key
platform shortcuts (i iOS, I pick sim, m macOS, a Android, w web, r reload, l logs, q quit).
Pass --ios, --mac, --android or --open to launch a platform as soon as the server listens.`,
    get bodyAll() { return HELP.web.bodyAll; },
    example: 'bun exact.mjs dev --ios            # start dev loop and open in iOS Simulator',
  },
  web: {
    line: 'serve the app and reload on save (foreground)',
    usage: 'bun exact.mjs web [--port <n>] [--lan] [--allow-host <name>]… [--wasm]',
    common: ['web [--port <n>]    for a person watching: its URL, rebuilt on save'],
    flags: [
      ['--port <n>', 'listen on <n>, refused if taken (default 8765, else the first free port to 8864)'],
      ['--ready', 'wait for the current game web invocation to serve its current build; start web separately'],
      ['--timeout <s>', 'limit the --ready wait (default 600 seconds)'],
      ['--lan', 'bind every interface, so a phone on this network opens the printed LAN URL'],
    ],
    more: [
      ['--ios · --mac · --android · --open · --sim <udid|name> · --no-interactive', 'launch a platform once listening (iOS, macOS and Android follow it for live reload); --sim picks the simulator; --no-interactive disables TTY keys'],
      ['--allow-host <name>', 'also answer to this host name (a tunnel\'s); repeatable'],
      ['--remote <host:port>', 'with a design: a TLS-only listener for paired remote clients (a certificate made for this run; its fingerprint printed)'],
      ['--trust-tunnel <port>', 'with a design: a loopback port for a tunnel you run; only paired tokens work through it'],
      ['--allow-plugin-origin', 'with a design: a sandboxed page (a Figma plugin) may call the wire with a paired token, here and through the tunnel'],
      ['--relay <host[:port]> · --relay-account <label> · --relay-cert <file> · --relay-key <file> · --relay-name <tool> · --relay-dns-hook <command> · --relay-acme <url> · --require-caa', 'with a design: dial out to a hosted relay that hands clients down unopened; its names\' certificate got by ACME (or yours, --relay-cert/--relay-key); --relay-name <tool> <canvas>, names of your own, their ACME record put up by your --relay-dns-hook, run in its own process group and stopped with it on a timeout or close (a command that leaves the group, by setsid, is yours to stop) (--require-caa: refuse until your CAA records pin it)'],
      ['--wasm', 'the resident wasm loop (a game\'s always): a plan restarts in place, state carried'],
      ['--pair-ttl <duration>', 'a paired design client\'s token lifetime (90m, 12h, 2d; default 12h)'],
    ],
    internal: ['--app <name>', '--serve-as <port>'],
    body: `Runs     in the foreground until ^C, printing its URL. The dev loop is for a person watching
         the app change: verify, test and agent build and serve their own copy, so checking
         the app needs no dev server.`,
    bodyAll: `Ports    one HTTP port on 127.0.0.1 (--lan: every interface), printed with the URL. A native
         client opening <url>__dev/open starts the producers on a second, loopback-only port.
         The server stops with its process however it ends.
Frames   To embed the app in a local canvas at http://127.0.0.1:7420, start the loop with
         EXACT_TOOL_PORT=7420 bun exact.mjs web. This selects the canvas as the loop's
         framing origin alongside the app's own origin. The default canvas port is 7740.`,
    example: 'bun exact.mjs web --port 9000      # then open http://127.0.0.1:9000/',
  },
  'web-build': {
    line: 'build the web app once',
    usage: 'bun exact.mjs web-build [--out <dir>] [--render rust|js|none] [--sizes] [--json]',
    flags: [
      ['--out <dir>', 'a release build there (inside the app: dist), as deploy publishes, and how a static host serves it'],
      ['--sizes', 'show the JS launch script’s minified bytes by source module, its gzip size, and Contract bytecode by component'],
      ['--render rust|js|none', 'pre-rendered pages: rust (the app\'s <app>-render entry; the default where it has one), js (Bun; the default otherwise), none'],
      jsonBuilt(),
    ],
    internal: ['--js', '--wasm', '--bake', '--check'],
    body: `Builds the JS target (a game: wasm) into the app's target/web-dist; about a second when
nothing changed. A capability the JS runtime lacks fails the build, named. Beside the pages
are shell.html and routes.json, the route table a static host serves them by (serve).
Ports    none. Runs to completion: exit 0 when it built. test web and agent web run it first.`,
    example: 'bun exact.mjs web-build --out dist && bun exact.mjs serve dist',
  },
  serve: {
    line: 'serve a built site, as a static host would (npm start)',
    usage: 'bun exact.mjs serve [<dir>] [--port <n>] [--lan]',
    flags: [
      ['--port <n>', 'listen on <n> (default: PORT from the environment, else 8765)'],
      ['--lan', 'bind every interface, so another device on this network opens it'],
      ['--origin <dir>', 'a directory deploy published to, in place of a build'],
    ],
    internal: ['--loopback'],
    body: `Serves <dir> (default target/web-dist, web-build's) and prints its URL. For a request: the
file at its path; else, for a browser's navigation to a path a route in routes.json matches,
shell.html with 200, or for a render=request or cached route its page rendered under Bun
(curl's request too); else 404.html with 404. A static host serves the directory so, with
those routes' shell. A request preferring text/markdown (its Accept header) for a page whose
.md file is beside it gets that file, with Vary: Accept; for a path nothing answers, 404.md
with 404 where the build has one. Beside the app's sources, a page asked for after a source changed
builds the site again first (no restart); a build that fails is the answer, with its errors.
Ports    one HTTP port, on 127.0.0.1 (--lan: every interface). Runs in the foreground until ^C.`,
    example: 'bun exact.mjs serve dist --port 3000',
  },
  test: {
    line: 'run *.test.contract (or the files named) on a host app.json ships',
    usage: 'bun exact.mjs test [web|ios|macos|linux|windows|android] [<file.test.contract>|<glob>]… [flags]',
    common: ['test [web|ios] [<file>…] [--size <w>x<h>] [--sim <name>]'],
    flags: DRIVE.filter(naming(['--size', '--sim'], true)),
    more: [
      ['--test <file> · --only <pattern>', 'a test file, as a bare path or glob is · run only tests whose name contains this substring'],
      ['--storage <name>', 'the base of each test\'s own store name (default test)'],
      ...DRIVE.filter(naming(['--storage', '--size', '--sim', ...TEST_IGNORES.map(name)], false)),
    ],
    internal: [...TEST_IGNORES, ...DRIVE_INTERNAL],
    body: `Compiles first, a compile error said as contract build says it, so no contract build before
it: web builds the app (web-build); ios, macos and windows build when the build is missing or
older than its sources, saying so on stderr; windows drives at app.json's window size. Each test launches the app fresh with its own
store, after its first data has landed; its leading lines (size, epoch, fail fetch …) override flags. Exit 1 when a test fails.
Host     unnamed: one app.json ships, chosen as verify's (verify --help) and macos or linux too; none here: refused, saying why.
Server   restarts empty per test (DB=.exact/test/p<port>/db.sqlite; database:false too); an ancestor's stays shared; else refuses a live server or ignored DB.
Runs     to completion; nothing is left running; a test past 30 s says its line every 30 s.
Backend  start snapback4 dev on app.ts’s selected origin’s port first; checked before launch.
         A server this run did not start stays shared. EXACT_PORT is the page’s.
Lines    tap, type, expect text|tree|state|disabled|refusal, clock data|settle|+<ms>|until state …, reload, back, fail|pass
         fetch, answer fetch "<prefix>" with <status> [json], request: docs/recipes/tests.md;
         all: docs/contract-grammar.md "Authored tests".`,
    bodyAll: `A phone's build is ios --device's; on macOS with multiple Apple teams, set EXACT_IDENTITY=- or DEVELOPMENT_TEAM=<team-id>. macOS and iOS simulator tests reuse the startup build check on reload. The next run checks edits.
Ports    --port <n> or EXACT_PORT chooses the page’s port; otherwise web: headless Chrome over a pipe; the page on 127.0.0.1, each test at a
         port fixed by its own store's name (20000-47999).
         ${NATIVE_PORTS}`,
    example: 'bun exact.mjs test ios tests/*.test.contract --size 390x844',
  },
  agent: {
    line: 'drive an app: tree, tap, type, state, screenshot, clock …',
    usage: 'bun exact.mjs agent [web|ios|macos|linux|windows|android] [flags] <op> [<op> …]',
    common: ['agent [web|ios] [--storage <name>] [--size <w>x<h>] [--sim <name>] <op> …',
      '  each op one quoted argument: "tap <target>" "type <target> <text>" "clock data|settle|+<ms>" "state [<name>]" tree "check [both]" "screenshot <png>" "resize <w>x<h>" "prefer <feature> <value>" back'],
    flags: DRIVE.filter(naming(DRIVE_FIRST, true)),
    more: DRIVE.filter(naming(DRIVE_FIRST, false)),
    internal: ['--test <file>', '--only <pattern>', ...DRIVE_INTERNAL],
    body: `Gallery: ios|macos widget|activity <entry> tree|state|screenshot|clock
  tree [<target>|--ax] · logs · layout|perf [<target>] · resize <w>x<h> · rotate <orientation> (iOS simulator) · close · back
  state [<name>] [--full]  a state, resource or field, dotted: groceries.0.done; >8 KB: sizes
  tap <target> [contextmenu|hover|drag <dx> <dy>|down|…] · tap up (testId, exact text or label)
  type <target> <text>|key <Name>  (a select, date or checkbox: its value)
  clock data|settle|held|+<ms> [real]  replies · transitions · push
  check [dark|both] · screenshot <png> [over <ms> every <ms>] [window]  window: bars · --device captures display
  Android reader drives refuse film and play layers only under --live. Record a live or normal run with adb shell screenrecord.
  screenshot <png> compare <ref> · prefer <feature> <value> · fail|pass fetch <prefix>`,
    bodyAll: `session <label> sends the later ops to the window that label names: main, a link's target or window-<n> (macOS; iOS and the sample hosts route by label too). On an iOS simulator, rotate takes portrait, portraitUpsideDown, landscapeLeft or landscapeRight. Unnamed, the host is one app.json ships, as test's. Builds if stale, launches, runs each quoted op and closes. A game's world: post [<surface>] <text> is a message its next tick reads (type <surface> message <text>). No --storage, no storage; --reset-storage empties a native store, --keep-storage keeps a web or compare's. A deep link is typed on the navigate= root: "type <root> euxy://p/1" (macOS, iOS: through protocol_handlers, no alert). Held contact: "tap <t> down [at <x> <y>]" "tap hold <ms>" "tap move [by] <x> <y> [over <ms>]" "tap up"; a drag from a point is "tap <t> drag <dx> <dy> from <x> <y>". A drag takes [hold ms during "read"] [then dx dy …], one finger throughout, as a test's does; under the agent's clock it moves the clock by its press, over and hold. Dragging into the keyboard needs --touch platform and the keyboard open. clock held [<target>…] [<n>s] waits for a held reply with the clock frozen, then runs clock data (default bound: 20 s). clock until state <path> == <JSON literal> within <ms> waits, the clock frozen, until state reads it (a stream's state after its first message); a miss names the last value. state media (Apple): each video's player (renderer, paused, currentTime, muted, volume); under the agent a video takes no audio session, and on iOS AVKit's own controls answer only --touch platform.
Ports    web: --port/EXACT_PORT, else a named store’s port (20000-47999), else free. ${NATIVE_PORTS}`,
    example: 'bun exact.mjs agent web --storage s1 tree "tap add" "screenshot .exact/a.png"',
  },
  verify: {
    line: 'build if stale, run *.test.contract, check each screen it reaches light and dark, relaunch once',
    usage: 'bun exact.mjs verify [web|ios|windows|android] [<file.test.contract>|<glob>]… [--sim <udid|name>] [--duo <udid|name>|none] [--shots <dir>] [--rescroll] [--strict] [--json]',
    common: ['verify [ios] [--shots <dir>] [--sim <name>]    done when it says "verify: clean"'],
    flags: [
      DRIVE.find(([flag]) => flag === '--backend <url>'),
      ['--sim <udid|name> · --duo <udid|name>|none · --variant <name>', 'iOS: which simulator (else EXACT_SIM, a booted iPhone, or the newest Pro) · which iPhone Duo (else EXACT_DUO, .exact/duo, the Phone leg\'s Duo, the sole booted Duo or sole booted with the app installed, or the sole available Duo on iOS 27.1+; never guesses among several; none skips) · which app.json variant (or EXACT_VARIANT)'],
      ['--shots <dir>', 'also copy every screenshot it captured there, named as in .exact/verify/ (a test\'s own `screenshot` steps too)'],
      ['--rescroll · --strict · --json', 'ios: measure scrolling again though nothing it depends on changed · exit 1 on any counted problem (for CI) · the report as one JSON object (ios: `scrolling`, each finding\'s metric, value, UIKit\'s and remedy)'],
    ],
    internal: ['--app <name>'],
    body: `Host     unnamed: one app.json ships (host, deploy.store, deploy.binaries): web when they name it or nothing, else the
         first of ios, windows and android that drives here; with none of those, the semantics check alone, saying why.
web launches at 390x844 and 1280x900, ios at the simulator's own size with UIKit's bars (an edit to only
app.contract or app.ts runs its new plan, no native rebuild), each on a fresh scratch store, and runs check
light and dark on the screen it opens to. The tests are app.test.contract's, then each other *.test.contract's
beside it, as test runs them (named files run partial, unrecorded). Each test's last screen is checked the same way in the test's own session (web: at
both widths; ios runs them with UIKit's bars). A real-time relaunch checks what a passing test stored.
One report: the build if it built, compiler warnings (as contract build prints them), the tests, check's findings (each
once, naming the screens it was on), tree --ax's (each screen's accessibility tree, read once), the relaunch, then
"verify: clean" or "verify: N problems". A clean verify is done. One screenshot of each screen goes to .exact/verify/ (the first screen's per width and scheme, each
test's named by the test, the relaunch's): look at them when the features work.
Large    each of those screens again at the largest text size (ios: the simulator's, put back
         after; web: a 53 px root, iOS's body there, at 390x844, and the tests run again there
         to read up to 12 screens they pass through). Reports spills past an edge, squeezing and
         overlap, with remedies that give text room. The web comparison leaves out content iOS
         projects into its navigation bar and its tab bar. A smaller or fixed font is the tell, as is a line-clamp
         in a list's row or hyphens="auto" on several words (a UILabel hyphenates only a word longer
         than its line; grouped list rows hyphenate as cells do). Counted ("3 at the largest text size"), never failing.
Duo      ios: by default runs the tests again on an unambiguous existing iPhone Duo simulator (iOS 27.1+): boots it headless by default if shut down, installs the development build on it and runs with scratch app data, folds and turns it through its poses and keyboard check, restores its keyboard setting and flat pose, shuts it down if this run booted it, and leaves .exact/simulator unchanged. Skips with a note when none or several match; --duo <udid|name> remembers in .exact/duo; --duo none (or EXACT_DUO=none) skips.
Native   windows: headless at app.json's window size, then the desktop's window (windows-window.png); android: the APK, light and dark. Neither checks, reads the accessibility tree or the largest text, or scrolls yet.
Scroll   ios: ~15 s of real touches on a long first-screen list, once per build (host/apple/feel): "like UIKit", or
         a counted finding per metric the app can fix; Exact's own one uncounted line; load > cores: physics only.
Runs     to completion: exit 1 when the build, a test, a launch or the relaunch fails; the findings (check's, tree --ax's, the
         relaunch's, the largest text size's, scrolling's) and the compiler's warnings are counted, never fail it but under --strict. A
         screen no test ends on is not checked: end a test there. Its first line says about how long it takes (its last run's time): wait that once.
Server   an app's own: restarts empty per test, database:false too; relaunch replays the chosen test first.
         DB=.exact/verify/p<port>/db.sqlite is removed after. Remote servers stay shared; an ancestor's is shared by test and agent --test.
         A dev server already answering is refused, as is an entry that does not read DB unless server.database is false.
Ports    none to choose: test's and agent's (headless Chrome over a pipe; a simulator's socket).`,
    example: 'bun exact.mjs verify            # bun exact.mjs verify ios once at the end, for an iPhone app',
  },
  ios: {
    line: 'build for an iOS simulator; macOS installs it (--run launches)',
    usage: 'bun exact.mjs ios [--run|--prebuild|--no-install] [--json] [--release] [--sim <udid|name>] [--device [--phone <udid|name>]] [--url <url>] [--optimize speed|size|balanced]',
    common: ['ios [--run] [--sim <name>]    build for a simulator; --run launches it'],
    flags: [
      ['--run · --logs', 'also launch it (in Simulator.app, or on the phone); --logs streams simulator app logs in the foreground until ^C'],
      ['--no-install', 'build and sign the simulator .app, and install it on no simulator; the default on Linux/WSL'],
      jsonBuilt(', signing (an identity\'s SHA-1, or ad-hoc), installed ({name, udid}, unless --no-install, --unsigned or --archive)', '; not with --run, --prebuild or --test'),
      PREBUILD,
      RELEASE,
      ['--sim <udid|name> · --pick', 'which simulator (exact or substring; else EXACT_SIM, a booted iPhone, or the newest Pro) · interactively pick a simulator on a TTY'],
      ['--device', 'an iPhone, signed with an installed development profile and identity; DEVELOPMENT_TEAM restricts their team; EXACT_PROFILE/EXACT_IDENTITY override'],
      ['--phone <udid|name>', 'which phone, with --device'],
      ['--archive <out.ipa>', 'with --device: an .ipa to distribute (EXACT_IDENTITY, EXACT_PROFILE), no phone; production trust, so with an update store EXACT_UPDATE_RECEIPT or EXACT_UPDATE_GENESIS=1'],
      ['--unsigned', 'with --device: ad-hoc signed .app, no phone, profile, identity or install; no --run; --archive writes an .ipa for re-signing'],
      ['--development', 'with --archive --unsigned: the development build --run installs, as an .ipa (development trust, host-dev; no update store receipt)'],
      ['--extensions <kinds> · --widget-gallery', 'which app extensions to package (all, none, or a list of widgets,activities,controls,intents,alarms,notifications,watch,share) · build with the development widget gallery (for `agent ios widget`)'],
      ['--tvos', 'an Apple TV simulator instead (with --device, an Apple TV)'],
      ['--url <url> · --no-live · --rebuild', 'connect to that dev server for live reload (else auto-connects a running dev loop on --run) · launch standalone without attaching to a running dev loop · force a full native rebuild instead of fast reuse'],
      OPTIMIZE,
    ],
    get internal() { return appleRest(this.flags); },
    body: `Linux/WSL builds an ARM64 simulator bundle without installing it. Use macOS to run the
simulator. The first build takes minutes, later ones a minute or two. Of several booted simulators it
takes the one the app is installed on, else prompts on a TTY (or refuses non-interactively: --sim or EXACT_SIM).
With --run, a fresh or Contract/TS-only edit reuses the existing simulator build in about a second (--rebuild forces a full build).
Ports    none. Runs to completion (--run too, unless --logs streams until ^C); --prebuild returns at once.`,
    example: 'bun exact.mjs ios --run',
  },
  share: {
    line: 'build for iPhone and print an AppDrop link that installs it',
    usage: 'bun exact.mjs share [--new-link | --force] [--json]',
    flags: [
      ['--new-link', 'a new link for this branch, when the last share was from another branch'],
      ['--force', 'publish over the other branch\'s link instead'],
      ['--json', 'one JSON object on stdout: url, revision, branch, action (or code and error)'],
    ],
    internal: ['--app <name>', '--login <number>'],
    body: `Run it when the app is ready for a person to try on their phone, and send them the link
(stdout's last line). They open it on their iPhone, and AppDrop installs the app with their
own Apple ID. The first share makes the link; later ones publish a new version to it, and
an installed copy offers the update. Each build is app.json's version, and the next build
number past its buildNumber and the link's last build, which the share writes back to
app.json to commit; AppDrop shows both. With the app's and exact2's trees clean and unchanged
since the last share but for that build number, committed or not, and the same version, it
rebuilds nothing and prints the same link. A share from another git
branch than the last stops with code link_branch_mismatch: pass --new-link or --force.
The link is kept in .exact/appdrop.json; the iPhone build takes minutes the first time.
Ports    none. Runs to completion.`,
    example: 'bun exact.mjs share',
  },
  deploy: {
    line: 'classify a release; --yes publishes',
    usage: 'bun exact.mjs deploy [--yes] [--origin <dir|url>] [--channel <name>] [--platform <p>] [--dirty] [--json]',
    flags: [
      ['--yes', 'publish the classified release; without it, print the table only'],
      ['--origin <dir|url>', 'the update origin, else app.json deploy.channels.<channel>'],
      ['--channel <name>', 'the channel, else app.json deploy.channel'],
      ['--platform <p>', 'web, ios, macos, linux or android; repeat to select several'],
      ['--only bundle|origin', 'only signed bundles, or only the web root'],
      ['--dirty', 'capture uncommitted source too, marked dirty in the table'],
      ['--json', 'the table as JSON'],
    ],
    more: [
      ['--snapshot <sha>', 'require this complete source snapshot, as printed by the dry run'],
      ['--release <id>', 'the release name; defaults to a timestamp and snapshot digest'],
      ['--keys <dir>', 'signing keys; else EXACT_SIGNING_KEY_DIR or ~/.config/exact/keys'],
      ['--variant <name>', "select app.json variants.<name> (or EXACT_VARIANT)"],
    ],
    body: `Captures the app and Exact source, builds and classifies what each installed binary can take.
A native stream needs its production build receipt and the manifest's signing key.
Generate a key with bun <exact2>/scripts/deploy.mjs keygen <id>.
To publish a working-tree edit to installed release binaries, use bun exact.mjs push.
Ports    none. Runs to completion.`,
    example: 'bun exact.mjs deploy --origin ./origin',
  },
  push: {
    line: 'publish an edit to installed release apps',
    usage: 'bun exact.mjs push [--watch] [--origin <dir|url>] [--channel <name>]',
    flags: [
      ['--watch', 'keep the baker running and publish after each save'],
      ['--origin <dir|url>', 'the update origin, else app.json deploy.channels.<channel>'],
      ['--channel <name>', 'the channel, else app.json deploy.channel'],
    ],
    more: [
      ['--keys <dir>', 'signing keys; else EXACT_SIGNING_KEY_DIR or ~/.config/exact/keys'],
      ['--seq-above <n>', 'start above the old origin’s sequence when moving a stream'],
      ['--variant <name>', "select app.json variants.<name> (or EXACT_VARIANT)"],
    ],
    body: `Publishes the working tree immediately, including uncommitted changes. There is no dry run.
Needs a production build receipt or existing stream and the manifest's signing key.
Refuses an edit that needs a new binary. Publishes no web root; deploy handles that.
Ports    none. Runs to completion, or until Ctrl-C with --watch.`,
    example: 'bun exact.mjs push --watch',
  },
  mac: {
    line: 'build the macOS app (--run launches it here)',
    usage: 'bun exact.mjs mac [--run|--prebuild] [--json] [--release] [--bundle] [--distribution [--unsigned]] [--sandbox] [--url <url>] [--optimize speed|size|balanced]',
    flags: [
      ['--run', 'assemble the .app and launch it when built, in the foreground (its log here) until it quits'],
      jsonBuilt(', signing (an identity\'s SHA-1, or ad-hoc), and requiresResigning: true on --distribution --unsigned', '; not with --run, --prebuild or --test'),
      PREBUILD,
      RELEASE,
      ['--bundle', 'assemble the .app bundle (the macOS default)'],
      ['--distribution', 'prepare the Mac distribution bundle with production update trust'],
      ['--unsigned', 'with --distribution, prepare an ad-hoc .app bundle for separate Developer ID signing; no --run'],
      ['--sandbox', 'sign the App Sandbox the Mac App Store build signs, and refuse what it refuses; the agent drives it, its stores in ~/Library/Containers/<id>'],
      ['--painted-benchmark', 'build the app’s <macos-crate>-painted bin with ink; benchmark carrier only (LLP 1149 S1.1)'],
      ['--url <url> · --no-live', 'connect the app to that dev server (web\'s URL) for live reload (else auto-connects a running dev loop on --run) · launch standalone without attaching'],
      OPTIMIZE,
    ],
    get internal() { return appleRest(this.flags); },
    body: `test macos and agent macos run it first themselves when the build is missing or stale.
Ports    none. Runs to completion; with --run, until the app quits (^C ends it).`,
    example: 'bun exact.mjs mac --run',
  },
  linux: {
    line: 'build the Linux host (test and agent linux drive it headless)',
    usage: 'bun exact.mjs linux [--json]',
    flags: [jsonBuilt()],
    body: `A development build (cargo profile host-dev); prints the binary's path. It runs headless
anywhere, macOS included, with no display.
Ports    none. Runs to completion.`,
    example: 'bun exact.mjs linux && bun exact.mjs test linux',
  },
  android: {
    line: 'build the APK and install it (test, agent and verify android drive it)',
    usage: 'bun exact.mjs android [--run [--url <url>] | --no-install | --bundle] [--release] [--headless] [--json]',
    flags: [
      ['--run', 'launch it once installed'],
      ['--url <url>', 'with --run: the app follows that dev server (web\'s URL) for live reload; a loopback port is reversed onto the device'],
      ['--no-install', 'build without querying or installing on a device'],
      ['--release', 'optimize the APK for speed; set EXACT_UPDATE_TRUST=production for distribution'],
      ['--bundle', 'build a production .aab with an upload key; implies --release and no install'],
      ['--headless', 'build the Linux host for Android instead (agent android --headless runs it under adb shell)'],
      ['--abis <abis>', 'APK or bundle ABIs: arm64-v8a (default), x86_64, or both comma-separated; each needs its Rust target and Hermes bundle when used'],
      ['--write-locks', 'regenerate gradle.lockfile and gradle-verification.xml after graph changes; review and commit both'],
      jsonBuilt(', installed (the device\'s serial, or null with none ready)', '; printed after the install; not with --run'),
    ],
    // `--apk --install` are the verb's own.
    internal: ['--apk', '--install'],
    body: `Builds android/ for the selected ABIs (arm64-v8a by default), packages it with exact2's Canvas reader
(host/android) into an APK under target/android/, prints its path and installs it on the
device: ANDROID_SERIAL, else the one adb lists. Several entries must share a nonempty
ro.serialno and secure android_id and contain at most one ip:port, one matching adb mDNS name and the USB serial
itself, with no emulator ids; otherwise name ANDROID_SERIAL. Prefer ip:port, then USB.
With no device it builds and says so. test android and agent android drive the installed
APK and refuse one older than its sources, naming this command.
CI       EXACT_BUILD_NUMBER (1 by default) is versionCode; EXACT_VERSION (0.1.0) is versionName.
         EXACT_KEYSTORE, EXACT_KEYSTORE_PASSWORD, EXACT_KEY_ALIAS and EXACT_KEY_PASSWORD sign
         with an upload key. All four are required together, and --bundle requires them.
         An APK without them uses the debug key. --bundle writes
         target/android/app/outputs/bundle/release/app-release.aab; --json reports its path.
Needs    the SDK (ANDROID_HOME) with platform 37.2 and an NDK, a JDK 17+ (JAVA_HOME), the
         pinned toolchain's aarch64-linux-android target and the Android Hermes bundle (exact
         setup installs both).
Device   an emulator elsewhere: adb connect 127.0.0.1:<port> through an ssh tunnel to its
         adb port, then ANDROID_SERIAL=127.0.0.1:<port>.
Ports    none. Runs to completion.`,
    example: 'ANDROID_SERIAL=emulator-5554 bun exact.mjs android && bun exact.mjs test android',
  },
  game: {
    line: 'game vocab: fields, defaults and recipes',
    usage: 'bun exact.mjs game vocab [<name>] [--json]',
    flags: [['--json', 'structured declarations, fields, defaults and recipe links']],
    body: `No name lists components, resources and World verbs. A name also accepts Type::method.
Requires the SDK Rust toolchain; Cargo reuses its compiled inputs. Writes generated
artifacts under game/target only. Ports none. Runs to completion.`,
    example: 'bun exact.mjs game vocab Follow',
  },
  contract: {
    line: 'the Contract compiler: build, types, vocab, fmt, symbols …',
    usage: 'bun exact.mjs contract <subcommand> …      (paths from where you run it)',
    common: ['contract build <file> --json · contract vocab <name>…    diagnostics · any tag, property, colour role or recipe (no name: the card)'],
    flags: [],
    body: `  build <file.contract> [--stdin] [-o <file.plan>] [--json] [--errors-only] [--map (requires -o)] [--entry <kind> (requires -o; no --map or --stdin)] [--surface terminal (no --entry)]
                                          --json: [] or each diagnostic with its range; --errors-only: omit warnings
                                          --entry: the named widget's plan, from app.json beside the input
                                          --surface terminal: a plan the terminal host runs, to measure a GUI
                                          source there; what a terminal entry refuses is a warning
                                          app.contract: app.ts type-checked too, as every host's build does
  types <file.contract> [-o <app.d.ts>]   the types app.ts imports (build app.contract, test, web refresh them)
  vocab [--json] [--all] [<name> …]       no name: the card, what an app writes, in one read (--all: every
                                          tag, attribute, CSS property and function); each name's entry in
                                          turn, a recipe whole, a pattern's summary; exit 1 if one is unknown
  fmt [--check | --stdout | --stdin] <file.contract> · fmt --uses <file.contract>
  symbols <file.contract> [--editor] [--name <name>]
  symbols <file.contract> --editor [--component <name>] [--tag <tag>] [--has <attr> …] [--where 'attr=expression' …] [--match <text> …] [--or <filters> …]
    bun exact.mjs contract symbols app.contract --editor --component Editor --tag button --match 'Save draft' --or --component Preview --tag button --match Cancel
  sources <file.contract>
  build … --stdin · symbols … --stdin     the file's text is stdin's (an editor's unsaved buffer), read as
                                          if saved at <file.contract>; app.ts is not type-checked against it
  test <file.test.contract>               the compiled tests, as JSON (bun exact.mjs test runs them)
  verify <file.contract> [--runner-only] [--js] [--walks N] [--steps M] [--walk-seed N] [--confirm N] [--types] [--prove <Module>]
  rust <file.contract> [-o <shapes.rs>]
  lean <file.contract> [--components] [--name <ident>] [-o <file.lean>]
  forma check <app> | eval <app> [--mode <axis>=<value>] | ir <app> [-o <forma.json>] | fmt <app> [--check]   (a flag before or after <app>)
                                          the app's design (LLP 1121): checked, its tokens in one mode, its IR
The first call compiles the compiler (minutes on a cold checkout).
Ports    none. Runs to completion: exit 0 when it compiled.`,
    example: 'bun exact.mjs contract build app.contract --json',
  },
  docs: {
    line: 'a guide section by heading',
    usage: 'bun exact.mjs docs <heading words>',
    flags: [],
    body: `Prints the section of start-here, contract-for-agents, contract-grammar, agent-pitfalls,
game-pitfalls, reference or a recipe that holds every word, as a whole word, most densely (in code and in
a recipe they weigh more), after its path and line, then the next matches. A section whose
heading is on the words prints from its heading, any other from the paragraph that
mentions them; up to 120 lines. A word may be a CSS name (-exact-exit-animation).
Ports    none. Runs to completion.`,
    example: 'bun exact.mjs docs tabular numbers',
  },
  pattern: {
    line: 'start from a working, tested app: one-screen, list-detail, tabs, dashboard, chat, rest, site',
    usage: 'bun exact.mjs pattern [<name>] [--force]',
    common: ['pattern [<name>]    a working, tested starter'],
    flags: [['--force', 'replace a file you edited (without it, it is refused, named)']],
    body: `With no name, lists the patterns. With one, writes its app.contract, app.ts and
app.test.contract in the selected app (and what else it needs: rest's and site's server.ts,
site's .env and app.json keys), then the types app.ts imports. The wrapper selects its own app,
even from another directory; the checkout CLI uses EXACT_APP_DIR or the working directory.
The destination is printed before writing. The app must already have app.json and app.contract.
An untouched exact new starter is replaced without --force; a file you edited, including a
manually emptied app.contract, is refused unless --force. Each pattern
passes its own tests and no-tells; rest's and site's run with test or verify, which run its server.
To try a pattern in a separate app:
  bun <exact2>/scripts/exact.mjs new ../pattern-scratch
  bun ../pattern-scratch/exact.mjs pattern tabs
Ports    none. Runs to completion.`,
    example: 'bun exact.mjs pattern list-detail && bun exact.mjs test web',
  },
  forma: {
    line: 'the app\'s design (app.forma): checked, its tokens in one mode, its IR',
    usage: 'bun exact.mjs forma check <app> | eval <app> [--mode <axis>=<value>] | ir <app> [-o <forma.json>] | fmt <app> [--check] | gen ts|rust|swift|kotlin <app> [-o <dir>] | serve <app> [--port <n>] [--lan] [--remote <host:port>] [--trust-tunnel <port>] [--allow-host <name>] [--allow-plugin-origin] [--relay <host> --relay-account <label> …] [--pair-ttl <duration>] | pair <url> --scope read|propose|write [--name <name>] | op <url> <request JSON>|subscribe | import css <stylesheet> [--app <app>] | import shadcn|tailwind|dtcg|pen|astryx <source> <url> [--app <app>] [--prefix <p>] | tool [<app>] [--via <dev url>] [--no-open]   (<app>: its directory, app.contract or a .forma file; a flag before or after it)',
    flags: [
      ['--mode <axis>=<value>[,…]', 'eval: the mode to print the tokens in; the rest at their defaults'],
      ['-o <file>', 'ir: write the IR (forma.json, generated, never committed) there; gen: the directory (else the app\'s .exact/forma/)'],
      ['--check', 'fmt: write nothing; exit 1 where the layout would change'],
      ['--port <n>', 'serve: the port (else any free one)'],
      ['--lan', 'serve: bind every interface; a client there still cannot have the token'],
      ['--remote <host:port>', 'serve: a TLS-only listener for paired remote clients (a certificate made for this run; its fingerprint printed)'],
      ['--trust-tunnel <port>', 'serve: a loopback port for a tunnel you run; only paired tokens work through it'],
      ['--allow-host <name>', 'serve: the public name of a tunnel to --trust-tunnel with its own certificate; repeatable'],
      ['--allow-plugin-origin', 'serve: a sandboxed page (a Figma plugin) may call the wire with a paired token'],
      ['--relay <host[:port]> · --relay-account <label> · --relay-cert <file> · --relay-key <file> · --relay-name <tool> · --relay-dns-hook <command> · --relay-acme <url> · --require-caa', 'serve: dial out to a hosted relay that hands clients down unopened; its names\' certificate got by ACME (or yours, --relay-cert/--relay-key); --relay-name <tool> <canvas>, names of your own, their ACME record put up by your --relay-dns-hook, run in its own process group and stopped with it on a timeout or close (a command that leaves the group, by setsid, is yours to stop) (--require-caa: refuse until your CAA records pin it)'],
      ['--pair-ttl <duration>', 'serve: a paired client\'s token lifetime (90m, 12h, 2d; default 12h)'],
      ['--scope <s>', 'pair: the code\'s scope, read, propose or write'],
      ['--name <name>', 'pair: the name the paired client is listed by'],
      ['--via <url>', 'tool: the app\'s dev loop, which holds its design; the tool reaches it through its own port, waiting (up to 20 min) while the loop starts'],
      ['--no-open', 'tool: print the URL; open no browser'],
    ],
    body: `The design is the file app.json's "forma" names, else app.forma beside app.contract
(LLP 1121). check prints each refusal at its line; eval prints "name = value" a token.
serve is the design server (the dev loops mount it too, at /__forma): reads, edits,
undo and a change stream, with a token only this machine's loopback can have. gen writes
bindings from the IR, generated and never committed (LLP 1121 D12): ts, forma.ts (a
ColorToken union, each token's CSS per mode) and forma.css; rust, forma.rs, a
Token<Color> constant a token (SURFACE_CARD), which session.forma().get resolves; swift,
forma.swift, ExactFormaToken.surfaceCard; kotlin, FormaTokens.kt for Android native views.
op uses the server's token. subscribe prints changes. A transaction can unset conditions and remove-axis.
import css writes :root custom properties into the design, between markers a later
import of it rewrites, naming each it refuses (LLP 1153 D6). import <kind> holds another
system's theme on the server as proposals: the tokens as one, each role override apart.
tool is the design tool (LLP 1122), built if stale, served by the design server at
http://127.0.0.1:7740/__forma/tool/ and opened. docs/recipes/forma.md.
Ports    serve: a loopback port (printed), until ctrl-c; tool: 127.0.0.1:7740, the one its
grants name, until ctrl-c (EXACT_TOOL_PORT names another: the tool is built for it, and a dev
loop must be started with the same to let it frame its pages). The rest: none; they run to
completion.`,
    example: 'bun exact.mjs forma eval . --mode dark-style=dim',
  },
  add: {
    line: 'a standard module (geolocation) or another package: its dependency in package.json, installed',
    usage: 'bun exact.mjs add <module> [<app>]',
    flags: [['--no-install', 'write the dependency and install nothing']],
    body: `In an app, omit <app>; from the checkout, name it. <module> is one of exact2's
(geolocation, or @exact/geolocation): a path into this checkout,
so it compiles against the SDK the app uses. Another package is a directory
(../maplibre-exact, depended on as file:) or a registry name with its scope or version
(@birkskyum/maplibre-exact), which needs the install. The app's package manager installs it:
the packageManager the nearest package.json up to the repository names, else the one
whose lockfile is nearest (pnpm, Yarn, npm), else Bun. Then name what you use; when the module
has grants, add their line: docs/recipes/permissions.md.
Ports    none. Runs to completion.`,
    example: 'bun exact.mjs add @exact/in-app-browser',
  },
  hatch: {
    line: 'an access hatch: a stub per target the app builds, and its app.json entry',
    usage: 'bun exact.mjs hatch <word> | --app | --window',
    flags: [
      ['--app', 'the app-scope hatch, in place of a word'],
      ['--window', 'the window-scope hatch, in place of a word'],
    ],
    body: `<word> is a lowercase letter followed by lowercase letters, digits or "-" (avatar, v-2); mark a node with
hatch="<word>". Writes only missing files, which are yours from then on: docs/reference.md
"Access hatches".
Ports    none. Runs to completion.`,
    example: 'bun exact.mjs hatch avatar',
  },
  update: {
    line: 'after exact2 moves: rewrite exact.mjs, patches, toolchain and exact2 paths',
    usage: 'bun exact.mjs update [--with <platforms>] [--without <platform>]',
    flags: [
      ['--with <platforms>', 'name native platforms in app.json (ios, mac, linux, android, windows), as their verbs do on first use; repeatable'],
      ['--without <platform>', 'stop shipping a platform: its app.json keys go; in an app that authored its crates, linux or android also lose their crate, workspace member and lock entries'],
    ],
    internal: ['--update'],
    body: `Also rewrites AGENTS.md's generated block and adds the use lines the app's files lack;
app.json commands and your files are kept. EXACT=<path> names another Exact checkout.
An app that authored no Cargo workspace has none to rewrite: its native workspace is
generated under .exact/ by the verb that builds it.
Ports    none. Runs to completion.`,
    example: 'bun exact.mjs update',
  },
  feedback: {
    line: 'the authoring diary: a one-line note, preview, send, or set this project\'s standing answer',
    usage: 'bun exact.mjs feedback [preview|note "<text>"|send [--yes] [--readme]|delete <id>|status|always|never|ask|local]',
    flags: [['--yes', 'with send: do not ask first on a terminal'], ['--readme', 'with send: attach the README (and AGENTS.md\'s own notes) too']],
    body: `  note "<text>"            add a note to the diary (with exact2's commit and the last command's verb,
                           exit code and time; no output or code), then follow the standing answer
  preview (the default)    exactly what send would send, redacted; the README offered beside it
  send · delete <id>       send it · delete a sent diary by its receipt
  status                   the standing answer, and what is unsent
  always|never|ask|local   set the answer (local: keep the diary, never ask or send)
EXACT_FEEDBACK=0 silences the one-line nudges after commands and refuses every send.
Ports    none; send makes one HTTPS request. Runs to completion.`,
    example: 'bun exact.mjs feedback status',
  },
  // A game's own verbs (exact2's game/README.md).
  check: {
    line: 'check game logic types and determinism without linking',
    usage: 'bun exact.mjs check',
    flags: [], internal: ['--check'],
    body: 'Checks the logic library only. Host, linker and target errors belong to the build.\nPorts    none. Runs to completion; exits 1 on failure.',
    example: 'bun exact.mjs check',
  },
  'test-rust': {
    line: 'the game\'s hostless Rust tests (logic/tests) and determinism lints',
    usage: 'bun exact.mjs test-rust',
    flags: [],
    internal: ['--test'],
    body: 'Ports    none. Runs to completion: exit 1 when a test or lint fails.',
    example: 'bun exact.mjs test-rust',
  },
  shells: {
    line: 'write .shells/ without a build',
    usage: 'bun exact.mjs shells',
    flags: [],
    body: 'For Cargo commands in render/ or another crate that names ../.shells.\nPorts    none. Runs to completion.',
    example: 'bun exact.mjs shells',
  },
  lock: {
    line: 'refresh Cargo and Swift locks and check the Android Maven lock',
    usage: 'bun exact.mjs lock',
    flags: [],
    internal: ['--lock'],
    body: 'Use after exact update reports app lock drift, after this checkout moves or after adding a dependency.\nApps preserve locked versions where possible, resolve Cargo offline first and fetch missing dependencies when needed. Games fetch and recapture their lock. Swift products declared by the app or its packages resolve into Package.resolved. If gradle.lockfile exists, the command checks it through Gradle or names the tools needed to check it. Run bun exact.mjs android --write-locks to refresh the Android lock and checksums. Review and commit changed locks. Builds never change them.\nPorts    none. Runs to completion.',
    example: 'bun exact.mjs lock',
  },
  windows: {
    line: 'build for Windows into dist-windows/ (--run opens it)',
    usage: 'bun exact.mjs windows [--run] [--release] [--out <dir>] [--json]',
    flags: [['--run', 'open it when built: here, until it quits; from SSH, on the signed-in desktop, returning once its window is up'], ['--release', 'build for distribution. Set EXACT_UPDATE_TRUST=development for an optimized build you can drive'], ['--out <dir>', 'package into <dir> instead of dist-windows/, e.g. beside a copy still running'], jsonBuilt('', '; not with --run')],
    body: 'Needs Windows and the MSVC Rust target; test windows and agent windows build first when the build is stale, and\ndrive it headless. A build closes the copy the last --run opened from the same directory.\nPorts    none. Runs to completion; with --run here, until the app quits.',
    example: 'bun exact.mjs windows --run',
  },
  prove: {
    line: 'the game\'s proof: a first baseline in pins.json, then checks against it',
    usage: 'bun exact.mjs prove [--hosts <list>] [--repeat <n>] [--compare-saves] [--repin] [--release]',
    flags: [
      ['--hosts <list>', 'comma-separated, of web,linux,windows,macos,ios (default this machine\'s native host); repeatable'],
      ['--repeat <n>', 'runs per host (default 1)'],
      ['--compare-saves', 'also require identical saves across hosts'],
      ['--repin', 'accept new pins once every host and mode agrees'],
      ['--release', 'also check native release and shipping web; --repin publishes coverage'],
      ['--continue <run>', 'reuse the snapshot and completed legs of artifacts/prove/<run>'],
      ['--device', 'ios on a connected phone'],
      ['--phone <udid|name>', 'which phone, with --device'],
      ['--report', 'print the facilities a failed host lacks'],
    ],
    body: 'Ports    none. Runs to completion.',
    example: 'bun exact.mjs prove --hosts linux,web --compare-saves',
  },
  // exact2's own verb that makes an app (scripts/exact.mjs new), not one of an app's.
  new: {
    line: 'a new app outside this repo, using this checkout',
    usage: 'bun <exact2>/scripts/exact.mjs new <path> [--name <name>] [--bundle-id <id>] [--with ios,mac,linux,android,windows] [--rust]\n       bun <exact2>/scripts/exact.mjs new <path> --game [--assets]',
    flags: [
      ['--name <name>', 'app only: the name people see (app.json app.name); default: the path\'s last part, capitalised'],
      ['--bundle-id <id>', 'app only: the reverse-DNS id (app.json app.id); default: com.example.<name>-<hex>'],
      ['--with <platforms>', 'name native platforms in app.json now (a native verb names its own the first time it runs); repeatable'],
      ['--online', 'use the server without a local device'],
      ['--snapback', 'write a guestbook wired to the Snapback backend above the app'],
      ['--port <n>', 'the Snapback origin’s port with --snapback (default 4400)'],
      ['--rust', 'app only: the data sources in Rust (data/, which app.json\'s rust.data names) instead of app.ts'],
      ['--game', 'a game (game/README.md): a Rust world under Contract\'s menus'],
      ['--assets', 'with --game: declare game.assets'],
      ['--update', 'rewrite an existing app\'s generated files (its exact.mjs update runs this)'],
      ['--without <platform>', 'with --update: stop shipping a platform'],
    ],
    body: `The app is eight files and no Rust: app.contract, app.ts, app.test.contract, app.json, exact.mjs,
AGENTS.md, package.json and .gitignore. A native verb (ios, mac, linux, android, windows) names its platform
in app.json the first time it runs and builds in a workspace generated under .exact/ (LLP 1153 D1). With --rust,
app.ts is a Rust crate instead: data/ answers the sources, app.json's rust.data names it, and it is a member of
that generated workspace (docs/reference.md, "Rust data sources"). Give
--name and --bundle-id here, before the first build: a later change to the id makes the next build cold
and leaves the old app installed. Then cd there: its exact.mjs runs everything, and bun exact.mjs help
lists its verbs. Read docs/start-here-site.md first for a website, else docs/start-here.md.
A game uses --game without --name or --bundle-id; its id is com.exact.<name> until app.json says
otherwise. Before the first build, set "app": {"name", "id"} in its app.json (create it if absent).
Ports    none. Runs to completion.`,
    example: 'bun scripts/exact.mjs new ~/notes --name Notes --bundle-id com.yourcompany.notes && cd ~/notes && bun exact.mjs test web',
  },
};

/** A verb's help text: what a first build needs, or with `all` every flag and form. */
export function helpText(verb, { all = false } = {}) {
  const entry = HELP[verb];
  if (!entry) return null;
  const rows = all ? [...documented(verb), ...VARIANT_VERBS.has(verb) && !knownFlags(verb).has('--variant') ? [VARIANT] : []] : entry.flags;
  const width = Math.min(22, Math.max(0, ...rows.map(([row]) => row.length)));
  const flags = rows.map(([row, what]) => `  ${row.padEnd(width)}  ${what}`).join('\n');
  const body = all && entry.bodyAll ? `${entry.body}\n${entry.bodyAll}` : entry.body;
  const hidden = (entry.more ?? []).flatMap(([row]) => specs(row).map(name));
  const more = !all && (hidden.length || entry.bodyAll)
    ? [`More     bun exact.mjs ${verb} --help all: every flag (${hidden.slice(0, 4).join(', ')}${hidden.length > 4 ? ' …' : ''}), the ports`]
    : [];
  return [entry.usage, `  ${entry.line}`, '', ...(flags ? [flags, ''] : []), body, ...(verb === 'agent' && all ? [driverCapabilities()] : []), `Example  ${entry.example}`, ...more].filter((line) => !all || line !== '').join('\n');
}

/** The index: each verb of an app's exact.mjs, then the app's own (app.json `commands`), then the forms a build uses
 * (LLP 1116.009 D6: builders read `help` and then four or five verbs' `--help` for the same flags, each a step carried in
 * context to the end; every flag a form names is one its script parses, help.test.mjs). */
export function indexText({ verbs = Object.keys(HELP).filter((v) => !['new', 'add'].includes(v)), own = {} } = {}) {
  const names = [...verbs, ...Object.keys(own)], width = Math.max(...names.map((v) => v.length));
  const line = (verb) => HELP[verb]?.line ?? (own[verb] ? `app.json commands: ${own[verb].join(' ')}` : '');
  const forms = verbs.flatMap((verb) => HELP[verb]?.common ?? []);
  return [
    'bun exact.mjs <verb> [arguments]    in the app directory (EXACT=<path> selects the SDK)',
    ...names.map((verb) => `  ${verb.padEnd(width)}  ${line(verb)}`),
    ...forms.map((form) => `  ${form}`),
    'bun exact.mjs <verb> --help: flags and example; bun exact.mjs <verb> --help all: every flag and port.',
  ].join('\n');
}

/** What the generated exact.mjs prints for `help [verb]`, no verb, or a verb's `--help`; the exit code.
 * `all` among the command's arguments (`agent --help all`, `help agent all`) asks for the whole text. */
export function printHelp(verb, { verbs, own = {}, all = process.argv.slice(2).includes('all') } = {}) {
  if (!verb) return console.log(indexText({ verbs, own })), 0;
  if (own[verb] && !HELP[verb]) return console.log(`${verb}: this app's own command (app.json commands): ${own[verb].join(' ')}\nIts arguments follow as given; run in the app's directory.`), 0;
  const text = (!verbs || verbs.includes(verb)) && helpText(verb, { all });
  if (text) return console.log(text), 0;
  console.error(`no verb ${verb}\n\n${indexText({ verbs, own })}`);
  return 2;
}

// `--variant`, which every verb that builds or drives the app takes. `guardFlags` takes it out of the arguments before
// the verb's script parses them, so it is no script's flag, and `--help all` names it.
const VARIANT = ['--variant <name>', "app.json's variants.<name>: the app under that identity, installed beside the plain build (or EXACT_VARIANT; LLP 1030.008)"];
const VARIANT_VERBS = new Set(['dev', 'web', 'web-build', 'serve', 'test', 'agent', 'verify', 'ios', 'mac', 'linux', 'android']);
/** Takes `--variant <name>` out of `args` (in place) and, when given, sets EXACT_VARIANT in `env` for this process and
 * every one it starts, as `--sim` sets EXACT_SIM, so the flag wins over an exported value; the app the verb resolves
 * then claims the selection (scripts/variants.mjs `claimVariant`). Returns `args`. Here, beside `guardFlags`, because
 * copied SDKs carry this module alone. */
export function takeVariant(args, env = process.env, takesValue = () => false) {
  for (let i = 0; i < args.length;) {
    if (args[i] !== '--variant') {
      i += takesValue(args[i]) ? 2 : 1;
      continue;
    }
    const name = args[i + 1];
    if (name === undefined || name.startsWith('-')) throw new Error('--variant needs a name: one of app.json\'s "variants"');
    env.EXACT_VARIANT = name;
    delete env.EXACT_VARIANT_APP;
    args.splice(i, 2);
  }
  return args;
}
/** The flags a verb's help documents, `--help all`'s included. */
const documented = (verb) => [...HELP[verb].flags, ...(HELP[verb].more ?? [])];

/** Every flag a verb's script takes, documented or not, by name: whether it takes a value. */
export const knownFlags = (verb) => new Map([...documented(verb).flatMap(([row]) => specs(row)), ...(HELP[verb].internal ?? [])].map((spec) => [name(spec), takesValue(spec)]));

/** Why an Apple build cannot take these options (signing, packaging, linking), or null. */
export function appleBuildRefusal(args, env = process.env, platform = process.platform) {
  // Linux has no simulator, phone discovery or launcher: it builds bundles and archives only.
  if (platform === 'linux' && args.includes('--run')) return '--run needs an iOS simulator or connected iPhone, which Linux has neither of: build without --run';
  if (platform === 'linux' && args.includes('--device') && !args.includes('--archive')) return '--device on Linux needs --archive: no phone is discovered there to sign a bundle for';
  const unsigned = args.includes('--unsigned'), archive = args.includes('--archive');
  // link.mjs `linksByPlan` reads any other word as no flag, and the build links every capability.
  if (args.includes('--link') && args[args.indexOf('--link') + 1] !== 'plan') return `--link takes plan, not ${args[args.indexOf('--link') + 1] ?? 'nothing'}`;
  if (unsigned && args.includes('--watchos')) return '--unsigned takes no --watchos: --watchos builds the simulator companion, and an --unsigned --device build embeds the watch app';
  if (unsigned && args.includes('--test')) return '--unsigned takes no --test';
  if (unsigned && args.includes('--distribution') && (args.includes('--ios') || args.includes('--tvos')))
    return '--distribution --unsigned is supported for macOS bundles only';
  if (unsigned && !args.includes('--device')) {
    if (!args.includes('--distribution') || args.includes('--ios') || args.includes('--tvos'))
      return '--unsigned needs --device or a Mac --distribution bundle';
    const incompatible = ['--run', '--appstore', '--ad-hoc', '--sandbox', '--development', '--archive',
      '--host', '--embed', '--prebuild', '--url', '--painted-benchmark', '--extensions'].find(flag => args.includes(flag));
    if (incompatible) return `Mac --distribution --unsigned takes no ${incompatible}`;
    if (env.EXACT_DEV_PLAN) return 'Mac --distribution --unsigned takes no development plan';
    if (env.EXACT_DEVELOPER_ID && env.EXACT_DEVELOPER_ID !== '-')
      return 'Mac --distribution --unsigned takes no EXACT_DEVELOPER_ID (unset it or set EXACT_DEVELOPER_ID=-)';
    if (env.EXACT_MAC_PROFILE) return 'Mac --distribution --unsigned takes no EXACT_MAC_PROFILE';
    if (env.EXACT_PROFILE) return 'Mac --distribution --unsigned takes no EXACT_PROFILE';
  }
  if (args.includes('--development') && !(archive && unsigned)) return '--development needs --archive and --unsigned: it packages the development build as an .ipa a service re-signs';
  if (args.includes('--development') && (args.includes('--release') || env.EXACT_UPDATE_TRUST === 'production')) return '--development packages the development build, so it takes neither --release nor EXACT_UPDATE_TRUST=production';
  if (unsigned && args.includes('--run')) return '--unsigned takes no --run: an ad-hoc signed device bundle cannot launch on a stock device; use a development profile and identity';
  if (args.includes('--logs') && (!args.includes('--run') || args.includes('--device') || args.includes('--json'))) return '--logs requires a simulator --run (not with --device or --json)';
  if (args.includes('--pick') && (args.includes('--device') || args.includes('--json'))) return '--pick selects a simulator and takes neither --device nor --json';
  if (archive && (!args.includes('--device') || args.includes('--run') || args.includes('--host') || !unsigned && (!env.EXACT_IDENTITY || !env.EXACT_PROFILE))) return '--archive needs --device and EXACT_IDENTITY and EXACT_PROFILE (or --unsigned), and takes neither --run nor --host';
  return null;
}

/** A dispatched script's first call. `--help`/`-h` prints `verb`'s help and exits 0; a flag the
 * verb's script does not take is refused with the ones it does, and one that takes a value is refused
 * when the value is absent or another flag (`missingValue`), exit 2: a script reading `args[i + 1]`
 * would take the next flag, or nothing and so its default. A value in brackets (`--login [hidden]`)
 * is optional. With `parsed`, `argv` is what the script's own parser left, so every flag still in it
 * is unknown (agent.mjs). */
export function guardFlags(verb, argv, { parsed = false, say = console.log, fail = console.error, exit = process.exit } = {}) {
  if (argv.includes('--help') || argv.includes('-h')) { say(helpText(verb, { all: argv.includes('all') })); return exit(0); }
  // The selection, for this process and every one it starts, before anything resolves the app (LLP 1030.008 D3).
  if (VARIANT_VERBS.has(verb) && !knownFlags(verb).has('--variant') && (argv.includes('--variant') || process.argv.includes('--variant'))) {
    try { takeVariant(process.argv); takeVariant(argv); } catch (error) { fail(`${verb}: ${error.message}`); return exit(2); }
  }
  const known = knownFlags(verb), valued = new Map([...documented(verb).flatMap(([row]) => specs(row)), ...(HELP[verb].internal ?? [])].filter(takesValue).map((spec) => [name(spec), spec]));
  const unknown = [], valueless = [];
  for (let i = 0; i < argv.length; i++) {
    if (!/^-[^\d.]/.test(argv[i])) continue; // a positional, or a negative number
    if (!parsed && known.has(argv[i])) {
      if (!known.get(argv[i])) continue;
      if (!missingValue(argv[i + 1])) i++;
      else if (!valued.get(argv[i]).includes(' [')) valueless.push(valued.get(argv[i]));
      continue;
    }
    unknown.push(argv[i]);
  }
  if (!unknown.length && !valueless.length) return argv;
  if (valueless.length) fail(`${verb}: ${valueless.map((spec) => `${name(spec)} needs a value (${spec})`).join('; ')}`);
  const takes = documented(verb).flatMap(([row]) => specs(row).map(name)).join(', ');
  if (unknown.length) fail(`${verb}: unknown flag ${unknown.join(', ')}. ${takes ? `It takes ${takes} (--help says what each takes and does).` : 'It takes no flags.'}`);
  return exit(2);
}

/** A build verb's result under `--json` (`jsonBuilt`): one object, the artifact's `path`, `target` and `trust`, and what
 * else its verb names. An app's exact.mjs runs the build with its stdout on stderr and prints the object it reads from
 * the descriptor EXACT_JSON_FD names (app-cli.mjs `jsonBuild`); a build run alone writes it to stdout. */
export function reportBuilt(result) {
  const line = `${JSON.stringify(result)}\n`, fd = Number(process.env.EXACT_JSON_FD);
  if (fd > 2) writeSync(fd, line);
  else process.stdout.write(line);
}

if (import.meta.main) { const args = process.argv.slice(2); process.exit(printHelp(args.find((a) => a !== 'all') ?? '', { all: args.includes('all') })); }

/** Host differences for the shared driver operations. */
export function driverCapabilities() {
  return `Capabilities: tree/layout/state/logs, tap/type/pick/clock/prefer/faults and screenshots: all hosts.
reload (interactive): web; reload (authored tests): all. Resize: web/macOS/Linux. Close: web/macOS. iOS touch: --touch platform.`;
}
