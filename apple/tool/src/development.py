"""Private macOS signing step embedded in exact (LLP 1242 D3)."""
import base64
import datetime
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import stat
import subprocess
import sys
import tempfile
from xml.parsers import expat

APP = "application-identifier"
TEAM = "com.apple.developer.team-identifier"
PRIVATE_CLOUD = "com.apple.developer.private-cloud-compute"
HEALTH = "com.apple.developer.healthkit"
HEALTH_BACKGROUND = HEALTH + ".background-delivery"
SERVICES = "com.apple.developer.icloud-services"
CONTAINERS = "com.apple.developer.icloud-container-identifiers"
ENVIRONMENT = "com.apple.developer.icloud-container-environment"
UBIQUITY = "com.apple.developer.ubiquity-container-identifiers"
APP_GROUPS = "com.apple.security.application-groups"
MEMORY = {
    "com.apple.developer.kernel.extended-virtual-addressing": "Extended Virtual Addressing",
    "com.apple.developer.kernel.increased-memory-limit": "Increased Memory Limit",
}
MAIL_CLIENT = "com.apple.developer.mail-client"
PREFIX = "$(AppIdentifierPrefix)"
LIMIT = 2 * 1024 * 1024


class Refusal(Exception):
    def __init__(self, field, fix=None):
        super().__init__(field)
        self.fix = fix or f"Check {field} for this build."


def require(ok, field, fix=None):
    if not ok:
        raise Refusal(field, fix)


def run(field, program, *args, data=b""):
    try:
        result = subprocess.run(["/usr/bin/" + program, *args], input=data, capture_output=True)
    except OSError:
        raise Refusal(field)
    require(result.returncode == 0, field)
    return result.stdout


class UniqueKeys(dict):
    def __setitem__(self, key, value):
        require(key not in self, "profile plist")
        super().__setitem__(key, value)


def strings(items):
    return isinstance(items, list) and items and all(isinstance(s, str) and s for s in items)


def plist_doctype(name, system, public, internal):
    require(not internal and name == "plist" and public == "-//Apple//DTD PLIST 1.0//EN"
            and system == "http://www.apple.com/DTDs/PropertyList-1.0.dtd", "profile DTD")


def read_profile(path):
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as f:
            require(stat.S_ISREG(os.fstat(fd).st_mode), "profile file")
            raw = f.read(LIMIT + 1)
    except OSError:
        raise Refusal("profile file")
    require(0 < len(raw) <= LIMIT, "profile size")
    content = run("profile CMS", "security", "cms", "-D", data=raw)
    try:
        if not content.startswith(b"bplist00"):
            parser = expat.ParserCreate()
            parser.StartDoctypeDeclHandler = plist_doctype
            parser.EntityDeclHandler = parser.SkippedEntityHandler = lambda *_: require(False, "profile entity")
            parser.Parse(content, True)
        profile = plistlib.loads(content, dict_type=UniqueKeys)
        require(isinstance(profile, dict), "profile plist")
    except Refusal:
        raise
    except Exception:
        raise Refusal("profile plist")
    return raw, profile


def permits(pattern, value):
    return pattern == value or (pattern.endswith(".*") and value.startswith(pattern[:-1]))


def allows(allowed, value):
    """Whether a profile allows each value. A trailing * in the profile stands for any ending."""
    patterns = [p for p in (allowed if isinstance(allowed, list) else [allowed]) if isinstance(p, str)]
    return all(any(p == v or p.endswith("*") and v.startswith(p[:-1]) for p in patterns)
               for v in (value if isinstance(value, list) else [value]))


def allows_domains(grant, value):
    return grant == "*" or strings(grant) and all("*" in grant or v in grant for v in value)


