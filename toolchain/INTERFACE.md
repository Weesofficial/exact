# Local toolchain interface

`exact-toolchain-api` fixes `Pack -> Packed`, `Fetch -> Installed`,
`Manifest { version, commit, target, files, component, parts }`,
`Part { sha256, archive_bytes }`, `Component`,
`Use` and `Refusal { code, reason, remedy }`
(`remedy` is what clears it, where the refusal knows; `Refusal::new` makes one with none).
`pack_component` and `pack_component_verified` pack prepared regular files (verifying native binary ABI payloads per LLP 1214.002); `install_parts` admits the entire
requested set against its use and core pins before fetching any of it.
The archive is `<sha256>.tar.gz`; its manifest cannot contain its own hash.
`app.json` pins the core, whose manifest pins each optional part.
`Use::WebTypescript` selects `Component::Typescript` for the developer
host. The web compiler runs its checker and bundler by installed path.

`Target` declares Linux GNU on x86-64 and ARM64, Apple Silicon, and Windows MSVC on x64 and ARM64.
`exact-bootstrap target` prints the compiled-in pack target. The static Linux
bootstrap uses the GNU core's tag.
`exact-bootstrap pack [--verify-payload] DIRECTORY COMMIT TARGET ORIGIN COMPONENT PARTS_JSON`
packs prepared files with the declared target.
`exact-bootstrap verify-payload COMPONENT TARGET DIRECTORY` runs the pure-Rust native payload ABI verifier without sealing an archive.
`exact-bootstrap trust-root APP ROOT_FILE` enrolls an authenticated local root
for a pinned app. Each root path component must be a real directory or the
regular file at the end. The path uses normal segments only: a `..` segment
is refused with `toolchain.trust-refused`. Repeating the operation with the enrolled root validates
the existing trust state and completes a missing app stamp without changing the
floors. Enrollment accepts app manifests up to 1 MiB, including the stamp.
Root rotation uses the signed update stream.
`exact-bootstrap APP ORIGIN CACHE [--airgapped-origin] [--verify] -- ARGS...` selects the app's pin
and supplies the installed environment. Each core and part manifest requires a
known target matching the bootstrap. Warm admission reads the manifest and
compares the completion marker with file metadata without reading payloads or
the archive. An entry whose metadata disagrees is compared byte for byte with
its retained archive before launch. Without the archive, the manifest digest
`.complete.json` records as `manifest_sha256` authenticates the manifest, and
every file is compared with it; an older marker without the digest, and
`--verify`, still need the retained archive. `--verify` hashes the core and
installed parts. Contributor commands ignore the pin.
`exact --static-web build APP --out DIRECTORY` preserves the existing builder's
arguments and output; `exact --session APP DIRECTORY` starts the separate
resident. Session launches and release child walks select that explicit mode.

`ReleaseHead` and `ReleaseReceipt` define the signed stream and the app's
sequence floor (LLP 1172.025.001). `exact-toolchain-publish` advances a
directory head conditionally. The first qualified commit record selects a
declared target for the stream. Later records, archive manifests and ledger
heads must agree with that target, and the signer can run on either host.
`update(app, origin, check)` runs the same
admission for the bootstrap and CLI with the compiled public key.
The bootstrap's `update --core-only` admits the signed core into the requested
cache for a static build, including when the app already has the release receipt.
In release builds, `exact update` uses an HTTPS origin. To update or launch
from a directory, pass `--airgapped-origin` to the bootstrap. The publisher verifies
the full hourly record bound to the pack, and requires a durable backup of
the last signed row before it signs again.

Source ceilings are recorded in `pieces.toml` and LLP 1172.025.001.
Acceptance: `cargo test -p exact-toolchain`; retained mutations are in
`tests/archive.rs`, and for the publisher and updater in `tests/seeds/`,
one patch per closing check, run by `tests/seeds.py`. Manifest, part and cache
checks block. `pack.py` builds a clean commit for its host and writes to a
directory origin under the home directory for one target.
`reading.py DIRECTORY HASH` runs the fifteen-repeat development measurement
through loopback HTTPS. A full Hello reading fails if it misses the web bar.
On macOS the hash must select the current pack. The pack's commit record and
`pack.json` carry `bootstrap_sha256`, which the macOS reading checks against
each cold copy before running it. The browser endpoint is `show web` on both
hosts. `--probe` runs three repeats with the host's usual isolation.
The directory publication check runs
from `loop/tables/units/toolchain-publish.toml`.
