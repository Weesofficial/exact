"""Exercise the installed macOS tools without changing trust settings."""
import datetime
from functools import partial
import hashlib
import importlib.util
import json
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

source = Path(__file__).resolve().parents[3] / "apple/tool/src/development.py"
spec = importlib.util.spec_from_file_location("development", source)
dev = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dev)

TEAM = "ABC1234567"
PREFIX = "OLD1234567"
NAME = "Apple Development: José Test (ABC1234567)"
PHONE = "TEST-PHONE"
ID = "org.example.test"
DOMAIN = "com.apple.developer.associated-domains"
SIGN_IN = "com.apple.developer.applesignin"
PRIVATE_CLOUD = "com.apple.developer.private-cloud-compute"
HEALTH = "com.apple.developer.healthkit"
GROUPS = "keychain-access-groups"
TASK = "get-task-allow"
REQUIRED = {dev.APP: dev.PREFIX + ID, dev.TEAM: "$(TeamIdentifier)", TASK: True,
            GROUPS: [dev.PREFIX + ID], DOMAIN: ["applinks:example.org"], SIGN_IN: ["Default"]}


def tool(name, *args, data=b""):
    return subprocess.run(["/usr/bin/" + name, *args], input=data, capture_output=True,
                          check=True).stdout


def private_tools(chain, field, program, *args, run=dev.run, **kw):
    if field == "Keychain":
        args = ("find-identity", "-p", "codesigning", chain)
    if field == "codesign":
        # A cold device link can outlast the temporary keychain's idle timeout.
        tool("security", "unlock-keychain", "-p", "test", chain)
        args = ("--keychain", chain, *args)
    return run(field, program, *args, **kw)


def files(path):
    return {p: p.read_bytes() for p in path.rglob("*") if p.is_file()}


def compile_ios(binary, *options):
    tool("xcrun", "--sdk", "iphoneos", "clang", "-x", "c", "-arch", "arm64",
         "-miphoneos-version-min=17", "-Wl,-no_adhoc_codesign", *options, "-", "-o", binary,
         data=b"int main(void) {return 0;}")


