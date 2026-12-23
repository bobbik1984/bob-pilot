"""Build a standalone ZIP from one selected EXE. No profile or dist glob."""
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import re
from zipfile import ZipFile, ZIP_DEFLATED

DIST = Path(__file__).resolve().parents[1] / "dist"
CANDIDATE = DIST / "bob-pilot-starter-preview.exe"
PACKAGE = DIST / "BobPilot-Starter-Windows-x64-Trial.zip"
GUIDE = """

1  解压并打开

请先将 ZIP 全部解压到普通文件夹，再双击 bob-pilot.exe。
支持 Windows 10 / 11 x64。设置窗口使用 Microsoft Edge WebView2 运行时。
只需一个 EXE，无需安装 Python 或 Node.js。
首次运行时会在用户配置目录自动生成基础模型清单 models.json，不需要随 EXE 携带。
密钥在本机单独保存，请勿写进模型清单。已有自定义目录或订阅的用户沿用原设置。

如果电脑上已有 BobPilot 桌宠，请先从小球菜单正常退出旧版。
同一 Windows 用户下的不同版本会沿用本机配置。

2  连接你的 AI 服务

首次使用时，选择服务商，核对服务地址和模型，粘贴自己的 API Key，点击「保存」。
密钥可在服务商的开发者平台创建。不要输入登录密码或把密钥粘贴到聊天框。
已有主力模型密钥时直接显示桌宠。选「稍后设置」后，重启不会反复弹窗。
未配置时小球静止，中心圆点缓慢明暗变化。点小球或「点我配置 AI」即可继续。
保存后可自行选择「测试连接」，然后点击「回到桌宠」。

3  试一句话

点击小球，问问「你能帮我做什么？」
右键小球，打开「高级设置与模型」，可以切换模型或调整权限。

本包不含密钥或赠送额度。保存本身不发起模型请求，测试连接和对话可能计费。
快速设置默认只读，发送截图需要另行勾选。对话和获准的截图可能发给所选服务商。
试用请使用虚构信息，避免发送敏感内容，遵守所在单位的数据使用规定。
"""


RELEASE_EXE = DIST / "bob-pilot.exe"
RELEASE_ZIP = DIST / "bob-pilot-0.2.0-windows-x64.zip"


def check_build_paths(exe):
    # Check both narrow and wide literals, including artifacts built by another user.
    markers = [str(Path.home()), str(DIST.parent), "/.cargo/", "/registry/src/", "/.rustup/"]
    lowered = exe.lower()
    for marker in markers:
        normalized = marker.lower().replace("\\", "/")
        for path in {normalized, normalized.replace("/", "\\")}:
            if any(path.encode(enc) in lowered for enc in ("utf-8", "utf-16le")):
                raise ValueError("Local build path detected. Rebuild with scripts/build-rs.ps1.")
    for data in (lowered, lowered.replace(b"\x00", b"")):
        if re.search(rb"[a-z]:[\\/]users[\\/]", data):
            raise ValueError("Windows profile path detected. Rebuild with scripts/build-rs.ps1.")


def main():
    parser = ArgumentParser()
    parser.add_argument("--release", action="store_true")
    release = parser.parse_args().release
    source, package = (RELEASE_EXE, RELEASE_ZIP) if release else (CANDIDATE, PACKAGE)
    exe = source.read_bytes()
    title = "BobPilot  ·  Windows x64\nP22d  单文件正式版" if release else "BobPilot  ·  Windows x64 试用版\n单文件试用候选版"
    guide = (title + GUIDE).replace("\n", "\r\n").encode("utf-8-sig")
    if not exe.startswith(b"MZ"):
        raise ValueError("Expected a Windows executable")
    check_build_paths(exe)
    with ZipFile(package, "w", ZIP_DEFLATED, compresslevel=9) as out:
        out.writestr("bob-pilot.exe", exe)
        out.writestr("初次使用.txt", guide)
    with ZipFile(package) as out:
        assert out.namelist() == ["bob-pilot.exe", "初次使用.txt"]
        assert out.read("bob-pilot.exe") == exe
        assert out.read("初次使用.txt") == guide
    for p in [source, package]:
        print(p.name, p.stat().st_size, sha256(p.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