def profile_fields(profile, now):
    start, end = profile.get("CreationDate"), profile.get("ExpirationDate")
    require(isinstance(start, datetime.datetime) and start <= now, "CreationDate")
    require(isinstance(end, datetime.datetime) and now < end, "ExpirationDate")
    ids = {}
    for key in ("TeamIdentifier", "ApplicationIdentifierPrefix"):
        values = profile.get(key)
        require(strings(values) and len(values) == 1 and re.fullmatch("[A-Z0-9]{10}", values[0]), key)
        ids[key] = values[0]
    prefix = ids["ApplicationIdentifierPrefix"] + "."
    allowed = profile.get("Entitlements")
    require(isinstance(allowed, dict), "Entitlements")
    return ids, prefix, allowed


def grants(profile, required, device, now):
    platforms = profile.get("Platform")
    require(strings(platforms) and "iOS" in platforms, "Platform")
    require(profile.get("ProvisionsAllDevices", False) is False, "ProvisionsAllDevices")
    devices = profile.get("ProvisionedDevices")
    require(strings(devices) and (device is None or device.lower() in map(str.lower, devices)),
            "ProvisionedDevices", "Regenerate the profile with the phone in ProvisionedDevices.")
    ids, prefix, allowed = profile_fields(profile, now)
    require(allowed.get("get-task-allow") is True, "Entitlements.get-task-allow")
    result = {}
    for key, value in required.items():
        field = "Entitlements." + key
        grant = allowed.get(key)
        if key == TEAM:
            value = ids["TeamIdentifier"]
            require(grant == value, field)
        elif key == APP:
            value = value.replace(PREFIX, prefix)
            require(isinstance(grant, str) and permits(grant, value), field)
        elif key == "aps-environment":
            require(value == grant == "development", field)
        elif key == "com.apple.developer.applesignin":
            require(value == grant == ["Default"], field,
                    "Enable Sign in with Apple for the App ID. Regenerate the development "
                    f'provisioning profile with {key} = ["Default"] and build again. '
                    "Use --unsigned if this build does not need to sign in.")
        elif key in (SERVICES, CONTAINERS, ENVIRONMENT, UBIQUITY):
            require(strings(required.get(CONTAINERS)), "Entitlements." + CONTAINERS)
            require((value == "Development" if key == ENVIRONMENT else strings(value))
                    and allows(grant, value), field,
                    "Turn on iCloud for the App ID, assign it the container "
                    f"{' and '.join(required[CONTAINERS])} and regenerate the development profile. "
                    f"It must allow {key} = {json.dumps(value)}.")
        elif key in (HEALTH, HEALTH_BACKGROUND, "get-task-allow"):
            require(value is True, field)
        elif key in ("keychain-access-groups", "com.apple.developer.associated-domains"):
            require(strings(value), field)
            if key == "keychain-access-groups":
                value = [v.replace(PREFIX, prefix) for v in value]
                require(strings(grant) and all(any(permits(p, v) for p in grant) for v in value),
                        field, "Regenerate the development profile with Keychain Sharing for the "
                        "app's own group and every group in host.ios.keychainGroups.")
            else:
                require(allows_domains(grant, value),
                        field, "Enable Associated Domains for the App ID and regenerate the development "
                        "profile to cover every domain in host.ios.associatedDomains and passkeys.rpId.")
        elif key == APP_GROUPS:
            require(strings(value), field)
            require(strings(grant) and all(v in grant for v in value), field,
                    f"Enable App Groups for the App ID, assign it {', '.join(value)} "
                    "and regenerate the development profile.")
        elif key in MEMORY:
            require(value is grant is True, field,
                    f"Enable {MEMORY[key]} for the App ID and regenerate the development profile.")
        elif key == PRIVATE_CLOUD:
            require(value is grant is True, field,
                    "Request Private Cloud Compute from Apple for the App ID and regenerate "
                    "the development profile with the entitlement enabled.")
        elif key == MAIL_CLIENT:
            require(value is grant is True, field,
                    "Apple grants this entitlement on request. Ask Apple for the default mail app "
                    "entitlement for this App ID, add it to the development profile and regenerate "
                    "the profile, or remove host.ios.mailClient.")
        else:
            raise Refusal(field)
        result[key] = value
    return result


