# 高级设置窗口边缘与透明图标验证

2026-12-23，Windows，本地工作树基于 P22c（`45154ec`）。用户确认后发布为 P22c.1（Git 标签 `p22c.1`，程序版本沿用 0.2.0）。

- 普通窗口为原生缩放留出 4 像素。旧版注册窗口类时固定了初始画刷，主题变化只更新页面，关闭窗口还会释放仍被窗口类引用的画刷。当前由窗口线程按最新主题绘制边缘，复用系统画刷，关闭额外的 DWM 边线，保留缩放命中区。
- [透明图标](../assets/bob-pilot-icon-transparent.png)通过镜像半边贝塞尔曲线将箭尖、尾部凹口、中心和左上圆点对齐。鼠标箭头和点击圆点复用图标的透明遮罩，分别渲染。旧版图稿留作历史对照。

| 验证 | 结果 |
|---|---|
| `cargo test --offline --manifest-path rust/Cargo.toml` | 221 通过，0 失败，9 默认忽略。含原生底色与页面样式核对、对角线对称度和鼠标反馈。 |
| `scripts/regression-rs.ps1` | 20/20 组，共 124 项。 |
| `cargo test --offline --manifest-path rust/Cargo.toml console::win32_native::native_frame_follows_the_theme_and_reopens -- --ignored --exact --test-threads=1` | 单独运行通过。临时配置，WebView2 页面按钮深转浅，关闭重开后浅转深。两轮各调整大小、最大化和还原。窗口四边中点向内取样匹配预期底色，未注入系统键鼠。 |
| `scripts/check-icon.ps1 -Exe <测试程序>` | 从测试 EXE 核对 11 档资源字节、间隙透明、中心不透明与 Windows 加载尺寸。 |

未验证真实任务栏缓存、所有 DPI 与所有 Windows 版本的外框合成效果。

## 正式分发

发布前复跑上表测试，含隔离 WebView2 主题往返。使用 `scripts/build-rs.ps1 -Offline` 热同步，在线 MCP 不强制重启。稳定路径在临时状态目录下通过 MCP 自检（28 个工具）、doctor 和 HUD 400 ms 冒烟，退出码均为 0。两处正式 EXE 均通过 11 档图标检查。

| 文件 | 字节 | SHA-256 |
|---|---:|---|
| 分发、稳定安装与离线包内 EXE | 3408384 | `1C263ECD7F3C08692ACF2ECA3DFA6E8CB3C4AAF7D25D2AE412999E85B81079B4` |
| `dist/bob-pilot-0.2.0-windows-x64.zip` | 1510837 | `BAC66785B2DDF2B9AF3E0F00CA1113DAAA1B56BA362D86102E74437FFA7585C0` |

备份原 P22c 离线包。仅封装程序与原有公开模型快照，解压后逐文件校验。随包目录和空白状态目录分别返回 local 和 builtin，两种模式下的 MCP 自检及 doctor 均通过。GitHub 同步源码、文档和标签，分发包保留在本机。
