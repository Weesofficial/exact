# LLP 1060: Localized strings, `t("key", name=value)`

**Type:** RFC
**Status:** Accepted
**Systems:** `contract/`, `plan/`, `engine/`, `web/`, `apple/`, `android/`, `cli/`
**Related:** LLP 1209.006 (D2 localization contract), LLP 1172.004 (E10–E13 bidi, host formatting, Android HWUI shaping), LLP 1172.007 (URL routing), LLP 1172.011 (web static rendering), LLP 1172.014 (E2 binary/OTA classification), LLP 1198 (D4 `app.json` `locales` and `Intl`), LLP 1206 (Value 1a zero JS before first pixel)

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1060/single-locale-manifest` | Supported locales are declared once in `app.json` (`locales`); native builds derive bundle localizations, `supportsRtl`, and Android locale config from that declaration, and single-locale apps ship zero locale tables (`P9`). | — | unmeasured |
| `1060/core-locale` | Initializers read the launch table, and each accepted place change updates live translations and the resolved locale together (§2). | `cargo test -p exact-core-plan --test localized` | holds |
| `1060/session-language` | The session settles the catalog, format tag and resolved time locale together, or keeps the previous choice if the action fails (§2). | `cargo test -p exact-core-engine --test all locale::` | holds |
| `1060/compile-time-catalog-audit` | One JSON catalog per locale backs `t("key", name=value)` and is checked at compile time for missing keys, unused keys, placeholder mismatches, and untranslated accessibility labels. | `cargo test -p exact-plan --lib i18n::tests::catalog_audit_catches_missing_unused_mismatch_and_untranslated_ax_labels` | holds |
| `1060/pre-pixel-plural-select` | Plural and select messages compile at build time into deterministic CLDR-backed match tables evaluated in Rust with zero JS before first pixel. | `cargo test -p exact-plan --lib i18n::tests::mf2_match_plural_compiles_and_evaluates_english_japanese_and_arabic` | holds |
| `1060/pseudo-locale-verify` | Pseudo-localization applies deterministic 35% text expansion and framing while preserving interpolation placeholders strictly under `exact verify --pseudo-locale`. | `cargo test -p exact-plan --lib i18n::tests::pseudo_localize_expands_text_and_preserves_placeholders` | holds |

## Summary

An app keeps its interface text in one JSON catalog file per declared locale (`strings/<locale>.json`) beside its Contract source. Contract expressions read localized strings with `t("key", name=value)`, passing named arguments for interpolation, pluralization, and selection.

All catalog verification and plural/select rule compilation happen at build time so no JavaScript executes before first pixel (`LLP 1206` Value 1a) and single-locale apps pay zero bytes (`P9`).

## 1. One locale manifest declaration (`app.json`)

The beta compiler discovers the available tables from `strings/<locale>.json`. The base table is `en` unless `strings.base` in `app.json` names another. The manifest checker rejects the top-level `locales` key.

The 1.0 design declares supported locales once in `app.json` under `"locales"` (`LLP 1198` D4), with the first entry naming the base fallback locale (for example, `["en", "ja", "ar"]`):

- **iOS and macOS:** The build derives `CFBundleLocalizations`, `CFBundleDevelopmentRegion`, and `.lproj` bundle directories from `app.json`'s `locales` so system-drawn alerts, pickers, and layout direction match app text.
- **Android:** The build emits `android:supportsRtl="true"` when any declared locale is RTL and generates Android `localeConfig` entries from `app.json`'s `locales`.
- **Delivery boundary (`LLP 1172.014` E2):** Adding a new native locale alters native bundle metadata and is therefore a binary release; any future lazy OTA locale pack requires an explicit amendment to `LLP 1172.014` preserving whole-or-absent offline rollback.
- **Pay for what you use (`P9`):** Apps with no `locales` declaration ship zero string tables and zero locale formatting data.

When `strings/en.json` is the only catalog, Contract checks the key, decodes message escapes and compiles `t("key")` to a string literal. Calls with placeholder arguments, localized formatters, `setLocale` and an `exactTime()` result with the `resolvedLocale` field still require locale tables. Displaying those names as text costs no locale table.

## 2. Active-locale ownership and Web URL projection (`P10`)

- **Session preference.** Try the device or browser languages in order. For each, look up the longest matching subtag prefix without regard to case (RFC 4647 §3.4). A match for the base table ends the search too. Use the base table if none match. Ignore malformed preferences and tags longer than 64 bytes. With no preference list, use the device tag. The raw locale and regional format stay separate from the selected table.
- **Host preferences.** Android tries the display locale before the system language list. Linux uses `LANGUAGE` in order, skipping `C` and `POSIX`. When the message locale itself is `C` or `POSIX`, Linux ignores `LANGUAGE`.
- **Core sessions** resolve the display locale before the first slot initializer. Without a place they use the base table. A place change updates live `t` calls and `exactTime().resolvedLocale` in one turn. Values already stored by initializers keep their original text. Apple and Android select the device place sample for runtime text lookups even when no resource reads `exactTime()`.
- **AppKit sessions** sample the preferred languages separately from the regional hour cycle. Standalone windows and local collections validate both tags before applying either. If one fails, both settings come from the Core Foundation locale. `setLocale(tag)` selects a table for this session. A later system language change leaves the choice in effect. `setLocale("")` returns to the current system language. Both commands update live text, the format tag and `exactTime().resolvedLocale` on commit. AppKit keeps control of window direction.
- **Web static URL projection (`LLP 1172.007`):** On Web, per-locale static URL prefixes (such as `/ar/...` or `/ja/...`) project onto the active-locale session preference during static HTML generation and navigation so SEO indexing and zero-script first paints work cleanly while native deep links remain portable across locales.

The plain Core product accepts only the empty format tag. Run `RUSTFLAGS="--cfg exact_core_product --cfg exact_android_placement" cargo test -p exact-core-eval --test format_locales clock_uses_only_the_linked_formats` to check the compiled clock against a plan with a German table. The placement flag lets the test compiler check Android targets.

## 3. JSON catalogs and compile-time checks

Each declared locale has one flat JSON object at `strings/<locale>.json` mapping string keys to MF2 messages:

- **Simple messages:** `{name}` (Contract shorthand) or `{$name}` interpolates a named argument; `\{`, `\}`, and `\\` escape literal syntax characters.
- **Plural and select messages:** `.input {$count :number} .match $count` (using CLDR plural categories `zero`, `one`, `two`, `few`, `many`, `other`, or exact integer matches and a required `*` fallback) and `.match $variant` select blocks compile at build time into deterministic match tables evaluated without JavaScript.
- **Compile-time audit:** The compiler verifies every declared locale catalog against the base catalog and Contract references:
  1. Every key referenced by `t(...)` exists in the base catalog;
  2. Non-base locales report missing keys (which fall back cleanly to the base text at runtime when permitted, or fail release checks);
  3. Unused keys in catalogs are flagged;
  4. Placeholder sets match between base and translated entries (catching typos or dropped variables);
  5. Keys bound to accessibility labels (`aria-label`, dialog titles) are verified as translated in non-base locales rather than left untranslated.

## 4. Numbers, dates, currency, and `--pseudo-locale`

- **Host formatting (`LLP 1172.004` E12):** Number, date, time, and currency formatting route through the host formatting tables baked per declared locale in `Plan` (`format_tag` and `format_data`), preserving the viewer's regional hour cycle (`h12`/`h23`).
- **Pseudo-locale testing (`1209.006` D2):** `exact verify --pseudo-locale` activates a synthetic locale that expands literal text by ~35%, substitutes accented glyphs, and frames strings (`[...]`) while preserving `{name}` / `{$name}` placeholders so layout clipping, overflow, and hardcoded strings surface automatically without slowing default Tier-1 `--changed` verify runs.