class Identity(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        root = cls.root = Path(tmp.name)
        chain = cls.chain = root / "test.keychain-db"
        key, cert = root / "key", root / "cert"
        config = root / "test.cnf"
        config.write_text(f"""[req]
distinguished_name = dn
prompt = no
x509_extensions = ext
[dn]
CN = {NAME}
OU = {TEAM}
O = Café Test
[ext]
keyUsage = digitalSignature
extendedKeyUsage = codeSigning
""")
        tool("openssl", "req", "-new", "-nodes", "-newkey", "rsa:2048", "-days", "1",
             "-utf8", "-x509", "-keyout", key, "-out", cert, "-config", config)
        leaf = tool("openssl", "x509", "-in", cert, "-outform", "der")
        cls.pin = hashlib.sha256(leaf).hexdigest()
        cls.sha1 = hashlib.sha1(leaf).hexdigest()
        p12 = root / "key.p12"
        tool("openssl", "pkcs12", "-export", "-keypbe", "PBE-SHA1-3DES", "-certpbe",
             "PBE-SHA1-3DES", "-macalg", "sha1", "-inkey", key, "-in", cert,
             "-out", p12, "-passout", "pass:test")
        tool("security", "create-keychain", "-p", "test", chain)
        cls.addClassCleanup(tool, "security", "delete-keychain", chain)
        tool("security", "unlock-keychain", "-p", "test", chain)
        tool("security", "import", p12, "-k", chain, "-P", "test", "-T", "/usr/bin/codesign")
        tool("security", "set-key-partition-list", "-S", "apple-tool:,apple:", "-s", "-k", "test", chain)
        cls.now = datetime.datetime.utcnow().replace(microsecond=0)
        cls.profile = {
            "AppIDName": "Test", "ApplicationIdentifierPrefix": [PREFIX],
            "CreationDate": cls.now - datetime.timedelta(hours=1),
            "Platform": ["iOS", "xrOS", "visionOS"], "IsXcodeManaged": False,
            "DeveloperCertificates": [leaf], "DER-Encoded-Profile": b"synthetic",
            "Entitlements": {
                dev.APP: PREFIX + ".org.example.*", GROUPS: [PREFIX + ".*", "com.apple.token"],
                TASK: True, dev.TEAM: TEAM, DOMAIN: "*", "aps-environment": "development",
                SIGN_IN: ["Default"],
            },
            "ExpirationDate": cls.now + datetime.timedelta(days=2),
            "Name": "Test", "ProvisionedDevices": [PHONE], "TeamIdentifier": [TEAM],
            "TeamName": "Café Test", "TimeToLive": 2,
            "UUID": "00000000-0000-0000-0000-000000000001", "Version": 1,
        }
        cls.path = root / "private.mobileprovision"
        cls.path.write_bytes(cls.cms(plistlib.dumps(cls.profile, sort_keys=False)))

    @classmethod
    def cms(cls, data):
        return tool("openssl", "cms", "-sign", "-binary", "-nodetach", "-outform", "der",
                    "-inkey", cls.root / "key", "-signer", cls.root / "cert", data=data)


class MacHandoff(Identity):
    def test_handoff(self):
        allowed = {"com.apple.application-identifier": PREFIX + ".*", dev.TEAM: TEAM,
                   dev.APP_GROUPS: ["group.notes"]}
        profile = dict(self.profile, Platform=["OSX"], Entitlements=allowed)
        path = Path(sys.argv[2])
        path.write_bytes(self.cms(plistlib.dumps(profile)))
        path.with_suffix(".sha1").write_text(self.sha1.upper())
        with patch.object(dev, "run", partial(private_tools, self.chain)):
            dev.main()


def device_pack(root):
    manifest = json.loads(input())
    host = manifest["hosts"][0]
    pack = root / "pack"
    template = pack / host["bundle_dir"]
    template.mkdir(parents=True)
    binary = template / host["executable_name"]
    compile_ios(binary)
    host.update(executable_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                host_bytes=binary.stat().st_size)
    (pack / "apple/manifest.json").write_text(json.dumps(manifest))
    return pack, template


class Publication(Identity):
    def test_publish(self):
        pack, template = device_pack(self.root)
        (self.root / "app.contract").write_text('component Test\n  view\n    text "Test"\n')
        shared = "org.example.signin"
        (self.root / "app.json").write_text(json.dumps({
            "app": {"name": "Test", "id": ID}, "host": {"ios": {"keychainGroups": [shared]}}
        }))
        ios = self.root / ".exact/build/ios"
        signed, unsigned = ios / "device-signed", ios / "device"

        def check_private(data):
            for secret in (NAME, PHONE, self.pin, self.sha1, str(self.path)):
                self.assertFalse(secret.encode() in data)

        def build(*args):
            command = ["build", "ios", "--sdk", "device", "--host-pack", str(pack), "--json", *args]
            print(json.dumps([str(self.root), command]), flush=True)
            reply = input()
            check_private(reply.encode())
            return json.loads(reply)

        pair = ["--sign-identity", self.pin, "--provisioning-profile", str(self.path), "--device", PHONE]
        self.assertEqual(build("--unsigned")["verdict"], "pass")
        before = files(unsigned)
        signed.mkdir()
        signed.chmod(0o755)
        result = build(*pair)
        self.assertEqual(result["findings"], [])
        self.assertEqual(result["verdict"], "pass")
        self.assertEqual(signed.stat().st_mode & 0o777, 0o700)
        for path in signed.glob("*.json"):
            check_private(path.read_bytes())
        product = json.loads((signed / "product.json").read_bytes())
        bundle = signed / "Test.app"
        for record in (product, result["result"]):
            self.assertIs(record["signed"], True)
            self.assertIs(record["distributable"], False)
            self.assertEqual(Path(record["bundle"]), bundle)
        self.assertEqual(product["identifier"], ID)
        tool("codesign", "--verify", "--strict", bundle)
        tool("codesign", "-d", "--extract-certificates=" + str(self.root / "leaf"), bundle)
        self.assertEqual((self.root / "leaf0").read_bytes(), self.profile["DeveloperCertificates"][0])
        grants = tool("codesign", "-d", "--entitlements", "-", "--xml", bundle)
        self.assertEqual(plistlib.loads(grants), {
            dev.APP: PREFIX + "." + ID, dev.TEAM: TEAM, TASK: True,
            GROUPS: [PREFIX + "." + ID, PREFIX + "." + shared]
        })
        self.assertTrue((bundle / "embedded.mobileprovision").read_bytes() == self.path.read_bytes())
        prior = files(signed)
        with patch.dict(self.profile["Entitlements"], {GROUPS: [PREFIX + "." + ID]}):
            limited = self.root / "limited.mobileprovision"
            limited.write_bytes(self.cms(plistlib.dumps(self.profile)))
            refusal = build("--sign-identity", self.pin, "--provisioning-profile", str(limited))
            self.assertIn("host.ios.keychainGroups", refusal["findings"][0]["message"])
            self.assertEqual(files(signed), prior)
        for args, field in [([*pair, "--bundle-id", "com.example.other"], dev.APP),
                            (["--unsigned", "--out", str(signed)], "separate --out")]:
            refusal = build(*args)
            self.assertIn(field, refusal["findings"][0]["message"])
            self.assertTrue(files(signed) == prior)
        script = template / "image.png"
        script.write_bytes(b"#!/bin/sh")
        message = build(*pair)["findings"][0]["message"]
        self.assertIn("stamp.signed-template-refused", message)
        self.assertIn(f"Remove `{script}`", message)
        self.assertTrue(files(signed) == prior)
        self.assertTrue(files(unsigned) == before)
        assets = self.root / "assets"
        assets.mkdir()
        script.rename(assets / script.name)
        self.assertIn("bundle: supply only unsigned", build(*pair)["findings"][0]["message"])
        self.assertTrue(files(signed) == prior)
        self.assertTrue(files(unsigned) == before)
        self.assertFalse(list(ios.glob(".exact-ios-stage-*")))


class SourceSigning(Identity):
    def test_source(self):
        input()  # No host pack for either build.
        app = self.root
        out = app / ".exact/build/ios/device-signed"

        def build(*profiles):
            args = ["build", "ios", "--sdk", "device", "--sign-identity", self.pin, "--json"]
            for profile in profiles:
                args.extend(["--provisioning-profile", profile.name])
            print(json.dumps([str(app), args]), flush=True)
            return json.loads(input())

        def profile(identifier):
            path = app / (identifier + ".mobileprovision")
            allowed = {**self.profile["Entitlements"], dev.APP: PREFIX + "." + identifier}
            path.write_bytes(self.cms(plistlib.dumps(dict(self.profile, Entitlements=allowed))))
            return path

        def verify(bundle, identifier):
            tool("codesign", "--verify", "--strict", bundle)
            grants = plistlib.loads(tool("codesign", "-d", "--entitlements", "-", "--xml", bundle))
            self.assertEqual(grants[dev.APP], PREFIX + "." + identifier)
            return grants

        repo = source.parents[3]
        account = repo / "contract/tests/fixtures/account/app.json"
        shutil.copy(account, app / "app.json")
        shutil.copy(account.with_name("app.contract"), app / "app.contract")
        notebook = json.loads(account.read_text())["app"]["id"]
        wrong = build(self.path)
        self.assertIn(notebook, wrong["findings"][0]["message"])
        self.assertIn(dev.APP, wrong["findings"][0]["message"])
        self.assertFalse(out.parent.exists())
        signed = build(profile(notebook))
        self.assertEqual(signed["verdict"], "pass", signed["findings"])
        bundle = Path(signed["result"]["bundle"])
        self.assertEqual(bundle.parent, out)
        self.assertEqual(verify(bundle, notebook)[GROUPS], [PREFIX + "." + notebook])

        control = repo / "modules/packages/media/tests/record-control"
        for name in ["app.contract", "app.json"]:
            shutil.copy(control / name, app / name)
        voice = json.loads((app / "app.json").read_text())["app"]["id"]
        signed = build(profile(voice), profile(voice + ".widgets"))
        self.assertEqual(signed["verdict"], "pass", signed["findings"])
        bundle = Path(signed["result"]["bundle"])
        self.assertEqual(bundle.parent, out)
        verify(bundle / "PlugIns/ExactWidgets.appex", voice + ".widgets")
        verify(bundle, voice)
        order = (app / "signed-bundles").read_text().splitlines()
        self.assertEqual(order[-2:], ["ExactWidgets.appex", bundle.name])


class LinkedExtensions(Identity):
    def test_signed_link(self):
        app = self.root
        pack, _ = device_pack(app)
        out = app / ".exact/build/ios/device-signed"
        (app / "app.contract").write_text('component Test\n  view\n    text "Test"\n')
        (app / "app.json").write_text(json.dumps({"app": {"id": ID, "name": "Old"}}))
        command = ["build", "ios", "--sdk", "device", "--profile", "direct",
                   "--sign-identity", self.pin, "--device", PHONE, "--json"]

        def build(*args):
            print(json.dumps([str(app), [*command, *args]]), flush=True)
            reply = input()
            for item in [PHONE, self.pin, "widgets.mobileprovision", "share.mobileprovision", "keyboard.mobileprovision"]:
                self.assertNotIn(item, reply)
            return json.loads(reply)

        prior = build("--host-pack", str(pack), "--provisioning-profile", str(self.path))
        self.assertTrue(prior["result"]["signed"], prior["findings"])
        self.assertTrue((out / "Old.app/embedded.mobileprovision").is_file())
        (app / "app.contract").write_text("""routes nav:
  home "/"
  share "/share"
  notfound
component App:
  view:
    text searchParam(top(nav), "score")
""")
        keyboard = app / "Keyboard.appex"
        keyboard.mkdir()
        swift = app / "Keyboard.swift"
        swift.write_text("import UIKit\n@objc(Keys) final class Keys: UIInputViewController {}")
        tool("xcrun", "--sdk", "iphoneos", "swiftc", "-target", "arm64-apple-ios17.0",
             "-application-extension", "-parse-as-library", "-Xlinker", "-e", "-Xlinker",
             "_NSExtensionMain", "-Xlinker", "-no_adhoc_codesign", swift, "-o", keyboard / "Keys")
        (keyboard / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleIdentifier": ID + ".keyboard", "CFBundleExecutable": "Keys",
            "CFBundlePackageType": "XPC!", "CFBundleVersion": "1",
            "NSExtension": {"NSExtensionPointIdentifier": "com.apple.keyboard-service",
                            "NSExtensionPrincipalClass": "Keys"}
        }))
        (app / "app.json").write_text(json.dumps({
            "app": {"id": ID, "name": "Test"},
            "host": {"ios": {"widgetBundle": "Widgets", "minimumOS": "17.0",
                             "extensions": [{"device": keyboard.name, "simulator": "sim/Keyboard.appex"}]}},
            "share_target": {"action": "/share", "params": {"text": "score"}}
        }))
        folder = app / "Widgets"
        folder.mkdir()
        sample = source.parents[1] / "tests/fixtures/widget-bundle/ios/Widgets/Streak.swift"
        (folder / "Streak.swift").write_text(sample.read_text().replace("struct Streak:", "@main struct Streak:"))
        group = "group." + ID + ".share"
        plan = ["build", "ios", "--sdk", "device", "--unsigned", "--plan", "--json"]
        print(json.dumps([str(app), plan]), flush=True)
        planned = json.loads(input())["result"]["app_groups"]
        self.assertEqual(planned, {ID: [group], ID + ".share": [group], ID + ".widgets": [],
                                   ID + ".keyboard": []})
        profiles = {}
        for name in ["keyboard", "widgets", "app", "share"]:
            path = app / (name + ".mobileprovision")
            identifier = ID if name == "app" else ID + "." + name
            allowed = {**self.profile["Entitlements"], dev.APP: PREFIX + "." + identifier}
            if name in ("app", "share"):
                allowed[dev.APP_GROUPS] = [group]
            profiles[name] = dict(self.profile, Entitlements=allowed)
            path.write_bytes(self.cms(plistlib.dumps(profiles[name])))
            command.extend(["--provisioning-profile", path.name])

        bad = dict(profiles["keyboard"], ProvisionedDevices=["OTHER"])
        phone_profile = app / "keyboard.mobileprovision"
        original = phone_profile.read_bytes()
        phone_profile.write_bytes(self.cms(plistlib.dumps(bad)))
        invalid = folder / "Invalid.swift"
        invalid.write_text('#error("profile checks must precede compilation")')
        refused = build()
        invalid.unlink()
        message = refused["findings"][0]["message"]
        self.assertIn(ID + ".keyboard", message)
        self.assertIn("ProvisionedDevices", message)
        self.assertTrue((out / "Old.app").is_dir())
        phone_profile.write_bytes(original)
        result = build()
        self.assertEqual(result["verdict"], "pass", result["findings"])
        self.assertEqual({p.name for p in out.iterdir()}, {"Test.app", "product.json"})
        bundle = out / "Test.app"
        record = json.loads((out / "product.json").read_bytes())
        for data in [result["result"], record]:
            self.assertEqual(Path(data["bundle"]), bundle)
            self.assertTrue(data["signed"])
            self.assertFalse(data["distributable"])
        self.assertEqual(sum(record["ledger"].values()), sum(len(b) for b in files(bundle).values()))
        order = (app / "signed-bundles").read_text().splitlines()
        self.assertLess(order.index(keyboard.name), order.index(bundle.name))
        self.assertFalse((keyboard / "embedded.mobileprovision").exists())
        tool("codesign", "--verify", "--deep", "--strict", bundle)
        for name, path in [("keyboard", bundle / "PlugIns/Keyboard.appex"),
                           ("app", bundle), ("share", bundle / "PlugIns/ExactShare.appex"),
                           ("widgets", bundle / "PlugIns/ExactWidgets.appex")]:
            tool("codesign", "--verify", "--strict", path)
            actual = plistlib.loads(tool("codesign", "-d", "--entitlements", "-", "--xml", path))
            allowed = profiles[name]["Entitlements"]
            self.assertEqual(actual[dev.APP], allowed[dev.APP])
            if name == "keyboard":
                self.assertEqual(actual, {dev.APP: allowed[dev.APP], dev.TEAM: TEAM, TASK: True})
            self.assertEqual(actual.get(dev.APP_GROUPS), allowed.get(dev.APP_GROUPS))
            identifier = plistlib.loads((path / "Info.plist").read_bytes())["CFBundleIdentifier"]
            self.assertEqual(actual.get(dev.APP_GROUPS, []), planned[identifier])
            self.assertEqual((path / "embedded.mobileprovision").read_bytes(),
                             (app / (name + ".mobileprovision")).read_bytes())
        before = files(out)
        bad = dict(profiles["share"], ProvisionedDevices=["OTHER"])
        (app / "share.mobileprovision").write_bytes(self.cms(plistlib.dumps(bad)))
        refused = build()
        self.assertIn(ID + ".share", refused["findings"][0]["message"])
        self.assertIn("ProvisionedDevices", refused["findings"][0]["message"])
        self.assertTrue(files(out) == before)
        self.assertFalse(list(out.parent.glob(".exact-ios-stage-*")))


