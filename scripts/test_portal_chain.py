#!/usr/bin/python3
"""End-to-end check for Fondly as the system file picker.

The whole chain runs inside a private D-Bus session and never touches the live
desktop:

    this script -> xdg-desktop-portal -> fondly-portal -> FONDLY_BIN stub

A temporary XDG_CONFIG_HOME holds the i3 portals configuration, and a
temporary portal folder holds packaging/fondly.portal. This portal build also
reads the configuration from that portal folder, so the same text is written
in both places. The bridge is started with a stub FONDLY_BIN that writes the
result file; the real /usr/libexec/xdg-desktop-portal then answers
org.freedesktop.portal.FileChooser calls exactly as it would for Chrome.

The private XDG_RUNTIME_DIR keeps the document portal away from the live one.

Run: XDG_RUNTIME_DIR=$(mktemp -d) dbus-run-session -- \\
     /usr/bin/python3 scripts/test_portal_chain.py
"""

from __future__ import annotations

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

import dbus
import dbus.mainloop.glib
from gi.repository import GLib

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)

REPO_ROOT = Path(__file__).resolve().parent.parent
PORTAL_EXEC = "/usr/libexec/xdg-desktop-portal"
PORTAL_NAME = "org.freedesktop.portal.Desktop"
PORTAL_OBJECT = "/org/freedesktop/portal/desktop"
BACKEND_NAME = "org.freedesktop.impl.portal.desktop.fondly"
REQUEST_PREFIX = "/org/freedesktop/portal/desktop/request/"
WAIT_SECONDS = 10

# Same text as card 13's dot_config/xdg-desktop-portal/i3-portals.conf.
PORTALS_CONF = """[preferred]
default=gtk
org.freedesktop.impl.portal.FileChooser=fondly;gtk
"""

# Stand-in for `fondly --pick ...`. The bridge runs it with a result file path
# and the plan below says what a person would have chosen.
STUB = """#!/usr/bin/python3
import json, os, sys


def option(name):
    args = sys.argv[1:]
    for i, arg in enumerate(args):
        if arg == name and i + 1 < len(args):
            return args[i + 1]
        if arg.startswith(name + "="):
            return arg.split("=", 1)[1]
    return None


out = option("--out")
if out is None:
    sys.exit("stub: no --out in %r" % (sys.argv[1:],))
with open(os.environ["FONDLY_E2E_PLAN"], encoding="utf-8") as source:
    plan = json.load(source)
if plan.get("cancel"):
    sys.exit(0)
spool = out + ".tmp"
with open(spool, "wb") as result:
    result.write((str(plan.get("filter_index", "-")) + "\\n").encode())
    for path in plan.get("paths", []):
        result.write(os.fsencode(path) + b"\\0")
os.replace(spool, out)
"""


class ChainError(RuntimeError):
    pass


def bridge_path() -> Path:
    override = os.environ.get("FONDLY_PORTAL")
    if override:
        return Path(override)
    for folder, name in (
        ("packaging", "fondly-portal"),
        ("packaging", "fondly_portal.py"),
        ("packaging", "fondly-portal.py"),
        ("scripts", "fondly-portal"),
        ("scripts", "fondly_portal.py"),
    ):
        candidate = REPO_ROOT / folder / name
        if candidate.is_file():
            return candidate
    raise ChainError(
        "portal bridge not found; needs portal-bridge (packaging/fondly-portal)"
    )


def portal_file() -> Path:
    override = os.environ.get("FONDLY_PORTAL_FILE")
    candidate = Path(override) if override else REPO_ROOT / "packaging" / "fondly.portal"
    if not candidate.is_file():
        raise ChainError(f"missing portal definition {candidate}; needs portal-install")
    return candidate


def filter_group(label: str, patterns: list[str]) -> dbus.Struct:
    globs = dbus.Array(
        [dbus.Struct((dbus.UInt32(0), dbus.String(p)), signature="us") for p in patterns],
        signature="(us)",
    )
    return dbus.Struct((dbus.String(label), globs), signature="sa(us)")


def filter_list() -> list[dbus.Struct]:
    return [
        filter_group("Images", ["*.png", "*.jpg"]),
        filter_group("Documents", ["*.txt", "*.md"]),
    ]


def filter_parts(value) -> tuple[str, tuple[tuple[int, str], ...]]:
    return (str(value[0]), tuple((int(kind), str(pattern)) for kind, pattern in value[1]))


