#!/usr/bin/env python3
import atexit
import os
import signal
import socket
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

APP_ROOT = Path(__file__).resolve().parent.parent
CACHE_ROOT = Path(os.environ.get("XDG_CACHE_HOME") or (Path.home() / ".cache"))
LOG_DIR = CACHE_ROOT / "aniplayer"
LOG_FILE = LOG_DIR / "backend.log"
DEFAULT_PORT = 43210

# Host path for Flatpak org.mozilla.firefox persistent .mozilla directory
FIREFOX_PROFILE_HOST = (
    Path.home() / ".var" / "app" / "org.mozilla.firefox" / ".mozilla" / "firefox" / "aniplayer-app"
)
# Corresponding path seen inside Flatpak sandbox
FIREFOX_PROFILE_SANDBOX = str(Path.home() / ".mozilla" / "firefox" / "aniplayer-app")

USER_JS = """
user_pref("toolkit.legacyUserProfileCustomizations.stylesheets", true);
user_pref("browser.tabs.inTitlebar", 0);
user_pref("ui.systemUsesDarkTheme", 1);
user_pref("layout.css.prefers-color-scheme.content-override", 0);
user_pref("media.autoplay.default", 0);
user_pref("media.autoplay.blocking_policy", 0);
user_pref("full-screen-api.warning.timeout", 0);
user_pref("full-screen-api.transition-duration.enter", "0 0");
user_pref("full-screen-api.transition-duration.leave", "0 0");
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("browser.aboutwelcome.enabled", false);
user_pref("datareporting.policy.firstRunURL", "");
user_pref("browser.tabs.warnOnClose", false);
user_pref("browser.warnOnQuit", false);
user_pref("browser.sessionstore.resume_from_crash", false);
user_pref("browser.sessionstore.max_resumed_crashes", 0);
user_pref("browser.newtabpage.enabled", false);
user_pref("browser.download.always_ask_before_handling_new_types", false);
user_pref("media.ffmpeg.vaapi.enabled", true);
user_pref("gfx.webrender.all", true);
""".strip() + "\n"

USER_CHROME_CSS = """
@namespace url("http://www.mozilla.org/keymaster/gatekeeper/there.is.only.xul");

/* Hide all browser chrome — pure frameless app viewport */
#TabsToolbar,
#nav-bar,
#PersonalToolbar,
#toolbar-menubar,
#navigator-toolbox,
#sidebar-box,
#sidebar-splitter,
#statuspanel,
#titlebar {
  visibility: collapse !important;
  height: 0 !important;
  min-height: 0 !important;
  max-height: 0 !important;
  border: none !important;
  margin: 0 !important;
  padding: 0 !important;
  overflow: hidden !important;
}

#main-window,
#browser,
#appcontent,
#tabbrowser-tabbox,
#tabbrowser-tabpanels,
browser {
  background-color: #000000 !important;
  color: #ffffff !important;
}
""".strip() + "\n"

USER_CONTENT_CSS = """
@-moz-document url("about:blank") {
  html, body {
    background-color: #000000 !important;
    color: #ffffff !important;
  }
}
""".strip() + "\n"


def ensure_app_profile() -> None:
    chrome_dir = FIREFOX_PROFILE_HOST / "chrome"
    chrome_dir.mkdir(parents=True, exist_ok=True)
    (FIREFOX_PROFILE_HOST / "user.js").write_text(USER_JS, encoding="utf-8")
    (chrome_dir / "userChrome.css").write_text(USER_CHROME_CSS, encoding="utf-8")
    (chrome_dir / "userContent.css").write_text(USER_CONTENT_CSS, encoding="utf-8")


def pick_port(preferred: int = DEFAULT_PORT) -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        try:
            s.bind(("127.0.0.1", preferred))
            return preferred
        except OSError:
            pass
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def find_bun() -> str:
    candidates = [
        Path.home() / ".bun" / "bin" / "bun",
        Path("/usr/local/bin/bun"),
        Path("/usr/bin/bun"),
    ]
    for path in candidates:
        if path.exists():
            return str(path)
    return "bun"


def wait_for_backend(port: int, proc: subprocess.Popen, timeout_s: float = 10.0) -> bool:
    url = f"http://127.0.0.1:{port}/api/ping"
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            return False
        try:
            with urllib.request.urlopen(url, timeout=0.5) as resp:
                if resp.status == 200:
                    return True
        except Exception:
            pass
        time.sleep(0.05)
    return False


class BackendManager:
    def __init__(self) -> None:
        self.proc: subprocess.Popen | None = None
        self.log_handle = None
        self.port: int = DEFAULT_PORT

    def start(self) -> int:
        LOG_DIR.mkdir(parents=True, exist_ok=True)
        self.port = pick_port(DEFAULT_PORT)
        env = os.environ.copy()
        env["HOST"] = "127.0.0.1"
        env["PORT"] = str(self.port)

        self.log_handle = open(LOG_FILE, "a", encoding="utf-8")
        bun_bin = find_bun()
        self.proc = subprocess.Popen(
            [bun_bin, "run", "src/server.ts"],
            cwd=str(APP_ROOT),
            env=env,
            stdout=self.log_handle,
            stderr=self.log_handle,
        )
        ok = wait_for_backend(self.port, self.proc, timeout_s=10.0)
        if not ok:
            self.stop()
            raise RuntimeError(
                f"Backend failed to start on 127.0.0.1:{self.port}. Check {LOG_FILE}"
            )
        return self.port

    def stop(self) -> None:
        proc = self.proc
        self.proc = None
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=2.0)
            except subprocess.TimeoutExpired:
                proc.kill()
                try:
                    proc.wait(timeout=1.0)
                except Exception:
                    pass
        if self.log_handle is not None:
            try:
                self.log_handle.close()
            except Exception:
                pass
            self.log_handle = None


def main() -> int:
    ensure_app_profile()
    backend = BackendManager()
    ui_proc: subprocess.Popen | None = None

    def cleanup() -> None:
        nonlocal ui_proc
        if ui_proc is not None and ui_proc.poll() is None:
            ui_proc.terminate()
            try:
                ui_proc.wait(timeout=2.0)
            except subprocess.TimeoutExpired:
                ui_proc.kill()
        backend.stop()

    atexit.register(cleanup)

    def handle_signal(_signum, _frame) -> None:
        cleanup()
        sys.exit(0)

    signal.signal(signal.SIGTERM, handle_signal)
    signal.signal(signal.SIGINT, handle_signal)

    port = backend.start()
    url = f"http://127.0.0.1:{port}/"

    cmd = [
        "flatpak",
        "run",
        "org.mozilla.firefox",
        "--no-remote",
        "--profile",
        FIREFOX_PROFILE_SANDBOX,
        "--new-window",
        "--class",
        "aniplayer",
        "--name",
        "aniplayer",
        url,
    ]
    ui_proc = subprocess.Popen(cmd)
    try:
        return ui_proc.wait()
    finally:
        backend.stop()


if __name__ == "__main__":
    raise SystemExit(main())
