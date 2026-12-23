#!/usr/bin/python3
"""Tests for packaging/fondly-portal.

Run: dbus-run-session -- /usr/bin/python3 scripts/test_fondly_portal.py

Each test starts the bridge on the private session bus, with a stub picker
(`FONDLY_BIN`) in place of the real Fondly, and a fake GTK backend where the
fallback path is involved. No window is opened and nothing on the desktop is
touched. Fixtures live in throw-away temporary folders.
"""

from __future__ import annotations

import importlib.machinery
import importlib.util
import itertools
import json
import mimetypes
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path

import dbus

REPO = Path(__file__).resolve().parent.parent
BRIDGE = REPO / "packaging" / "fondly-portal"
OBJECT_PATH = "/org/freedesktop/portal/desktop"
FILE_CHOOSER_IFACE = "org.freedesktop.impl.portal.FileChooser"
REQUEST_IFACE = "org.freedesktop.impl.portal.Request"

STUB_PICKER = """#!/usr/bin/python3
import json, os, sys, time

with open(os.environ["FONDLY_STUB_SPEC"], encoding="utf-8") as handle:
    spec = json.load(handle)

arguments = sys.argv[1:]
log_path = os.environ.get("FONDLY_STUB_LOG")


def log(entry):
    if not log_path:
        return
    with open(log_path, "a", encoding="utf-8") as handle:
        handle.write(json.dumps(entry) + "\\n")


log({"argv": arguments})
time.sleep(float(spec.get("sleep", 0)))
mode = spec.get("mode", "accept")
if mode == "cancel":
    log({"finished": arguments})
    sys.exit(0)
if mode == "crash":
    log({"finished": arguments})
    sys.exit(3)
if "--out" not in arguments:
    sys.exit(2)
out = arguments[arguments.index("--out") + 1]
data = (str(spec.get("filter", "-")) + "\\n").encode("utf-8")
for path in spec.get("paths", []):
    data += str(path).encode("utf-8") + b"\\0"
with open(out + ".tmp", "wb") as handle:
    handle.write(data)
os.rename(out + ".tmp", out)
log({"finished": arguments})
"""

FAKE_GTK = """#!/usr/bin/python3
import json, os, sys

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

BUS_NAME = "org.freedesktop.impl.portal.desktop.gtk"
FILE_CHOOSER = "org.freedesktop.impl.portal.FileChooser"
REQUEST = "org.freedesktop.impl.portal.Request"
OBJECT_PATH = "/org/freedesktop/portal/desktop"
LOG = os.environ["FAKE_GTK_LOG"]
URIS = json.loads(os.environ.get("FAKE_GTK_URIS", "[]"))
DELAY = float(os.environ.get("FAKE_GTK_DELAY", "0"))
RESPONSE = int(os.environ.get("FAKE_GTK_RESPONSE", "0"))
FAIL = os.environ.get("FAKE_GTK_FAIL") == "1"

REQUESTS = []


def record(entry):
    with open(LOG, "a", encoding="utf-8") as handle:
        handle.write(json.dumps(entry) + "\\n")


def plain(value):
    if isinstance(value, dict):
        return {str(key): plain(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [plain(item) for item in value]
    if isinstance(value, (bytes, bytearray)) or type(value).__name__ == "ByteArray":
        return bytes(value).decode("utf-8", "replace")
    if isinstance(value, bool):
        return value
    if isinstance(value, int):
        return int(value)
    if isinstance(value, str):
        return str(value)
    return repr(value)


class FakeRequest(dbus.service.Object):
    def __init__(self, bus, path):
        super().__init__(bus, path)
        self.pick_path = path

    @dbus.service.method(REQUEST, in_signature="", out_signature="")
    def Close(self):
        record({"close": self.pick_path})
        self.remove_from_connection()


class FakeChooser(dbus.service.Object):
    def __init__(self, bus, bus_name):
        super().__init__(bus_name=bus_name, object_path=OBJECT_PATH)
        self.bus = bus

    def answer(self, method, handle, app_id, parent_window, title, options, reply_callback, error_callback):
        record(
            {
                "method": method,
                "handle": str(handle),
                "app_id": str(app_id),
                "parent_window": str(parent_window),
                "title": str(title),
                "options": plain(options),
            }
        )
        if FAIL:
            raise dbus.exceptions.DBusException(
                "the fake gtk backend is broken", name="org.freedesktop.DBus.Error.Failed"
            )
        REQUESTS.append(FakeRequest(self.bus, str(handle)))

        def respond():
            reply_callback(
                dbus.UInt32(RESPONSE),
                dbus.Dictionary({"uris": dbus.Array(URIS, signature="s")}, signature="sv"),
            )
            return False

        GLib.timeout_add(int(DELAY * 1000) or 1, respond)

    @dbus.service.method(
        FILE_CHOOSER, in_signature="osssa{sv}", out_signature="ua{sv}",
        async_callbacks=("reply_callback", "error_callback"),
    )
    def OpenFile(self, handle, app_id, parent_window, title, options, reply_callback, error_callback):
        self.answer("OpenFile", handle, app_id, parent_window, title, options, reply_callback, error_callback)

    @dbus.service.method(
        FILE_CHOOSER, in_signature="osssa{sv}", out_signature="ua{sv}",
        async_callbacks=("reply_callback", "error_callback"),
    )
    def SaveFile(self, handle, app_id, parent_window, title, options, reply_callback, error_callback):
        self.answer("SaveFile", handle, app_id, parent_window, title, options, reply_callback, error_callback)

    @dbus.service.method(
        FILE_CHOOSER, in_signature="osssa{sv}", out_signature="ua{sv}",
        async_callbacks=("reply_callback", "error_callback"),
    )
    def SaveFiles(self, handle, app_id, parent_window, title, options, reply_callback, error_callback):
        self.answer("SaveFiles", handle, app_id, parent_window, title, options, reply_callback, error_callback)


dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName(BUS_NAME, bus)
FakeChooser(bus, name)
record({"ready": BUS_NAME})
GLib.MainLoop().run()
"""


