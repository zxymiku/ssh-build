import json
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

APP = "org.sshbuild.client"
OUT = Path("build/ui-preview")
UI_PATH = "/sdcard/ssh-build-ui.xml"
PORT = int(sys.argv[1])


def adb(*command, input_data=None):
    return subprocess.run(
        ["adb", *command], input=input_data, capture_output=True, check=True, timeout=22
    ).stdout


def nodes():
    report = adb("shell", "uiautomator", "dump", UI_PATH)
    if UI_PATH.encode() not in report:
        raise ET.ParseError("The Android accessibility snapshot was not refreshed")
    return list(ET.fromstring(adb("exec-out", "cat", UI_PATH)).iter("node"))


def find(expected, *, contains=False, timeout=18):
    expiry = time.monotonic() + timeout
    seen = []
    while time.monotonic() < expiry:
        try:
            seen = nodes()
        except (ET.ParseError, subprocess.CalledProcessError, subprocess.TimeoutExpired):
            time.sleep(0.25)
            continue
        for node in seen:
            values = (node.get("text", "").strip(), node.get("content-desc", "").strip())
            if node.get("package") == APP and any(expected in value if contains else expected == value for value in values):
                return node
        time.sleep(0.25)
    raise AssertionError(f"Could not find {expected!r}. Visible: {[n.get('text') for n in seen]}")


def tap(expected, *, contains=False):
    node = find(expected, contains=contains)
    x1, y1, x2, y2 = map(int, re.findall(r"\d+", node.attrib["bounds"]))
    if expected in ("信任并继续", "发送", "断开"):
        print(f"Tap {expected}: {node.attrib['bounds']}", flush=True)
    adb("shell", "input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))


def shot(name):
    png = adb("exec-out", "screencap", "-p")
    assert png.startswith(b"\x89PNG\r\n\x1a\n")
    (OUT / f"{name}.png").write_bytes(png)
    print(f"UI verified: {name}", flush=True)


def keep_failure(error_type, value, trace):
    try:
        shot("failure")
    except Exception:
        pass
    sys.__excepthook__(error_type, value, trace)


sys.excepthook = keep_failure


def read_settings():
    return json.loads(adb("shell", "run-as", APP, "cat", "no_backup/settings.json"))


def confirm_fingerprint():
    find("核对 SSH 主机指纹")
    shot("trust")
    expiry = time.monotonic() + 25
    while time.monotonic() < expiry:
        if read_settings()["trusted_hosts"]:
            print("The approved SSH fingerprint persists.", flush=True)
            return
        tap("信任并继续")
        time.sleep(1.0)
    raise AssertionError("The approved SSH fingerprint was not persisted")


def start():
    assert b"Status: ok" in adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")


def close_keyboard():
    if b"mInputShown=true" in adb("shell", "dumpsys", "input_method"):
        adb("shell", "input", "keyevent", "KEYCODE_BACK")


def setup_connections():
    profiles = [
        {"host": "dev.example", "port": 22, "user": "dev", "mode": "terminal"},
        {"host": "files.example", "port": 22, "user": "deploy", "mode": "sftp"},
        {"host": "archive.example", "port": 990, "user": "backup", "mode": "implicit_ftps"},
        {"host": "127.0.0.1", "port": PORT, "user": "fixture", "mode": "terminal"},
    ]
    adb("shell", "am", "force-stop", APP)
    adb("shell", f"run-as {APP} mkdir -p no_backup")
    adb(
        "shell", f"run-as {APP} sh -c 'cat > no_backup/settings.json'",
        input_data=json.dumps({"profiles": profiles, "trusted_hosts": {}}).encode(),
    )
    start()


start()
find("暂无已保存的连接")
tap("会话")
find("暂无会话")
setup_connections()
find("dev.example")
find("files.example")
shot("home")

tap("＋ 新建连接")
find("连接设置")
find("保存配置")
shot("editor")
tap("SSH  ▾")
find("连接协议")
find("隐式 FTPS")
tap("隐式 FTPS")
find("990")
tap("服务器地址")
adb("shell", "input", "text", "save-check.example")
tap("账号")
adb("shell", "input", "text", "fixture")
close_keyboard()
tap("保存配置")
find("删除已保存的连接")
saved = json.loads(adb("shell", "run-as", APP, "cat", "no_backup/settings.json"))
assert any(profile.get("host") == "save-check.example" and profile.get("port") == 990 for profile in saved["profiles"])
print("Saved connection configuration persists.", flush=True)
tap("‹ 返回")

tap("127.0.0.1")
find("fixture")
tap("当前连接的密码")
adb("shell", "input", "text", "local-fixture-only")
close_keyboard()
tap("连接")
confirm_fingerprint()
find("fixture shell", contains=True, timeout=35)
tap("输入命令")
adb("shell", "input", "text", "pwd")
close_keyboard()
tap("发送")
find("echo: pwd", contains=True)
shot("terminal")
tap("断开")
find("已断开")
tap("连接")

tap("127.0.0.1")
tap("SSH  ▾")
tap("SFTP")
find(str(PORT))
tap("当前连接的密码")
adb("shell", "input", "text", "local-fixture-only")
close_keyboard()
tap("连接")
find("上传文件", timeout=35)
find("hello.txt", timeout=35)
shot("files")
tap("断开")

adb("shell", "am", "force-stop", APP)
adb("shell", "wm", "size", "640x1136")
start()
tap("＋ 新建连接")
find("连接设置")
shot("compact")
adb("shell", "input", "swipe", "320", "980", "320", "355", "450")
find("保存配置")
print("Compact form can scroll to its actions.", flush=True)
