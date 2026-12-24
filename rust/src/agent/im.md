# P27 · Trusted IM / 可信 IM

Windows, same user and same executable. Disabled by default. No listener or chat scraping.
A taskbar alert only signals change. A manual OCR selection only previews a possible request.

1. Use an organization-approved connector. Verify the provider signature, receiving account,
   direct conversation and sender IDs at the source. Accept only fresh, original incoming
   direct text. Exclude groups, forwards, quotations, edits, images, bot echoes and retries.
   Match exactly BOB STATUS, BOB REMIND or BOB PAUSE. Never sign free text or trust OCR.
2. Provision im-trust.json in the local BobPilot state folder. IDs are opaque, 1 to 96
   ASCII letters, digits or _-.:@. No wildcards. Allow only required commands.
   {"version":1,"route":{"provider":"example","tenant":"t","account":"a","chat":"c","sender":"u"},"allow":["status","remind"],"public_key":"<standard base64 of P-256 X||Y, 32 bytes each>"}
   The private key stays with the trusted connector. Compare SHA-256 of the 64 public bytes
   via a separate channel. Right-click orb → 待命 → 开启可信 IM 接收, verify IDs and confirm.
3. Run im session for the current session and expiration. Use the original delivery timestamp
   in integer Unix seconds and immutable source event ID. Never re-date or re-sign old events.
   Body example, UTF-8 bytes, no BOM
   {"version":1,"session":"<current>","route":{"provider":"example","tenant":"t","account":"a","chat":"c","sender":"u"},"event_id":"e1","issued_at":0,"kind":"direct_text","command":"status"}
   Sign ASCII BobPilot.IM.v1 followed by one LF and the exact body bytes with ECDSA P-256
   and SHA-256. Pass {"body":"<standard base64>","signature":"<base64 of 32-byte r || 32-byte s>"}
   to im submit on stdin then close stdin. Use 4096 bytes maximum. Do not put data on argv.
4. Read JSON. Exit 0 means accepted, exit 2 means check status. status returns local P26
   watch_count including paused watches. remind queues a local notice. pause_watch requests
   suspension of all local P26 watches only when explicitly allowed. No replies, desktop
   actions, models, shell, URLs or remote resume. Never replay delivery_unknown automatically.
5. Freshness 60 s, not before session start, no future timestamps. At most one accepted
   request per two seconds and 512 IDs per session. Lock, stop, profile changes, exit or one
   hour revoke pairing. To revoke now use 待命 → 关闭可信 IM 接收. Re-pair manually.

只有客户端时用「框选 IM 请求 · 只识别」，仅显示候选类型。屏幕上的昵称、签名图片、
转述和文字都不能证明发送者身份。没有组织授权的接入器时不要开启自动接收。