def identities():
    listing = run("Keychain", "security", "find-identity", "-v", "-p", "codesigning")
    return re.findall(r'^\s*\d+\)\s+([A-Fa-f0-9]{40})\s+"([^"\n]+)"', listing.decode(), re.M)


def mac_identity(identity, profile):
    if profile and re.fullmatch(r"[A-Fa-f0-9]{64}", identity):
        certs = read_profile(profile)[1].get("DeveloperCertificates", [])
        matches = [c for c in certs if hashlib.sha256(c).hexdigest() == identity.lower()]
        require(len(matches) == 1, "DeveloperCertificates")
        identity = hashlib.sha1(matches[0]).hexdigest()
    matches = [(h, name) for h, name in identities()
               if h.lower() == identity.lower() or (identity == name if profile else identity in name)]
    require(len(matches) == 1, "Keychain identity")
    selector, name = matches[0]
    return selector, name.startswith("Developer ID Application: ")


def select(profile, identity, team, now, mac=False, store=False):
    certs = profile.get("DeveloperCertificates")
    require(isinstance(certs, list) and all(isinstance(c, bytes) for c in certs), "DeveloperCertificates")
    rows = identities()
    named = not re.fullmatch(r"[a-fA-F0-9]{40}|[a-fA-F0-9]{64}", identity)
    if not named:
        digest = hashlib.sha256 if len(identity) == 64 else hashlib.sha1
        pin = identity.lower()
    else:
        matches = [h for h, name in rows if name == identity]
        require(len(matches) == 1, "Keychain identity name")
        digest, pin = hashlib.sha1, matches[0].lower()
    matches = [c for c in certs if digest(c).hexdigest() == pin]
    require(len(matches) == 1, "DeveloperCertificates")
    leaf = matches[0]
    info = run("certificate", "openssl", "x509", "-inform", "der", "-noout", "-dates",
               "-subject", "-nameopt", "sep_multiline,esc_ctrl,utf8", data=leaf).decode()
    names = re.findall(r"^[ \t]*CN=(.*)$", info, re.M)
    kinds = (("Apple Development: ", "Mac Developer: ", "Apple Distribution: ",
              "3rd Party Mac Developer Application: ", "Developer ID Application: ")
             if mac else ("Apple Development: ", "iPhone Developer: "))
    if store:
        kinds = ("Apple Distribution: ", "3rd Party Mac Developer Application: ")
    require(len(names) == 1 and (not named or names == [identity])
            and names[0].startswith(kinds),
            "certificate.CN")
    require(re.findall(r"^[ \t]*OU=(.*)$", info, re.M) == [team], "certificate.OU")
    for key in ("notBefore", "notAfter"):
        date = re.search("^" + key + "=(.*)$", info, re.M)
        require(date and (datetime.datetime.strptime(date[1], "%b %d %H:%M:%S %Y GMT") <= now)
                == (key == "notBefore"), "certificate." + key)
    selector = hashlib.sha1(leaf).hexdigest().upper()
    require(sum(h.upper() == selector for h, _ in rows) == 1, "Keychain identity")
    return leaf