class Extensions(Identity):
    def test_extensions(self):
        app = self.root / "Test.app"
        path = "PlugIns/ExactWidgets.appex"
        widget = app / path
        widget.mkdir(parents=True)
        wid = ID + ".widgets"
        group = "group." + wid
        required = {**REQUIRED, dev.APP_GROUPS: [group]}
        extension = {dev.APP: dev.PREFIX + wid, dev.TEAM: "$(TeamIdentifier)",
                     TASK: True, dev.APP_GROUPS: [group]}
        for bundle, identifier in [(app, ID), (widget, wid)]:
            info = dict(CFBundleIdentifier=identifier, CFBundleExecutable=bundle.stem,
                        CFBundlePackageType="APPL" if bundle == app else "XPC!", CFBundleVersion="1")
            (bundle / "Info.plist").write_bytes(plistlib.dumps(info))
            compile_ios(bundle / bundle.stem)

        def profile(identifier, groups=None, **changes):
            target = self.root / (identifier + ".mobileprovision")
            allowed = {**self.profile["Entitlements"], dev.APP: PREFIX + "." + identifier,
                       dev.APP_GROUPS: [group] if groups is None else groups}
            profile = {**self.profile, "Entitlements": allowed, **changes}
            target.write_bytes(self.cms(plistlib.dumps(profile)))
            return target

        def prepare(*profiles):
            return dev.prepare(self.root / "out", self.root / "unsigned", profiles,
                               self.pin, required, PHONE, {path: dict(executable=widget.stem, entitlements=extension)})

        order = []

        def local(field, program, *args, **kw):
            if field == "codesign":
                order.append(args[-1])
            return private_tools(self.chain, field, program, *args, **kw)

        with patch.object(dev, "run", local):
            main = profile(ID)
            other = tool("openssl", "req", "-new", "-nodes", "-newkey", "rsa:2048", "-days", "1",
                         "-x509", "-keyout", self.root / "other", "-outform", "der",
                         "-config", self.root / "test.cnf")
            for change, field in [(dict(ProvisionedDevices=["OTHER"]), "ProvisionedDevices"),
                                  (dict(DeveloperCertificates=[other]), "DeveloperCertificates"),
                                  (dict(groups=[]), "App Groups")]:
                with self.subTest(field=field), self.assertRaises(dev.Refusal) as error:
                    prepare(main, profile(wid, **change))
                self.assertIn(wid, error.exception.fix)
                self.assertIn(field, error.exception.fix)
            other_team = {**self.profile["Entitlements"], dev.TEAM: PREFIX,
                          dev.APP: PREFIX + "." + wid, dev.APP_GROUPS: [group]}
            with self.assertRaisesRegex(dev.Refusal, "DeveloperCertificates") as error:
                prepare(main, profile(wid, TeamIdentifier=[PREFIX], Entitlements=other_team))
            self.assertIn(wid, error.exception.fix)
            distinct = {**self.profile["Entitlements"], dev.APP: TEAM + "." + wid,
                        GROUPS: [TEAM + ".*"], dev.APP_GROUPS: [group]}
            different = profile(wid, ApplicationIdentifierPrefix=[TEAM], Entitlements=distinct)
            prepare(main, different)
            with patch.dict(extension, {GROUPS: [dev.PREFIX + ID]}):
                with self.assertRaisesRegex(dev.Refusal, "ApplicationIdentifierPrefix"):
                    prepare(main, different)
            second = profile(wid)
            unknown = profile(ID + ".other")
            for profiles in [(main,), (main, main), (main, self.path), (main, unknown), (main, second, unknown)]:
                with self.assertRaises(dev.Refusal) as error:
                    prepare(*profiles)
                self.assertIn(wid, error.exception.fix)
            # The argument order is immaterial. Swapped IDs in the actual bundles are a fault.
            snapshot = prepare(second, main)
            raw = second.read_bytes()
            second.write_bytes(b"changed after admission")
            a, b = app / "Info.plist", widget / "Info.plist"
            original = a.read_bytes(), b.read_bytes()
            a.write_bytes(original[1])
            b.write_bytes(original[0])
            with self.assertRaises(dev.Refusal) as error:
                dev.sign(app, [], snapshot)
            self.assertIn(f"Expected {ID} in the app, found {wid}.", error.exception.fix)
            self.assertEqual(order, [])
            self.assertFalse(any(app.rglob("embedded.mobileprovision")))
            a.write_bytes(original[0])
            changed = dict(plistlib.loads(original[1]), CFBundleExecutable="Other")
            b.write_bytes(plistlib.dumps(changed))
            with self.assertRaisesRegex(dev.Refusal, "CFBundleExecutable"):
                dev.sign(app, [], snapshot)
            self.assertEqual(order, [])
            b.write_bytes(original[1])
            dev.sign(app, [], snapshot)
            self.assertEqual(order, [widget, app])
            self.assertEqual((widget / "embedded.mobileprovision").read_bytes(), raw)
            self.assertEqual((app / "embedded.mobileprovision").read_bytes(), main.read_bytes())
            for bundle, expected in [(widget, extension), (app, required)]:
                tool("codesign", "--verify", "--strict", bundle)
                actual = tool("codesign", "-d", "--entitlements", "-", "--xml", bundle)
                grants = json.loads(json.dumps(expected).replace(dev.PREFIX, PREFIX + "."))
                self.assertEqual(plistlib.loads(actual), {**grants, dev.TEAM: TEAM})


