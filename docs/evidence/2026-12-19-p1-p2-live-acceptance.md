# P1/P2 实机人工验收证据（2026-12-19）

> 验证设备：用户本机 Windows 10（Python `3.13.7`），全程外部商业 API 消耗 **`$0.00`**。

## 1. 隔离工作浏览器（Edge Work Profile）

执行命令：
```powershell
cd d:\Code\bob-pilot; $env:PYTHONPATH="src"; python -X utf8 -m bob_pilot.cli browser-open --profile work --url https://www.feishu.cn/messenger/
```

实测结果：
- 隔离目录启动正常，不影响日常 Edge。
- 返回：`{"ok": true, "status": "ok", "message": "navigated"}`。
- 窗口保持打开等待人工登录/确认，按 `Enter` 后安全退出。

## 2. 微信 PC 4.0 零 UIA 前台只读截屏 + 隐私剪贴板草稿

执行命令：
```powershell
cd d:\Code\bob-pilot; $env:PYTHONPATH="src"; python -X utf8 -m bob_pilot.cli wechat-check --wait-seconds 3 --stage-draft "收到，我稍后核对一下。"
```

实测结果：
- 未置顶时正确拦截防遮挡（早期验收确认）。
- 3 秒倒计时内点击微信置顶后，返回：
  - `{"ok": true, "width": 1095, "height": 1014, "bytes": 177320, "saved_to_disk": false}`
  - 剪贴板草稿：`{"ok": true, "message": "draft_staged_to_clipboard", "char_count": 11, "privacy_flags_set": ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadClipboardDataToCloud"]}`
- 微信客户端：**0 崩溃、0 自动退出登录、0 UIA 遍历、0 自动发送**。