def prepare(out, unsigned, profiles, identity, required, device, extensions):
    try:
        target = Path(out).resolve()
        reserved = str(Path(unsigned).resolve()).casefold()
        require(not Path(out).is_symlink() and all(str(p).casefold() != reserved
                for p in [target, *target.parents]), "--out")
        if target.exists() and any(target.iterdir()):
            record = target / "product.json"
            require(record.is_file() and not record.is_symlink()
                    and json.loads(record.read_bytes()).get("signed") is True, "--out")
    except (OSError, ValueError, AttributeError, RuntimeError):
        raise Refusal("--out")
    targets = {"": required, **{path: ext["entitlements"] for path, ext in extensions.items()}}
    ids = {path: needs[APP].removeprefix(PREFIX) for path, needs in targets.items()}
    remedy = ("Supply one --provisioning-profile per bundle. Check the application-identifier "
              "for " + ", ".join(ids.values()) + ".")
    require(len(profiles) == len(targets), APP, remedy)
    now = datetime.datetime.utcnow()
    matched = {}
    for index, file in enumerate(profiles, 1):
        try:
            raw, profile = read_profile(file)
            _, prefix, allowed = profile_fields(profile, now)
        except Refusal as error:
            raise Refusal(str(error), f"Profile {index}. {error.fix} {remedy}")
        grant = allowed.get(APP)
        paths = [path for path, identifier in ids.items()
                 if isinstance(grant, str) and permits(grant, prefix + identifier)]
        require(len(paths) == 1 and paths[0] not in matched, APP, remedy)
        matched[paths[0]] = raw, profile

    bundles = {}
    group_prefixes = {}
    for path, needs in targets.items():
        raw, profile = matched[path]
        try:
            entitlements = grants(profile, needs, device, now)
            for group in needs.get("keychain-access-groups", []):
                prefix = profile["ApplicationIdentifierPrefix"][0]
                require(group_prefixes.setdefault(group, prefix) == prefix,
                        "ApplicationIdentifierPrefix", "Choose profiles with the same App ID "
                        "prefix for bundles that share a Keychain group.")
            if not path:
                team = entitlements[TEAM]
                leaf = select(profile, identity, team, now)
            else:
                certs = profile.get("DeveloperCertificates")
                require(entitlements[TEAM] == team and isinstance(certs, list)
                        and all(isinstance(c, bytes) for c in certs) and certs.count(leaf) == 1,
                        "DeveloperCertificates", "Choose a profile whose DeveloperCertificates "
                        "include the app’s signing certificate on the same team.")
        except Refusal as error:
            raise Refusal(str(error), f"Bundle {ids[path]}. {error.fix}")
        bundles[path] = dict(profile=base64.b64encode(raw).decode(), identifier=ids[path],
                             executable=extensions[path]["executable"] if path else None,
                             entitlements=entitlements, health_allowed=[
                                 key for key in (HEALTH, HEALTH_BACKGROUND)
                                 if profile["Entitlements"].get(key) is True])
    return dict(leaf=base64.b64encode(leaf).decode(), bundles=bundles)


def sign(bundle, frameworks, snapshot):
    app = Path(bundle)
    leaf = base64.b64decode(snapshot["leaf"])
    bundles = snapshot["bundles"]
    for path, plan in bundles.items():
        identifier = plan["identifier"]
        # A missing purpose during linking precedes a missing HealthKit grant.
        for key, name in ((HEALTH, "HealthKit"), (HEALTH_BACKGROUND, "HealthKit Background Delivery")):
            require(key not in plan["entitlements"] or key in plan["health_allowed"], key,
                    f"Bundle {identifier}. Enable {name} for the App ID and regenerate the development profile.")
        try:
            info = plistlib.loads((app / path / "Info.plist").read_bytes())
            actual = info.get("CFBundleIdentifier")
            require(actual == identifier, APP,
                    f"Expected {identifier} in {path or 'the app'}, found {actual}. Rebuild the bundles.")
            if path:
                require(info.get("CFBundleExecutable") == plan["executable"], "CFBundleExecutable",
                        f"Rebuild {identifier} with its declared executable.")
        except (OSError, ValueError, AttributeError, plistlib.InvalidFileException, expat.ExpatError):
            raise Refusal("Info.plist", f"Rebuild {identifier} with a valid Info.plist.")
    for path in [p for p in bundles if p] + [""]:
        plan = bundles[path]
        try:
            sign_bundle(app / path, [] if path else frameworks, plan, leaf)
        except Refusal as error:
            raise Refusal(str(error), f"Bundle {plan['identifier']}. {error.fix}")
    return True