class Signing(Identity):
    def test_mac_profile(self):
        app = "com.apple.application-identifier"
        allowed = {app: PREFIX + ".*", dev.TEAM: TEAM, SIGN_IN: ["Default"], DOMAIN: "*"}
        profile = dict(self.profile, Platform=["OSX"], Entitlements=allowed)
        profile_path = self.root / "Mac.provisionprofile"
        contents = self.root / "Mac.app/Contents"
        contents.mkdir(parents=True)
        plan = self.root / "plan.plist"
        required = {SIGN_IN: ["Default"]}
        embedded = contents / "embedded.provisionprofile"

        def prepare(mac_tools=partial(private_tools, self.chain), **changes):
            plan.write_bytes(plistlib.dumps(required))
            raw = self.cms(plistlib.dumps(dict(profile, **changes)))
            profile_path.write_bytes(raw)
            with patch.object(dev, "run", mac_tools):
                selector = dev.mac_profile(profile_path, self.pin, ID, plan, contents)
            self.assertEqual(selector, self.sha1.upper())
            self.assertEqual(embedded.read_bytes(), raw)
            self.assertEqual(plistlib.loads(plan.read_bytes()),
                             {**required, app: PREFIX + "." + ID, dev.TEAM: TEAM})

        for field, change in [
            ("ExpirationDate", dict(ExpirationDate=self.now)),
            ("certificate.OU", dict(TeamIdentifier=[PREFIX], Entitlements={**allowed, dev.TEAM: PREFIX})),
            ("DeveloperCertificates", dict(DeveloperCertificates=[])),
            (SIGN_IN, dict(Entitlements={app: PREFIX + ".*", dev.TEAM: TEAM})),
            (app, dict(Entitlements={**allowed, app: PREFIX + ".wrong"})),
            ("Platform", dict(Platform=["iOS"])),
        ]:
            with self.subTest(field=field), self.assertRaisesRegex(dev.Refusal, field):
                prepare(**change)
            self.assertFalse(embedded.exists())
        container = ["iCloud." + ID]
        domain = ["webcredentials:example.org"]
        for key, request, grant, denied in [
            (SIGN_IN, ["Default"], ["Default"], ["*"]),
            (SIGN_IN, ["Default"], ["Default"], "Default"),
            (dev.SERVICES, ["CloudKit"], ["CloudKit"], ["CloudDocuments"]),
            (dev.SERVICES, ["CloudDocuments"], ["CloudDocuments"], ["CloudKit"]),
            (dev.ENVIRONMENT, "Production", ["Production"], ["Development"]),
            (dev.CONTAINERS, container, ["iCloud.org.example.*"], ["iCloud.other"]),
            (dev.UBIQUITY, container, container, ["iCloud.other"]),
            (dev.APP_GROUPS, ["group.test"], ["group.test"], ["group.*"]),
            (dev.APP_GROUPS, ["group.test"], ["group.test"], "group.test"),
            (dev.APP_GROUPS, [TEAM + ".notes"], [], [PREFIX + ".notes"]),
            (DOMAIN, domain, domain, ["webcredentials:example.org*"]),
        ]:
            with self.subTest(key=key, grant=grant):
                required = {key: request}
                prepare(Entitlements={**allowed, key: grant})
                embedded.unlink()
                if key == dev.APP_GROUPS and not grant:
                    required = {key: denied}
                with self.assertRaisesRegex(dev.Refusal, key):
                    prepare(Entitlements={**allowed, key: denied})
        required = {}
        for kind in ["Apple Development", "Developer ID Application",
                     "Apple Distribution", "3rd Party Mac Developer Application"]:
            with self.subTest(kind=kind):
                def certificate(field, *args, **kwargs):
                    result = private_tools(self.chain, field, *args, **kwargs)
                    if field in ("certificate", "Keychain"):
                        return result.replace(b"Apple Development:", kind.encode() + b":")
                    return result

                prepare(certificate)
                with patch.object(dev, "run", certificate):
                    name = NAME.replace("Apple Development", kind)
                    for pin, source in [(self.pin, profile_path), (self.sha1, None),
                                        (name, profile_path), (kind, None)]:
                        selector, developer_id = dev.mac_identity(pin, source)
                        self.assertEqual(selector.upper(), self.sha1.upper())
                        self.assertEqual(developer_id, kind == "Developer ID Application")
                    with self.assertRaisesRegex(dev.Refusal, "Keychain identity"):
                        dev.mac_identity("absent", None)
                embedded.unlink()
                with self.assertRaisesRegex(dev.Refusal, "certificate.OU"):
                    prepare(certificate, TeamIdentifier=[PREFIX],
                            Entitlements={**allowed, dev.TEAM: PREFIX})
                required = {"com.apple.security." + key: True for key in
                            ["app-sandbox", "network.client", "network.server",
                             "files.user-selected.read-write"]}
                with self.assertRaisesRegex(dev.Refusal, "store profile"):
                    prepare(certificate)
                with patch.dict(profile):
                    del profile["ProvisionedDevices"]
                    if kind in ("Apple Development", "Developer ID Application"):
                        with self.assertRaisesRegex(dev.Refusal, "certificate.CN"):
                            prepare(certificate)
                    else:
                        prepare(certificate)
                        embedded.unlink()
                required = {}
        required = {SIGN_IN: ["Default"], dev.APP_GROUPS: [TEAM + ".notes"],
                    "com.apple.security.device.camera": True,
                    "com.apple.security.device.audio-input": True}
        prepare()

        binary = contents / "MacOS/Test"
        binary.parent.mkdir()
        tool("xcrun", "--sdk", "macosx", "clang", "-x", "c", "-", "-o", binary,
             data=b"int main(void) {return 0;}")
        info = dict(CFBundleIdentifier=ID, CFBundleExecutable="Test", CFBundlePackageType="APPL")
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        tool("codesign", "--force", "--keychain", self.chain, "--sign", self.sha1,
             "--options", "runtime", "--timestamp=none", "--entitlements", plan, contents.parent)
        tool("codesign", "--verify", "--deep", "--strict", contents.parent)
        actual = tool("codesign", "-d", "--entitlements", "-", "--xml", contents.parent)
        self.assertEqual(plistlib.loads(actual), plistlib.loads(plan.read_bytes()))

    def test_cli(self):
        unsigned = self.root / "external"
        signed = app_dir / ".exact/build/ios/device-signed"
        signed.mkdir(parents=True)
        (signed / "product.json").write_text('{"signed":true}')
        (signed / "old").write_bytes(b"old output")

        def build(*args):
            result = subprocess.run([exact, "build", "ios", "--sdk", "device", "--host-pack", pack,
                                     "--json", *args], cwd=app_dir, capture_output=True)
            for secret in (NAME, PHONE, self.pin, str(self.path)):
                self.assertFalse(secret.encode() in result.stdout + result.stderr)
            return json.loads(result.stdout)

        self.assertEqual(build("--unsigned", "--out", unsigned)["verdict"], "pass")
        prior = files(unsigned), files(signed)
        pair = ["--device", PHONE, "--sign-identity", self.pin, "--provisioning-profile", self.path]
        for args, field in [([], dev.APP), (["--bundle-id", ID], "Keychain identity"),
                            (["--out", unsigned], "--out"), (["--out", signed.parent / "device"], "--out")]:
            result = build(*pair, *args)
            self.assertEqual(result["exit_code"], 3)
            self.assertIn(field, result["findings"][0]["message"])
            self.assertEqual(prior, (files(unsigned), files(signed)))
            self.assertFalse(list(signed.parent.glob(".exact-ios-stage-*")))

        module = app_dir / "modules/probe"
        (module / "ios").mkdir(parents=True)
        (module / "ios/Probe.swift").write_text("// provider")
        (module / "module.contract").write_text("module:\n  requires signin.apple\n  async read() -> string\n")
        (app_dir / "app.json").write_text(json.dumps({
            "app": {"name": "Test", "id": ID}, "grants": ["signin.apple"], "packages": ["local/probe"]
        }))
        (app_dir / "app.contract").write_text("""use read from "local/probe"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
""")
        grants = self.profile["Entitlements"].copy()
        del grants[SIGN_IN]
        missing = self.root / "missing.mobileprovision"
        missing.write_bytes(self.cms(plistlib.dumps(dict(self.profile, Entitlements=grants))))
        finding = build("--sign-identity", self.pin, "--provisioning-profile", missing)["findings"][0]
        self.assertIn("Enable Sign in with Apple for the App ID. Regenerate the development "
                      f'provisioning profile with {SIGN_IN} = ["Default"] and build again. '
                      "Use --unsigned if this build does not need to sign in.", finding["message"])
        self.assertEqual(finding["fixes"][0]["action"]["argv"], ["exact", "build", "ios", "--unsigned"])
        self.assertEqual(prior, (files(unsigned), files(signed)))

    def test_snapshot(self):
        self.assertTrue(dev.read_profile(self.path) == (self.path.read_bytes(), self.profile))
        binary = self.root / "binary"
        binary.write_bytes(self.cms(plistlib.dumps(self.profile, fmt=plistlib.FMT_BINARY)))
        self.assertTrue(dev.read_profile(binary) == (binary.read_bytes(), self.profile))
        link = self.root / "link"
        link.symlink_to(self.path)
        for path in [link, self.root, self.root / "missing"]:
            with self.assertRaisesRegex(dev.Refusal, "profile file"):
                dev.read_profile(path)
        bad = self.root / "invalid"
        for data, field in [(b"x" * (dev.LIMIT + 1), "size"), (b"broken", "CMS"),
                            (self.cms(b"invalid"), "plist")]:
            bad.write_bytes(data)
            with self.assertRaisesRegex(dev.Refusal, field):
                dev.read_profile(bad)
        xml = plistlib.dumps(self.profile)
        declaration = xml.splitlines()[1]
        self.assertTrue(declaration.startswith(b"<!DOCTYPE plist PUBLIC "))
        plain = self.root / "plain"
        plain.write_bytes(self.cms(xml.replace(declaration, b"")))
        self.assertTrue(dev.read_profile(plain) == (plain.read_bytes(), self.profile))
        for replacement in [
            declaration[:-1] + b" []>",
            declaration[:-1] + b' [<!ENTITY x "value">]>',
            declaration[:-1] + b' [<!ENTITY x SYSTEM "file:///missing">]>',
            declaration.replace(b"Apple", b"Other"),
            declaration.replace(b"www.apple.com", b"example.org"),
            declaration.replace(b"plist PUBLIC", b"other PUBLIC"),
        ]:
            bad.write_bytes(self.cms(xml.replace(declaration, replacement)))
            with self.assertRaisesRegex(dev.Refusal, "profile DTD"):
                dev.read_profile(bad)
        bad.write_bytes(self.cms(xml.replace(b"Test</string>", b"&missing;</string>")))
        with self.assertRaisesRegex(dev.Refusal, "profile entity"):
            dev.read_profile(bad)

    def test_admission(self):
        for key, value in [
            ("Platform", ["macOS"]), ("Platform", "iOS"), ("CreationDate", self.now + datetime.timedelta(1)),
            ("ExpirationDate", self.now), ("ProvisionedDevices", None), ("ProvisionedDevices", []),
            ("ProvisionedDevices", ["OTHER"]), ("ProvisionsAllDevices", True),
            ("ApplicationIdentifierPrefix", []), ("TeamIdentifier", [TEAM, PREFIX]),
        ]:
            with self.assertRaisesRegex(dev.Refusal, key):
                dev.grants({**self.profile, key: value}, REQUIRED, PHONE, self.now)
        for key, value in [(TASK, False), (TASK, 1), (dev.TEAM, PREFIX), (dev.APP, TEAM + ".*"),
                           (dev.APP, PREFIX + ".org.other.*"), (dev.APP, "*"),
                           (GROUPS, [TEAM + ".*"]), (GROUPS, "*"), (DOMAIN, ["example.org"]),
                           (DOMAIN, {"unknown": True}), (DOMAIN, ["*", 1]),
                           (SIGN_IN, "Default"), (SIGN_IN, ["*"]), (SIGN_IN, [])]:
            for replacement in [{key: value}, {}]:
                allowed = self.profile["Entitlements"].copy()
                del allowed[key]
                with self.assertRaisesRegex(dev.Refusal, key):
                    dev.grants(dict(self.profile, Entitlements={**allowed, **replacement}),
                               REQUIRED, None, self.now)
        icloud = {dev.SERVICES: ["CloudKit"], dev.CONTAINERS: ["iCloud.org.example.shared"],
                  dev.ENVIRONMENT: "Development"}
        profile = {**self.profile["Entitlements"], dev.SERVICES: "*",
                   dev.CONTAINERS: ["iCloud.org.example.other", "iCloud.org.example.shared"],
                   dev.ENVIRONMENT: ["Production", "Development"]}
        required = {**REQUIRED, **icloud}
        result = dev.grants(dict(self.profile, Entitlements=profile), required, None, self.now)
        self.assertEqual({key: result[key] for key in icloud}, icloud)
        for key, values in ((dev.SERVICES, ["CloudDocuments"]), (dev.CONTAINERS, ["iCloud.org.example"]),
                            (dev.ENVIRONMENT, "Production")):
            for value in (values, None):
                with self.assertRaisesRegex(dev.Refusal, key) as refused:
                    dev.grants(dict(self.profile, Entitlements={**profile, key: value}), required, None, self.now)
                self.assertIn("iCloud.org.example.shared", refused.exception.fix)
        other = "com.apple.developer.icloud-other"
        wide = dict(self.profile, Entitlements={**profile, **dict.fromkeys((*icloud, other), "*")})
        for key, value in ((dev.SERVICES, []), (dev.CONTAINERS, []), (dev.CONTAINERS, None),
                           (dev.ENVIRONMENT, ""), (dev.ENVIRONMENT, "Production"), (other, ["CloudKit"])):
            with self.subTest(key=key, value=value), self.assertRaisesRegex(dev.Refusal, key):
                dev.grants(wide, {**required, key: value}, None, self.now)
        with self.assertRaisesRegex(dev.Refusal, dev.CONTAINERS):
            dev.grants(wide, {k: v for k, v in required.items() if k != dev.CONTAINERS}, None, self.now)
        # iCloud Documents, beside CloudKit in another container.
        books = "iCloud.org.example.books"
        both = {**icloud, dev.SERVICES: ["CloudDocuments", "CloudKit"],
                dev.CONTAINERS: [books, "iCloud.org.example.shared"], dev.UBIQUITY: [books]}
        profile = {**profile, dev.CONTAINERS: both[dev.CONTAINERS], dev.UBIQUITY: [books]}
        required = {**REQUIRED, **both}
        result = dev.grants(dict(self.profile, Entitlements=profile), required, None, self.now)
        self.assertEqual({key: result[key] for key in both}, both)
        for key, value in ((dev.SERVICES, ["CloudKit"]), (dev.CONTAINERS, ["iCloud.org.example.shared"]),
                           (dev.UBIQUITY, ["iCloud.org.example.shared"]), (dev.UBIQUITY, None)):
            with self.subTest(key=key, value=value), self.assertRaisesRegex(dev.Refusal, key) as refused:
                dev.grants(dict(self.profile, Entitlements={**profile, key: value}), required, None, self.now)
            self.assertIn("Turn on iCloud for the App ID", refused.exception.fix)
            self.assertIn(books, refused.exception.fix)
        shared = ["group.org.example.shared", "group.org.example.files"]
        required = {**REQUIRED, dev.APP_GROUPS: shared}
        for allowed, accepted in ((["group.other", *reversed(shared)], True), (shared[:1], False),
                                  (["group.*"], False), (shared[0], False), (None, False)):
            entitlements = {**self.profile["Entitlements"], dev.APP_GROUPS: allowed}
            profile = dict(self.profile, Entitlements=entitlements)
            with self.subTest(allowed=allowed):
                if accepted:
                    self.assertEqual(dev.grants(profile, required, None, self.now)[dev.APP_GROUPS], shared)
                    continue
                with self.assertRaisesRegex(dev.Refusal, dev.APP_GROUPS) as refused:
                    dev.grants(profile, required, None, self.now)
                self.assertIn(shared[1], refused.exception.fix)
        for suffix, capability in (("extended-virtual-addressing", "Extended Virtual Addressing"),
                                   ("increased-memory-limit", "Increased Memory Limit")):
            key = "com.apple.developer.kernel." + suffix
            required = {**REQUIRED, key: True}
            for allowed in (True, False, None, 1):
                profile = dict(self.profile, Entitlements={**self.profile["Entitlements"], key: allowed})
                if allowed is True:
                    self.assertIs(dev.grants(profile, required, None, self.now)[key], True)
                else:
                    with self.assertRaisesRegex(dev.Refusal, key) as refused:
                        dev.grants(profile, required, None, self.now)
                    self.assertIn(capability, refused.exception.fix)
        required = {**REQUIRED, PRIVATE_CLOUD: True}
        for allowed in (None, False, 1):
            with patch.dict(self.profile["Entitlements"], {PRIVATE_CLOUD: allowed}):
                with self.assertRaisesRegex(dev.Refusal, PRIVATE_CLOUD) as refused:
                    dev.grants(self.profile, required, None, self.now)
                self.assertIn("Private Cloud Compute", refused.exception.fix)
        required = {**REQUIRED, dev.MAIL_CLIENT: True}
        for allowed in (True, False, None, "true"):
            entitlements = {**self.profile["Entitlements"], dev.MAIL_CLIENT: allowed}
            profile = dict(self.profile, Entitlements=entitlements)
            with self.subTest(allowed=allowed):
                if allowed is True:
                    self.assertIs(dev.grants(profile, required, None, self.now)[dev.MAIL_CLIENT], True)
                    continue
                with self.assertRaisesRegex(dev.Refusal, dev.MAIL_CLIENT) as refused:
                    dev.grants(profile, required, None, self.now)
                self.assertIn("Apple grants this entitlement on request", refused.exception.fix)
        push = "aps-environment"
        required = {**REQUIRED, push: "development"}
        self.assertEqual(dev.grants(self.profile, required, None, self.now)[push], "development")
        for requested, granted in [("development", "production"), ("development", None),
                                   ("production", "production")]:
            allowed = {**self.profile["Entitlements"], push: granted}
            with self.assertRaisesRegex(dev.Refusal, push):
                dev.grants(dict(self.profile, Entitlements=allowed),
                           {**REQUIRED, push: requested}, None, self.now)

    def test_leaf(self):
        # Only the test admits a self-signed leaf from this private keychain.
        listing = tool("security", "find-identity", "-p", "codesigning", self.chain)
        original = dev.run
        with patch.object(dev, "run", lambda field, *a, **kw:
                          listing if field == "Keychain" else original(field, *a, **kw)):
            for identity in [self.sha1, self.pin.upper(), NAME]:
                self.assertEqual(dev.select(self.profile, identity, TEAM, self.now),
                                 self.profile["DeveloperCertificates"][0])
            for identity, team, offset, field in [
                ("0" * 40, TEAM, 0, "DeveloperCertificates"), (NAME[:-1], TEAM, 0, "name"),
                (self.pin, PREFIX, 0, "OU"), (self.pin, TEAM, -1, "notBefore"),
                (self.pin, TEAM, 2, "notAfter")
            ]:
                with self.assertRaisesRegex(dev.Refusal, field):
                    dev.select(self.profile, identity, team, self.now + datetime.timedelta(days=offset))
            with self.assertRaisesRegex(dev.Refusal, "DeveloperCertificates"):
                dev.select(dict(self.profile, DeveloperCertificates=self.profile["DeveloperCertificates"] * 2),
                           self.pin, TEAM, self.now)

        def distribution(field, *args, **kw):
            if field == "Keychain":
                return listing
            return original(field, *args, **kw).replace(b"Apple Development:", b"Apple Distribution:")

        with patch.object(dev, "run", distribution), self.assertRaisesRegex(dev.Refusal, "certificate.CN"):
            dev.select(self.profile, self.pin, TEAM, self.now)
        for identities, name, field in [(listing * 2, NAME, "name"), (b"", self.pin, "Keychain identity")]:
            with patch.object(dev, "run", lambda key, *a, **kw:
                              identities if key == "Keychain" else original(key, *a, **kw)):
                with self.assertRaisesRegex(dev.Refusal, field):
                    dev.select(self.profile, name, TEAM, self.now)

    def test_inside_out(self):
        order = []
        mutation = None

        def local(field, program, *args, **kw):
            self.assertNotIn("--deep", args)
            if field == "codesign":
                if mutation == field and args[-1] == app:
                    raise dev.Refusal(field)
                order.append(args[-1].name)
            data = private_tools(self.chain, field, program, *args, **kw)
            if field == mutation == "framework entitlements":
                return plistlib.dumps({TASK: True})
            if field == mutation == "certificate readback":
                Path(args[1].split("=")[1] + "0").write_bytes(b"wrong")
            if field == "entitlements readback":
                if mutation == field:
                    return plistlib.dumps({})
                if mutation == "embedded.mobileprovision":
                    (app / mutation).write_bytes(b"wrong")
            return data

        with patch.object(dev, "run", local):
            background = HEALTH + ".background-delivery"
            capabilities = {HEALTH: True, background: True, PRIVATE_CLOUD: True,
                            "com.apple.developer.kernel.extended-virtual-addressing": True,
                            "com.apple.developer.kernel.increased-memory-limit": True,
                            dev.SERVICES: ["CloudKit"], dev.CONTAINERS: ["iCloud." + ID],
                            dev.ENVIRONMENT: "Development"}
            required = {**REQUIRED, **capabilities}
            for refused, allowed in ((HEALTH, None), (HEALTH, False), (HEALTH, 1), (background, None),
                                     (background, 1), (None, True)):
                profile = self.root / "health.mobileprovision"
                permits = capabilities.copy()
                if refused:
                    permits[refused] = allowed
                permits = {key: value for key, value in permits.items() if value is not None}
                with patch.dict(self.profile["Entitlements"], permits):
                    profile.write_bytes(self.cms(plistlib.dumps(self.profile)))
                # A missing purpose during linking must still precede a HealthKit refusal.
                snapshot = dev.prepare(self.root / "new", self.root / "unsigned", [profile],
                                       self.pin, required, PHONE.lower(), {})
                if refused:
                    with self.assertRaisesRegex(dev.Refusal, refused + "$"):
                        dev.sign(self.root / "unlinked", [], snapshot)
            self.assertEqual(snapshot["bundles"][""]["entitlements"], {**required, dev.APP: PREFIX + "." + ID,
                             dev.TEAM: TEAM, GROUPS: [PREFIX + "." + ID]})
            template = self.root / "Test.app"
            framework = template / "Frameworks/Kit.framework"
            framework.mkdir(parents=True)
            for bundle, kind, options in [(template, "APPL", []), (framework, "FMWK", ["-dynamiclib"])]:
                info = dict(CFBundleIdentifier=ID, CFBundleExecutable=bundle.stem,
                            CFBundlePackageType=kind, CFBundleVersion="1")
                (bundle / "Info.plist").write_bytes(plistlib.dumps(info))
                compile_ios(bundle / bundle.stem, *options)
            paths = [framework.relative_to(template)]
            for mutation in [None, "codesign", "framework entitlements", "certificate readback",
                             "entitlements readback", "embedded.mobileprovision"]:
                with tempfile.TemporaryDirectory(dir=self.root) as stage:
                    app = shutil.copytree(template, Path(stage) / "Test.app")
                    order.clear()
                    if mutation:
                        with self.assertRaisesRegex(dev.Refusal, mutation):
                            dev.sign(app, paths, snapshot)
                    else:
                        dev.sign(app, paths, snapshot)
                        self.assertEqual(order, ["Kit.framework", "Test.app"])
                        self.assertEqual((app / "embedded.mobileprovision").read_bytes(), profile.read_bytes())


