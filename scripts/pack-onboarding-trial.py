"""Build a standalone ZIP from one selected EXE. No profile or dist glob."""
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import re
from zipfile import ZipFile, ZIP_DEFLATED

DIST = Path(__file__).resolve().parents[1] / "dist"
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
未配置时小球静止，整个小球缓慢明暗变化。点小球或「点我配置 AI」即可继续。
保存后可自行选择「测试连接」，然后点击「回到桌宠」。

3  试一句话

点击小球，问问「你能帮我做什么？」
右键小球，打开「高级设置与模型」，可以切换模型或调整权限。

本包不含密钥或赠送额度。保存本身不发起模型请求，测试连接和对话可能计费。
视觉模型会收到与任务相关的屏幕画面。需要操作电脑时，选择「允许并记住」「仅本次」或「取消」。
右键小球即可关闭自动操作。输入「教我做」可让助手提供指引。
打开未读会话可能标记已读，请在本机确认范围。

4  回看刚才的回答

把鼠标移回小球，输入框和本次运行的上一轮回复会一起展开。
右键小球选「问答历史」，可以查看以前的对话。排障和导出请打开「高级设置 → 诊断与日志」。
本机加密保存对话 7 天、临时文字 2 小时、步骤 24 小时。诊断报告由你主动导出，请自行保管。
初次试用建议使用虚构信息，避免发送敏感内容，遵守所在单位的数据使用规定。
"""


RELEASE_EXE = DIST / "bob-pilot.exe"
_manifest = (DIST.parent / "rust" / "Cargo.toml").read_text(encoding="utf-8")
RELEASE_VERSION = re.search(r'(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"', _manifest).group(1)
RELEASE_ZIP = DIST / f"bob-pilot-{RELEASE_VERSION}-windows-x64.zip"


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


def trial_paths():
    parser = ArgumentParser()
    target = parser.add_mutually_exclusive_group()
    target.add_argument("--release", action="store_true")
    target.add_argument("--candidate", choices=["p23", "p23a", "p23b", "p23c", "p23d", "p24", "p26", "p26b", "p27", "p27b", "p27c", "p28", "p28b", "p28c", "p28d", "p28e", "p28f", "p28g", "p28h", "p29", "p30", "p31", "p32", "p32b", "p32c", "p32d", "p33", "p34","p35","p35b","p35c","p35d","p35e","p35f","p36","p36b","p36c","p36d"], default="p23")
    args = parser.parse_args()
    if args.release:
        return RELEASE_EXE, RELEASE_ZIP
    tag = args.candidate
    return DIST / f"bob-pilot-{tag}-preview.exe", DIST / f"BobPilot-P{tag[1:]}-Windows-x64-Trial.zip"


def main():
    source, package = trial_paths()
    release = source == RELEASE_EXE
    exe = source.read_bytes()
    title = f"BobPilot  ·  Windows x64\n单文件正式版 · {RELEASE_VERSION}" if release else "BobPilot  ·  Windows x64 试用版\n单文件试用候选版"
    if source.name == "bob-pilot-p30-preview.exe":
        title += "\nP30 · 先退出旧桌宠。"
    if source.name == "bob-pilot-p29-preview.exe":
        title += "\nP29 · 请先退出旧桌宠。右键小球，确认调试历史首行显示 P29。"
    if source.name == "bob-pilot-p28h-preview.exe":
        title += "\nP28h · 请先正常退出旧桌宠。打开后右键小球，确认调试历史首行显示 P28h。"
    if source.name == "bob-pilot-p31-preview.exe":
        title += "\nP31 · 请先从小球菜单退出旧版。重启后移回小球可查看最近一次回答。"
    if source.name in ("bob-pilot-p32-preview.exe","bob-pilot-p32b-preview.exe","bob-pilot-p32c-preview.exe","bob-pilot-p32d-preview.exe","bob-pilot-p33-preview.exe","bob-pilot-p34-preview.exe","bob-pilot-p35-preview.exe","bob-pilot-p35b-preview.exe","bob-pilot-p35c-preview.exe","bob-pilot-p35d-preview.exe","bob-pilot-p35e-preview.exe","bob-pilot-p35f-preview.exe","bob-pilot-p36-preview.exe","bob-pilot-p36b-preview.exe","bob-pilot-p36c-preview.exe","bob-pilot-p36d-preview.exe"):
        title += "\nP32 · 请先正常退出旧版。结果不明时，请先核对目标，再在小球输入 /review。"
    body = GUIDE
    if source.name.startswith(("bob-pilot-p35","bob-pilot-p36")) and source.name.endswith("-preview.exe"):
        candidate = source.name.split("-")[2]
        title = title.replace("P32 ·", f"{candidate.capitalize()} ·")
    if source.name == "bob-pilot-p34-preview.exe":
        title = title.replace("P32 ·", "P34 ·")
    if source.name == "bob-pilot-p33-preview.exe":
        title = title.replace("P32 ·", "P33 ·")
    if release or source.name in ("bob-pilot-p31-preview.exe", "bob-pilot-p32-preview.exe", "bob-pilot-p32b-preview.exe","bob-pilot-p32c-preview.exe","bob-pilot-p32d-preview.exe","bob-pilot-p33-preview.exe","bob-pilot-p34-preview.exe","bob-pilot-p35-preview.exe","bob-pilot-p35b-preview.exe","bob-pilot-p35c-preview.exe","bob-pilot-p35d-preview.exe","bob-pilot-p35e-preview.exe","bob-pilot-p35f-preview.exe","bob-pilot-p36-preview.exe","bob-pilot-p36b-preview.exe","bob-pilot-p36c-preview.exe","bob-pilot-p36d-preview.exe"):
        body = body.replace("本次运行的上一轮回复会一起展开。", "上一次保存的回复会一起展开，重启后也可以回看。")
        body = body.replace("可以查看以前的对话。", "按本地时间查看记录。点卡片底部两侧翻页，点中间页码打开目录。\n点「搜索」补充关键词后按回车，仅在本机查找。旧版已截短的回答无法补回。\n")
    if release:
        body += """
5  需要中途接着做的长任务

开始时输入「/track 任务内容」，例如「/track 核对当前工作表中的未结款项」。
意外退出后重新打开小球，输入「/recover」查看可接续的任务，再输入「/recover 编号 当前目标」。
断点在本机加密保存，默认有效期为 2 小时。主动停止会清除断点。
恢复时会先核对目标。遇到保存、提交等结果不明的操作，请先检查实际结果，避免重复执行。
"""
    guide = (title + body).replace("\n", "\r\n").encode("utf-8-sig")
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