def sign_bundle(app, frameworks, plan, leaf):
    profile = base64.b64decode(plan["profile"])
    selector = hashlib.sha1(leaf).hexdigest().upper()
    expected = plan["entitlements"]
    embedded = app / "embedded.mobileprovision"
    with embedded.open("xb") as f:
        f.write(profile)
    with tempfile.TemporaryDirectory(dir=app.parent) as work:
        plist = Path(work) / "signed.plist"
        plist.write_bytes(plistlib.dumps(expected))
        for code in [*(app / path for path in frameworks), app]:
            options = ["--entitlements", plist, "--generate-entitlement-der"] if code == app else []
            run("codesign", "codesign", "--sign", selector, "--timestamp=none", *options, code)
            run("signature", "codesign", "--verify", "--strict", code)
            prefix = work + "/leaf"
            run("certificate readback", "codesign", "-d", "--extract-certificates=" + prefix, code)
            cert = Path(prefix + "0")
            require(cert.is_file() and cert.read_bytes() == leaf, "certificate readback")
            cert.unlink()
            if code != app:
                grants = run("framework entitlements", "codesign", "-d", "--entitlements", "-", "--xml", code)
                require(not grants.strip(), "framework entitlements")
        actual = run("entitlements readback", "codesign", "-d", "--entitlements", "-", "--xml", app)
        try:
            require(plistlib.dumps(plistlib.loads(actual)) == plistlib.dumps(expected),
                    "entitlements readback")
        except (ValueError, plistlib.InvalidFileException, expat.ExpatError):
            raise Refusal("entitlements readback")
        require(embedded.is_file() and embedded.read_bytes() == profile, "embedded.mobileprovision")


def mac_profile(profile, identity, identifier, plan, contents):
    raw, profile = read_profile(profile)
    now = datetime.datetime.utcnow()
    platforms = profile.get("Platform")
    require(strings(platforms) and "OSX" in platforms, "Platform")
    ids, prefix, allowed = profile_fields(profile, now)
    team = ids["TeamIdentifier"]
    app = "com.apple.application-identifier"
    required = plistlib.loads(Path(plan).read_bytes())
    store = required.get("com.apple.security.app-sandbox") is True
    if store:
        require(not profile.get("ProvisionedDevices") and not profile.get("ProvisionsAllDevices")
                and not allowed.get("com.apple.security.get-task-allow"), "store profile",
                "Supply a Mac App Store distribution profile.")
    required[app] = prefix + identifier
    required[TEAM] = team
    for key, value in required.items():
        grant = allowed.get(key)
        if key == app:
            ok = isinstance(grant, str) and permits(grant, value)
        elif key == APP_GROUPS:
            ok = all(group.startswith(team + ".") or
                     (group.startswith("group.") and strings(grant) and group in grant)
                     for group in value)
        elif key == "com.apple.developer.applesignin":
            ok = value == grant == ["Default"]
        elif key == "com.apple.developer.associated-domains":
            ok = allows_domains(grant, value)
        elif store and key in ("com.apple.security.app-sandbox", "com.apple.security.network.client",
                              "com.apple.security.network.server", "com.apple.security.files.user-selected.read-write"):
            # App Sandbox keys are unrestricted on macOS (TN3125).
            continue
        elif key.startswith(("com.apple.security.device.", "com.apple.security.personal-information.")):
            # The hardened runtime checks these privacy keys in the signature alone (TN3125).
            continue
        elif key == TEAM or isinstance(value, bool):
            ok = type(grant) is type(value) and grant == value
        else:
            ok = allows(grant, value)
        require(ok, "Entitlements." + key, f"Choose a Mac profile that permits {key}.")
    leaf = select(profile, identity, team, now, mac=True, store=store)
    with (Path(contents) / "embedded.provisionprofile").open("xb") as embedded:
        embedded.write(raw)
    Path(plan).write_bytes(plistlib.dumps(required))
    return hashlib.sha1(leaf).hexdigest().upper()


def main():
    try:
        inputs = json.load(sys.stdin)
        if "mac_identity" in inputs:
            answer = mac_identity(inputs["mac_identity"], inputs["profile"])
        elif "contents" in inputs:
            answer = mac_profile(**inputs)
        else:
            answer = sign(**inputs) if "bundle" in inputs else prepare(**inputs)
    except Refusal as error:
        answer = dict(refused=error.fix)
    except Exception:
        answer = dict(refused="Check the signing files and Xcode tools.")
    json.dump(answer, sys.stdout)


if __name__ == "__main__":
    main()