def load_bridge():
    loader = importlib.machinery.SourceFileLoader("fondly_portal", str(BRIDGE))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


def byte_path(path):
    return dbus.ByteArray(str(path).encode("utf-8") + b"\0")


def options(**values):
    return dbus.Dictionary(values, signature="sv")


def filters(entries):
    return dbus.Array(
        [
            dbus.Struct(
                (
                    dbus.String(label),
                    dbus.Array(
                        [
                            dbus.Struct((dbus.UInt32(kind), dbus.String(pattern)), signature="us")
                            for kind, pattern in rules
                        ],
                        signature="(us)",
                    ),
                ),
                signature="sa(us)",
            )
            for label, rules in entries
        ],
        signature="(sa(us))",
    )


def choices(entries):
    return dbus.Array(
        [dbus.Struct((dbus.String(key), dbus.String(label)), signature="ss") for key, label in entries],
        signature="(ss)",
    )


def option_value(arguments, flag):
    if flag in arguments:
        return arguments[arguments.index(flag) + 1]
    return None


def option_values(arguments, flag):
    found = []
    index = 0
    while flag in arguments[index:]:
        position = arguments.index(flag, index)
        found.append(arguments[position + 1])
        index = position + 2
    return found


def pick_mode(arguments):
    return option_value(arguments, "--pick")


class FondlyPortalTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.portal = load_bridge()
        cls.bus_name = cls.portal.BUS_NAME
        cls.gtk_bus_name = cls.portal.GTK_BUS_NAME

    def setUp(self):
        self.directory = Path(tempfile.mkdtemp(prefix="fondly-portal-test-"))
        self.addCleanup(shutil.rmtree, self.directory, True)
        self.spec_path = self.directory / "spec.json"
        self.stub_log = self.directory / "stub.log"
        self.bridge_stderr_path = self.directory / "bridge.stderr"
        self.fake_gtk_log = self.directory / "fake-gtk.log"
        self.fake_gtk_stderr_path = self.directory / "fake-gtk.stderr"
        self.write_spec(mode="accept", paths=[])
        self._session_bus = None
        self._handles = itertools.count(1)
        self.processes = []
        self.addCleanup(self.stop_processes)

    # -- fixtures ---------------------------------------------------

    def stop_processes(self):
        for process in reversed(self.processes):
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()

    def write_spec(self, **spec):
        self.spec_path.write_text(json.dumps(spec), encoding="utf-8")

    def make_file(self, name):
        path = self.directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("x", encoding="utf-8")
        return path

    def session_bus(self, private=False):
        if private:
            return dbus.SessionBus(private=True)
        if self._session_bus is None:
            self._session_bus = dbus.SessionBus()
        return self._session_bus

    def wait_for_name(self, name, timeout=10.0):
        bus = self.session_bus()
        daemon = dbus.Interface(
            bus.get_object("org.freedesktop.DBus", "/org/freedesktop/DBus"),
            "org.freedesktop.DBus",
        )
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if daemon.NameHasOwner(name):
                return
            time.sleep(0.05)
        self.fail(f"{name} never appeared on the session bus")

    def start_bridge(self, binary=None):
        stub = self.directory / "stub-picker"
        stub.write_text(STUB_PICKER, encoding="utf-8")
        stub.chmod(0o755)
        environment = os.environ.copy()
        environment["FONDLY_BIN"] = str(binary or stub)
        environment["FONDLY_STUB_SPEC"] = str(self.spec_path)
        environment["FONDLY_STUB_LOG"] = str(self.stub_log)
        stderr = open(self.bridge_stderr_path, "wb")
        self.addCleanup(stderr.close)
        process = subprocess.Popen(
            [sys.executable, str(BRIDGE)],
            env=environment,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=stderr,
        )
        self.processes.append(process)
        self.wait_for_name(self.bus_name)
        return process

    def start_fake_gtk(self, uris=(), delay=0.0, response=0, fail=False):
        script = self.directory / "fake-gtk"
        script.write_text(FAKE_GTK, encoding="utf-8")
        script.chmod(0o755)
        environment = os.environ.copy()
        environment["FAKE_GTK_LOG"] = str(self.fake_gtk_log)
        environment["FAKE_GTK_URIS"] = json.dumps(list(uris))
        environment["FAKE_GTK_DELAY"] = str(delay)
        environment["FAKE_GTK_RESPONSE"] = str(response)
        environment["FAKE_GTK_FAIL"] = "1" if fail else ""
        stderr = open(self.fake_gtk_stderr_path, "wb")
        self.addCleanup(stderr.close)
        process = subprocess.Popen(
            [sys.executable, str(script)],
            env=environment,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=stderr,
        )
        self.processes.append(process)
        self.wait_for_name(self.gtk_bus_name)
        self.wait_for(self.fake_gtk_log, timeout=10.0)
        return process

    def wait_for(self, path, timeout=5.0, text=None):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if path.exists() and (
                text is None
                or text in path.read_text(encoding="utf-8", errors="replace")
            ):
                return
            time.sleep(0.05)
        self.fail(f"{path} never appeared")

    # -- clients ----------------------------------------------------

    def next_handle(self):
        return f"{OBJECT_PATH}/request/test/{next(self._handles)}"

    def call(self, method, call_options=None, handle=None, title="", private=False):
        handle = handle or self.next_handle()
        proxy = self.session_bus(private).get_object(self.bus_name, OBJECT_PATH)
        chooser = dbus.Interface(proxy, FILE_CHOOSER_IFACE)
        return getattr(chooser, method)(
            handle, "", "", title, call_options or options(), timeout=30
        )

    def call_in_thread(self, handle, method, call_options=None, title=""):
        outcome = {}

        def work():
            try:
                outcome["result"] = self.call(
                    method, call_options, handle=handle, title=title, private=True
                )
            except Exception as error:  # noqa: BLE001 - reported to the test thread
                outcome["error"] = error

        thread = threading.Thread(target=work, daemon=True)
        thread.start()
        return thread, outcome

    def close_request(self, handle):
        proxy = self.session_bus().get_object(self.bus_name, handle)
        dbus.Interface(proxy, REQUEST_IFACE).Close(timeout=10)

    # -- observations -----------------------------------------------

    def stub_entries(self):
        if not self.stub_log.exists():
            return []
        return [
            json.loads(line)
            for line in self.stub_log.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]

    def stub_arguments(self):
        arguments = [entry["argv"] for entry in self.stub_entries() if "argv" in entry]
        self.assertTrue(arguments, "the stub picker never ran")
        return arguments

    def fake_gtk_entries(self):
        if not self.fake_gtk_log.exists():
            return []
        return [
            json.loads(line)
            for line in self.fake_gtk_log.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]

    def bridge_stderr(self):
        try:
            return self.bridge_stderr_path.read_text(encoding="utf-8", errors="replace")
        except FileNotFoundError:
            return ""

    def assert_stderr_line(self, text):
        deadline = time.monotonic() + 3.0
        while time.monotonic() < deadline:
            lines = [line for line in self.bridge_stderr().splitlines() if text in line]
            if lines:
                return lines
            time.sleep(0.05)
        self.fail(f"no stderr line mentions {text}:\n{self.bridge_stderr()}")

    # -- tests ------------------------------------------------------

    def test_shebang_is_system_python(self):
        first = BRIDGE.read_text(encoding="utf-8").splitlines()[0]
        self.assertEqual(first, "#!/usr/bin/python3")

    def test_open_accepts_the_chosen_file(self):
        chosen = self.make_file("photo.png")
        self.write_spec(mode="accept", paths=[str(chosen)])
        self.start_bridge()
        response, results = self.call("OpenFile", title="Open a photo")
        self.assertEqual(int(response), 0, self.bridge_stderr())
        self.assertEqual([str(uri) for uri in results["uris"]], [chosen.as_uri()])
        self.assertTrue(bool(results["writable"]))
        (arguments,) = self.stub_arguments()
        self.assertEqual(pick_mode(arguments), "open")
        self.assertFalse(
            Path(option_value(arguments, "--out")).exists(),
            "the result folder was not cleaned up",
        )

    def test_cancel_returns_cancelled(self):
        self.write_spec(mode="cancel")
        self.start_bridge()
        response, results = self.call("OpenFile")
        self.assertEqual(int(response), 1)
        self.assertEqual(len(results), 0)

    def test_multiple_passes_the_flag_and_returns_every_path(self):
        first = self.make_file("one.png")
        second = self.make_file("two.png")
        self.write_spec(mode="accept", paths=[str(first), str(second)])
        self.start_bridge()
        response, results = self.call(
            "OpenFile", options(multiple=dbus.Boolean(True))
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        self.assertEqual(
            [str(uri) for uri in results["uris"]], [first.as_uri(), second.as_uri()]
        )
        (arguments,) = self.stub_arguments()
        self.assertIn("--multiple", arguments)
        self.assertEqual(pick_mode(arguments), "open")

    def test_directory_option_opens_the_folder_picker(self):
        self.write_spec(mode="accept", paths=[str(self.directory)])
        self.start_bridge()
        response, results = self.call(
            "OpenFile", options(directory=dbus.Boolean(True))
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        self.assertEqual(
            [str(uri) for uri in results["uris"]], [self.directory.as_uri()]
        )
        self.assertTrue(bool(results["writable"]))
        (arguments,) = self.stub_arguments()
        self.assertEqual(pick_mode(arguments), "dir")

    def test_save_file_uses_the_current_file_path(self):
        folder = self.directory / "docs"
        folder.mkdir()
        target = folder / "draft.txt"
        self.write_spec(mode="accept", paths=[str(target)])
        self.start_bridge()
        response, results = self.call(
            "SaveFile", options(current_file=byte_path(target))
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        self.assertEqual([str(uri) for uri in results["uris"]], [target.as_uri()])
        (arguments,) = self.stub_arguments()
        self.assertEqual(pick_mode(arguments), "save")
        self.assertEqual(option_value(arguments, "--dir"), str(folder))
        self.assertEqual(option_value(arguments, "--name"), "draft.txt")

    def test_save_file_uses_the_current_folder_and_name(self):
        folder = self.directory / "docs"
        folder.mkdir()
        self.write_spec(mode="accept", paths=[str(folder / "notes.md")])
        self.start_bridge()
        response, results = self.call(
            "SaveFile",
            options(
                current_folder=byte_path(folder),
                current_name=dbus.String("notes.md"),
            ),
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        self.assertEqual(
            [str(uri) for uri in results["uris"]], [(folder / "notes.md").as_uri()]
        )
        (arguments,) = self.stub_arguments()
        self.assertEqual(pick_mode(arguments), "save")
        self.assertEqual(option_value(arguments, "--dir"), str(folder))
        self.assertEqual(option_value(arguments, "--name"), "notes.md")

    def test_filters_become_arguments_and_come_back(self):
        chosen = self.make_file("readme.txt")
        self.write_spec(mode="accept", paths=[str(chosen)], filter=1)
        self.start_bridge()
        response, results = self.call(
            "SaveFile",
            options(
                accept_label=dbus.String("_Save"),
                filters=filters(
                    [
                        ("Images", [(0, "*.png"), (0, "*.jpg")]),
                        ("Text", [(0, "*.txt")]),
                    ]
                ),
                # Apps send the filter itself, not its position.
                current_filter=filters([("Text", [(0, "*.txt")])])[0],
            ),
            title="Save the notes",
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        (arguments,) = self.stub_arguments()
        self.assertEqual(option_value(arguments, "--accept"), "Save")
        self.assertEqual(option_value(arguments, "--title"), "Save the notes")
        self.assertEqual(
            option_values(arguments, "--filter"),
            ["Images\t*.png;*.jpg", "Text\t*.txt"],
        )
        self.assertEqual(option_value(arguments, "--filter-index"), "1")
        returned = results["current_filter"]
        self.assertEqual(str(returned[0]), "Text")
        self.assertEqual(
            [(int(kind), str(pattern)) for kind, pattern in returned[1]],
            [(0, "*.txt")],
        )

    def test_mime_filters_expand(self):
        self.write_spec(
            mode="accept", paths=[str(self.make_file("x.png"))]
        )
        self.start_bridge()
        response, _results = self.call(
            "OpenFile",
            options(
                filters=filters(
                    [
                        ("PNG", [(1, "image/png")]),
                        ("Unknown", [(1, "application/x-nonesuch")]),
                        ("Images", [(1, "image/*")]),
                    ]
                )
            ),
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        (arguments,) = self.stub_arguments()
        given = option_values(arguments, "--filter")
        self.assertEqual(len(given), 3)
        self.assertEqual(given[0].split("\t", 1)[1], "*.png")
        self.assertEqual(given[1].split("\t", 1)[1], "*")
        mimetypes.init()
        image = {
            extension
            for extension, mime in mimetypes.types_map.items()
            if mime.startswith("image/")
        }
        expanded = set(given[2].split("\t", 1)[1].split(";"))
        self.assertEqual(expanded, {"*" + extension for extension in image})
        self.assertIn("*.png", expanded)

    def test_names_with_spaces_and_non_ascii_letters(self):
        name = "räpört file.txt"
        target = self.directory / name
        self.write_spec(mode="accept", paths=[str(target)])
        self.start_bridge()
        response, results = self.call(
            "SaveFile",
            options(
                current_folder=byte_path(self.directory),
                current_name=dbus.String(name),
            ),
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        uri = str(results["uris"][0])
        self.assertEqual(uri, target.as_uri())
        self.assertIn("%20", uri)
        (arguments,) = self.stub_arguments()
        self.assertEqual(option_value(arguments, "--name"), name)
        self.assertEqual(option_value(arguments, "--dir"), str(self.directory))

    def test_close_ends_the_picker(self):
        self.write_spec(
            mode="accept", paths=[str(self.make_file("slow.png"))], sleep=30
        )
        self.start_bridge()
        handle = self.next_handle()
        thread, outcome = self.call_in_thread(handle, "OpenFile")
        self.wait_for(self.stub_log, text="argv")
        deadline = time.monotonic() + 5.0
        while time.monotonic() < deadline:
            try:
                self.close_request(handle)
                break
            except dbus.exceptions.DBusException:
                time.sleep(0.05)
        else:
            self.fail("the bridge exported no Request object at the handle")
        thread.join(5)
        self.assertFalse(thread.is_alive(), "Close did not end the request")
        self.assertIn("result", outcome, outcome.get("error"))
        response, results = outcome["result"]
        self.assertEqual(int(response), 1)
        self.assertEqual(len(results), 0)
        finished = [entry for entry in self.stub_entries() if "finished" in entry]
        self.assertEqual(finished, [], "the picker was not ended")

    def test_two_picks_run_at_once(self):
        target = self.make_file("both.png")
        self.write_spec(mode="accept", paths=[str(target)], sleep=1.0)
        self.start_bridge()
        first_thread, first = self.call_in_thread(self.next_handle(), "OpenFile")
        second_thread, second = self.call_in_thread(self.next_handle(), "OpenFile")
        started = time.monotonic()
        first_thread.join(10)
        second_thread.join(10)
        elapsed = time.monotonic() - started
        self.assertFalse(first_thread.is_alive() or second_thread.is_alive())
        self.assertEqual(int(first["result"][0]), 0, first.get("error"))
        self.assertEqual(int(second["result"][0]), 0, second.get("error"))
        self.assertEqual(len(self.stub_arguments()), 2)
        self.assertLess(elapsed, 1.7, "the second pick waited for the first")

    def test_a_crash_reaches_the_gtk_backend(self):
        self.start_fake_gtk(uris=["/tmp/gtk-fallback.txt"])
        self.write_spec(mode="crash")
        self.start_bridge()
        response, results = self.call(
            "OpenFile",
            options(accept_label=dbus.String("_Open")),
            title="Pick a thing",
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        self.assertEqual(
            [str(uri) for uri in results["uris"]], ["/tmp/gtk-fallback.txt"]
        )
        entries = [entry for entry in self.fake_gtk_entries() if "method" in entry]
        self.assertEqual(len(entries), 1)
        self.assertEqual(entries[0]["method"], "OpenFile")
        self.assertEqual(entries[0]["title"], "Pick a thing")
        self.assertEqual(entries[0]["options"]["accept_label"], "_Open")
        lines = self.assert_stderr_line(self.gtk_bus_name)
        self.assertEqual(
            len(lines), 1, f"the fallback logged more than one line: {lines}"
        )

    def test_a_missing_fondly_reaches_the_gtk_backend(self):
        self.start_fake_gtk(uris=["/tmp/gtk-save.txt"], response=1)
        self.start_bridge(binary=self.directory / "no-such-fondly")
        response, _results = self.call("SaveFile", title="Save it")
        self.assertEqual(int(response), 1, self.bridge_stderr())
        entries = [entry for entry in self.fake_gtk_entries() if "method" in entry]
        self.assertEqual([entry["method"] for entry in entries], ["SaveFile"])
        self.assert_stderr_line(self.gtk_bus_name)

    def test_a_broken_gtk_backend_fails_the_request(self):
        self.start_fake_gtk(fail=True)
        self.write_spec(mode="crash")
        self.start_bridge()
        response, results = self.call("OpenFile")
        self.assertEqual(int(response), 2, self.bridge_stderr())
        self.assertEqual(len(results), 0)

    def test_close_is_passed_on_to_gtk(self):
        self.start_fake_gtk(uris=[], delay=1.0, response=1)
        self.write_spec(mode="crash")
        self.start_bridge()
        handle = self.next_handle()
        thread, outcome = self.call_in_thread(handle, "OpenFile")
        deadline = time.monotonic() + 5.0
        while time.monotonic() < deadline:
            if any(
                entry.get("method") == "OpenFile" for entry in self.fake_gtk_entries()
            ):
                break
            time.sleep(0.05)
        else:
            self.fail("the fallback never reached the gtk backend")
        self.close_request(handle)
        thread.join(10)
        self.assertFalse(thread.is_alive(), "Close did not end the forwarded request")
        response, results = outcome["result"]
        self.assertEqual(int(response), 1)
        self.assertEqual([str(uri) for uri in results.get("uris", [])], [])
        closed = [
            entry["close"] for entry in self.fake_gtk_entries() if "close" in entry
        ]
        self.assertEqual(closed, [handle])

    def test_choices_come_back_with_their_initial_values(self):
        self.write_spec(mode="accept", paths=[str(self.make_file("chosen.txt"))])
        self.start_bridge()
        response, results = self.call(
            "SaveFile",
            options(
                choices=choices([("encoding", "UTF-8"), ("lineending", "LF")])
            ),
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        returned = [(str(pair[0]), str(pair[1])) for pair in results["choices"]]
        self.assertEqual(
            returned, [("encoding", "UTF-8"), ("lineending", "LF")]
        )
        (arguments,) = self.stub_arguments()
        self.assertEqual(
            [flag for flag in arguments if flag.startswith("--")],
            ["--pick", "--out"],
        )

    def test_save_files_returns_the_folder_and_each_name(self):
        folder = self.directory / "batch"
        folder.mkdir()
        (folder / "report.txt").write_text("old", encoding="utf-8")
        self.write_spec(mode="accept", paths=[str(folder)])
        self.start_bridge()
        response, results = self.call(
            "SaveFiles",
            options(
                current_folder=byte_path(folder),
                files=dbus.Array(
                    [byte_path("report.txt"), byte_path("notes.md")],
                    signature="ay",
                ),
            ),
        )
        self.assertEqual(int(response), 0, self.bridge_stderr())
        self.assertEqual(
            [str(uri) for uri in results["uris"]],
            [(folder / "report (1).txt").as_uri(), (folder / "notes.md").as_uri()],
        )
        (arguments,) = self.stub_arguments()
        self.assertEqual(pick_mode(arguments), "dir")
        self.assertEqual(option_value(arguments, "--dir"), str(folder))


if __name__ == "__main__":
    unittest.main(verbosity=2)