class Chain:
    def __init__(self) -> None:
        self.tmp = Path(tempfile.mkdtemp(prefix="fondly-portal-e2e-"))
        self.processes: list[tuple[str, subprocess.Popen, Path]] = []
        self.responses: dict[str, tuple[int, dbus.Dictionary]] = {}
        self.plan = self.tmp / "plan.json"
        self.write_plan({"cancel": True})

    # -- setup ---------------------------------------------------------

    def start(self) -> None:
        try:
            self.bus = dbus.SessionBus()
        except dbus.DBusException as error:
            raise ChainError(
                "no session bus; run inside dbus-run-session "
                f"(DBUS_SESSION_BUS_ADDRESS={os.environ.get('DBUS_SESSION_BUS_ADDRESS')}): {error}"
            )
        unique = str(self.bus.get_unique_name())
        self.request_prefix = REQUEST_PREFIX + unique[1:].replace(".", "_") + "/"
        config_home = self.tmp / "config"
        portals_dir = self.tmp / "portals"
        state_home = self.tmp / "state"
        data_home = self.tmp / "data"
        cache_home = self.tmp / "cache"
        conf_dir = config_home / "xdg-desktop-portal"
        conf_dir.mkdir(parents=True)
        (conf_dir / "i3-portals.conf").write_text(PORTALS_CONF, encoding="utf-8")
        portals_dir.mkdir()
        # This portal build looks for portals.conf beside XDG_DESKTOP_PORTAL_DIR
        # files as well as in XDG_CONFIG_HOME, so write the same text in both.
        (portals_dir / "i3-portals.conf").write_text(PORTALS_CONF, encoding="utf-8")
        shutil.copyfile(portal_file(), portals_dir / "fondly.portal")
        for path in (state_home, data_home, cache_home):
            path.mkdir()

        stub = self.tmp / "fondly-stub"
        stub.write_text(STUB, encoding="utf-8")
        stub.chmod(0o755)

        # No X display: even a wrong backend selection cannot open a window.
        base_env = dict(os.environ)
        base_env.pop("DISPLAY", None)
        base_env.pop("WAYLAND_DISPLAY", None)
        base_env.update(
            XDG_CONFIG_HOME=str(config_home),
            XDG_STATE_HOME=str(state_home),
            XDG_DATA_HOME=str(data_home),
            XDG_CACHE_HOME=str(cache_home),
            XDG_CURRENT_DESKTOP="i3",
        )
        bridge_env = dict(
            base_env,
            FONDLY_BIN=str(stub),
            FONDLY_E2E_PLAN=str(self.plan),
        )

        self.spawn("bridge", ["/usr/bin/python3", str(bridge_path())], bridge_env)
        self.wait_for_name(BACKEND_NAME, "bridge")

        self.spawn(
            "portal",
            [PORTAL_EXEC],
            dict(base_env, XDG_DESKTOP_PORTAL_DIR=str(portals_dir)),
        )
        self.wait_for_name(PORTAL_NAME, "portal")

        portal_object = self.bus.get_object(PORTAL_NAME, PORTAL_OBJECT)
        self.properties = dbus.Interface(portal_object, "org.freedesktop.DBus.Properties")
        self.wait_for_filechooser()
        self.filechooser = dbus.Interface(portal_object, "org.freedesktop.portal.FileChooser")
        self.bus.add_signal_receiver(
            self._on_response,
            signal_name="Response",
            dbus_interface="org.freedesktop.portal.Request",
            path_keyword="path",
        )

    def spawn(self, label: str, argv: list[str], env: dict[str, str]) -> None:
        log = self.tmp / f"{label}.log"
        with log.open("wb") as sink:
            process = subprocess.Popen(
                argv,
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=sink,
                stderr=sink,
                start_new_session=True,
            )
        self.processes.append((label, process, log))

    def wait_for_name(self, name: str, label: str) -> None:
        deadline = time.monotonic() + WAIT_SECONDS
        while time.monotonic() < deadline:
            if self.bus.name_has_owner(name):
                return
            process = next((p for l, p, _ in self.processes if l == label), None)
            if process is not None and process.poll() is not None:
                raise ChainError(f"{label} exited {process.returncode} before owning {name}")
            time.sleep(0.05)
        raise ChainError(f"{label} did not own {name} within {WAIT_SECONDS}s")

    def wait_for_filechooser(self) -> None:
        deadline = time.monotonic() + WAIT_SECONDS
        last = ""
        while time.monotonic() < deadline:
            try:
                self.properties.Get("org.freedesktop.portal.FileChooser", "version")
                return
            except dbus.DBusException as error:
                last = str(error)
            time.sleep(0.05)
        raise ChainError(f"FileChooser never appeared: {last}")

    # -- requests ------------------------------------------------------

    def _on_response(self, code, results, path=None) -> None:
        if path is None:
            return
        key = str(path)
        if key.startswith(self.request_prefix):
            self.responses[key] = (int(code), results)

    def write_plan(self, plan: dict) -> None:
        spool = self.tmp / "plan.json.tmp"
        spool.write_text(json.dumps(plan), encoding="utf-8")
        os.replace(spool, self.plan)

    def request(self, method: str, title: str, options: dict, plan: dict) -> tuple[int, dict]:
        self.responses.clear()
        self.write_plan(plan)
        call = getattr(self.filechooser, method)
        returned = call("", title, options, timeout=WAIT_SECONDS)
        path = str(returned)
        deadline = time.monotonic() + WAIT_SECONDS
        context = GLib.MainContext.default()
        while time.monotonic() < deadline:
            while context.pending():
                context.iteration(False)
            answer = self.responses.pop(path, None)
            if answer is not None:
                return answer
            time.sleep(0.01)
        raise ChainError(f"no Response for {path} within {WAIT_SECONDS}s")

    # -- cases ---------------------------------------------------------

    def case_open_multiple(self) -> None:
        folder = self.tmp / "open"
        folder.mkdir()
        files = []
        for name in ("one.png", "two.jpg", "three.md"):
            path = folder / name
            path.write_text(name, encoding="utf-8")
            files.append(path)
        code, results = self.request(
            "OpenFile",
            "Open several files",
            {"multiple": dbus.Boolean(True)},
            {"filter_index": "-", "paths": [str(p) for p in files]},
        )
        check(code == 0, f"OpenFile multiple returned {code}, wanted 0")
        uris = [str(uri) for uri in results.get("uris", [])]
        check(uris == [p.as_uri() for p in files], f"uris {uris} != {[p.as_uri() for p in files]}")

    def case_save_name_and_folder(self) -> None:
        folder = self.tmp / "save"
        folder.mkdir()
        target = folder / "holiday.txt"
        code, results = self.request(
            "SaveFile",
            "Save a file",
            {
                "current_name": dbus.String("holiday.txt"),
                "current_folder": dbus.ByteArray(os.fsencode(str(folder)) + b"\0"),
            },
            {"filter_index": "-", "paths": [str(target)]},
        )
        check(code == 0, f"SaveFile returned {code}, wanted 0")
        uris = [str(uri) for uri in results.get("uris", [])]
        check(uris == [target.as_uri()], f"uris {uris} != {[target.as_uri()]}")

    def case_cancel(self) -> None:
        code, results = self.request(
            "OpenFile",
            "Cancel this pick",
            {"multiple": dbus.Boolean(False)},
            {"cancel": True},
        )
        check(code == 1, f"cancel returned {code}, wanted 1")
        check(not results.get("uris"), f"cancel still returned uris {results.get('uris')}")

    def case_filter(self) -> None:
        folder = self.tmp / "filter"
        folder.mkdir()
        target = folder / "photo.png"
        target.write_text("png", encoding="utf-8")
        groups = filter_list()
        chosen = groups[1]
        code, results = self.request(
            "OpenFile",
            "Open with a filter",
            {
                "filters": dbus.Array(groups, signature="(sa(us))"),
                "current_filter": chosen,
            },
            {"filter_index": 1, "paths": [str(target)]},
        )
        check(code == 0, f"filtered OpenFile returned {code}, wanted 0")
        uris = [str(uri) for uri in results.get("uris", [])]
        check(uris == [target.as_uri()], f"uris {uris} != {[target.as_uri()]}")
        returned = results.get("current_filter")
        check(returned is not None, "current_filter did not come back")
        check(
            filter_parts(returned) == filter_parts(chosen),
            f"current_filter {filter_parts(returned)} != {filter_parts(chosen)}",
        )

    def run(self) -> None:
        self.start()
        for case in (
            self.case_open_multiple,
            self.case_save_name_and_folder,
            self.case_cancel,
            self.case_filter,
        ):
            case()
            print(f"{case.__name__}: ok")

    # -- teardown ------------------------------------------------------

    def log_tail(self, label: str, lines: int = 12) -> str:
        log = self.tmp / f"{label}.log"
        try:
            text = log.read_text(encoding="utf-8", errors="replace")
        except OSError:
            return ""
        tail = "\n".join(text.splitlines()[-lines:])
        return f"{label} log:\n{tail}" if tail else ""

    def stop(self) -> None:
        for label, process, _ in reversed(self.processes):
            if process.poll() is None:
                try:
                    os.killpg(process.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    process.wait(timeout=5)
        self.processes.clear()

    def cleanup(self) -> None:
        self.stop()
        shutil.rmtree(self.tmp, ignore_errors=True)


def check(condition: bool, message: str) -> None:
    if not condition:
        raise ChainError(message)


def main() -> int:
    chain = None
    try:
        chain = Chain()
        chain.run()
    except Exception:
        traceback.print_exc()
        for label, _, _ in chain.processes if chain else []:
            print(chain.log_tail(label), file=sys.stderr)
        return 1
    finally:
        if chain is not None:
            chain.cleanup()
    print("OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