class Domains(Identity):
    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.binary = cls.root / "device"
        compile_ios(cls.binary)

    def make_app(self, parent):
        app = parent / "Test.app"
        app.mkdir(parents=True)
        info = dict(CFBundleIdentifier=ID, CFBundleExecutable="Test", CFBundlePackageType="APPL")
        (app / "Info.plist").write_bytes(plistlib.dumps(info))
        shutil.copy2(self.binary, app / "Test")
        return app

    def assert_signed(self, app, expected):
        tool("codesign", "--verify", "--strict", app)
        read = partial(tool, "codesign", "-d", "--entitlements", "-")
        self.assertEqual(plistlib.loads(read("--xml", app)), expected)
        der = read("--der", app)
        self.assertEqual(plistlib.loads(tool("derq", "query", "--xml", data=der)), expected)

    def test_simulator(self):
        expected = {DOMAIN: domains}
        self.assertEqual(plistlib.loads(inputs["simulator"].encode()), expected)
        binary = self.root / "simulator"
        tool("xcrun", "--sdk", "iphonesimulator", "clang", "-x", "c", "-arch", "arm64",
             "-mios-simulator-version-min=17", *inputs["link"], "-", "-o", binary,
             data=b"int main(void) {return 0;}")
        tool("codesign", "--force", "--sign", "-", binary)
        self.assertFalse(tool("codesign", "-d", "--entitlements", "-", "--xml", binary))
        headers = tool("xcrun", "otool", "-l", binary).decode()
        image = binary.read_bytes()
        for name in ("__entitlements", "__ents_der"):
            section = re.search(rf"sectname {name}\s+segname __TEXT\s+addr \S+\s+size (\S+)\s+offset (\d+)", headers)
            self.assertIsNotNone(section, name)
            size, offset = (int(value, 0) for value in section.groups())
            data = image[offset:offset + size]
            if name == "__ents_der":
                data = tool("derq", "query", "--xml", data=data)
            self.assertEqual(plistlib.loads(data), expected)

    def test_device(self):
        app = self.make_app(self.root)
        with patch.object(dev, "run", partial(private_tools, self.chain)):
            snapshot = dev.prepare(self.root / "signed", self.root / "unsigned", [self.path],
                                   self.pin, inputs["device"], PHONE, {})
            dev.sign(app, [], snapshot)
        self.assert_signed(app, {dev.APP: PREFIX + "." + ID, dev.TEAM: TEAM, TASK: True, DOMAIN: domains})
        for allowed in (None, domains[:1], ["*", 1]):
            with patch.dict(self.profile["Entitlements"], {DOMAIN: allowed}), \
                 self.assertRaises(dev.Refusal) as failure:
                dev.grants(self.profile, inputs["device"], PHONE, self.now)
            self.assertIn("Enable Associated Domains", failure.exception.fix)

    def test_store(self):
        sys.path.insert(0, str(source.parents[3] / "toolchain"))
        import mobile_release as release

        self.assertEqual(plistlib.loads(inputs["release"].encode()), {DOMAIN: domains})
        src, worker = self.root / "source", self.root / "worker"
        src.mkdir()
        (src / "app.contract").write_text('component Test:\n  view:\n    text "Test"\n')
        archive = worker / "App.xcarchive"
        app = self.make_app(archive / "Products/Applications")
        (archive / "Info.plist").write_bytes(plistlib.dumps({"ApplicationProperties": {}}))
        meta = dict(id=ID, name="Test", product="ios", platform="ios", version="1", build="1",
                    compiler="a" * 40, plan="b" * 64, rehearsal=False,
                    native=self.profile["UUID"])
        meta[GROUPS] = []
        expected = {dev.APP: TEAM + "." + ID, dev.TEAM: TEAM, TASK: False, DOMAIN: domains}
        permissions = {**expected, DOMAIN: "*"}
        profile = dict(self.profile, Entitlements=permissions)
        del profile["ProvisionedDevices"]
        env = dict(EXACT_APPLE_TEAM=TEAM, EXACT_APPLE_PROFILE=profile["UUID"], EXACT_STORE_CERT_SHA256=self.pin)

        def approve(value):
            with patch.dict(inputs["manifest"]["host"]["ios"], associatedDomains=value):
                (src / "app.json").write_bytes(release.encode(inputs["manifest"]))
            receipt = release.seal(worker, dict(meta, source=release.source_id(src)))
            return release.approve(src, worker, receipt, "ios", "", "")

        with patch.dict(release.os.environ, env, clear=True):
            for empty in (False, True, []):
                self.assertNotIn(DOMAIN, release.profile_grants(profile, approve(empty)))
                (worker / "input.json").unlink()
            approved = approve(domains)
            for allowed in ("*", ["*"], domains + ["applinks:other.example"]):
                with patch.dict(permissions, {DOMAIN: allowed}):
                    self.assertEqual(release.profile_grants(profile, approved), expected)
            for allowed in (None, domains[:1], ["*", 1]):
                with patch.dict(permissions, {DOMAIN: allowed}), \
                     self.assertRaisesRegex(ValueError, "Enable Associated Domains"):
                    release.profile_grants(profile, approved)
            path = self.root / "store.mobileprovision"
            path.write_bytes(self.cms(plistlib.dumps(profile)))
            identity = path, profile, release.profile_grants(profile, approved), self.sha1, NAME
            with patch.object(release, "apple_identity", return_value=identity), \
                 patch.object(release, "run", side_effect=lambda cmd, *args, **kw:
                              tool(cmd, "--keychain", self.chain, *args) if cmd == "codesign"
                              else tool(cmd, *args)):
                release.sign_archive(archive, approved, self.root)
            self.assert_signed(app, expected)
            for product in ("ios", "ios-archive"):
                with patch.dict(approved, product=product), patch.object(release, "check_distribution_leaf"):
                    release.distribution(app, approved)
                    with patch.dict(approved, associated_domains=domains[:1]), \
                         self.assertRaisesRegex(ValueError, DOMAIN):
                        release.distribution(app, approved)


if __name__ == "__main__":
    if sys.argv[1] == "sign":
        chain = Path(sys.argv[2])
        def signing_step(field, program, *args, **kw):
            result = private_tools(chain, field, program, *args, **kw)
            if field == "codesign":
                with (chain.parent / "signed-bundles").open("a") as log:
                    print(args[-1].name, file=log)
            return result
        with patch.object(dev, "run", signing_step):
            dev.main()
        sys.exit()
    if sys.argv[1] == "mac":
        suite = "MacHandoff"
    elif sys.argv[1] == "domains":
        inputs = json.loads(sys.argv[2])
        domains = inputs["manifest"]["host"]["ios"]["associatedDomains"]
        suite = "Domains"
    elif sys.argv[1] == "source":
        suite = "SourceSigning"
    elif sys.argv[1] == "link":
        suite = "LinkedExtensions"
    elif sys.argv[1] == "extensions":
        suite = "Extensions"
    elif sys.argv[1] == "publish":
        suite = "Publication"
    else:
        exact, app_dir, pack = map(Path, sys.argv[1:])
        suite = "Signing"
    unittest.main(argv=[sys.argv[0], suite], verbosity=2)
