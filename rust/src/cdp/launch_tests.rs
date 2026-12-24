use super::*;
use crate::win32_desktop::{browser_command, build_clean_edge_args, find_native_edge_exe};
use std::net::TcpListener;

#[test]
fn tab_creation_rejected_never_navigates_an_existing_page() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut request = String::new();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(&mut socket), &mut request)
            .unwrap();
        assert!(request.starts_with("PUT /json/new?about%3Ablank "));
        socket
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
    });
    let result = navigate_new_tab("https://example.invalid/private".to_string(), port);
    server.join().unwrap();
    assert_eq!(result["status"], "cdp_no_tab");
    assert_eq!(result["execution_status"], "failed");
    assert!(!result.to_string().contains("private"));
}

// Never target a pre-existing browser. The endpoint comes exclusively from the
// temporary profile created by this child. No default port or user profile.
#[test]
#[ignore = "uses installed Edge in a temporary headless loopback fixture"]
fn edge_loopback_single_navigation() {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("test profile");
    std::fs::create_dir(&profile).unwrap();
    let mut browser = browser_command(&find_native_edge_exe().expect("Edge required"))
        .args([
            "--headless=new",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-sync",
            "--disable-extensions",
            "--disable-default-apps",
            "--proxy-server=http://127.0.0.1:9",
            "--proxy-bypass-list=127.0.0.1",
            "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
        ])
        .args(build_clean_edge_args(&profile, 0, "about:blank"))
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    let (port, ws) = loop {
        if let Ok(data) = std::fs::read_to_string(profile.join("DevToolsActivePort")) {
            let mut lines = data.lines();
            if let (Some(Ok(port)), Some(path)) =
                (lines.next().map(str::parse::<u16>), lines.next())
            {
                if port > 0 && path.starts_with("/devtools/browser/") {
                    break (port, format!("ws://127.0.0.1:{port}{path}"));
                }
            }
        }
        if Instant::now() >= deadline {
            let _ = browser.kill();
            let _ = browser.wait();
            panic!("temporary Edge did not signal readiness");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let checked = std::panic::catch_unwind(|| {
        let site = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/fixture", site.local_addr().unwrap());
        site.set_nonblocking(true).unwrap();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = done.clone();
        let server = std::thread::spawn(move || {
            let mut visits = 0;
            let deadline = Instant::now() + Duration::from_secs(15);
            while !stop.load(std::sync::atomic::Ordering::Acquire) && Instant::now() < deadline {
                if let Ok((mut socket, _)) = site.accept() {
                    socket
                        .set_read_timeout(Some(Duration::from_millis(250)))
                        .unwrap();
                    let mut request = [0; 4096];
                    if let Ok(n) = socket.read(&mut request) {
                        if request[..n].starts_with(b"GET /fixture ") {
                            visits += 1;
                        }
                        let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>Fixture</title>");
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            visits
        });
        let result = navigate_new_tab(url, port);
        done.store(true, std::sync::atomic::Ordering::Release);
        let visits = server.join().unwrap();
        assert_eq!(
            result["execution_status"], "confirmed",
            "{}",
            result["status"]
        );
        assert_eq!(result["title"], "Fixture");
        assert_eq!(visits, 1);
        assert!(list_page_targets(port)
            .unwrap()
            .iter()
            .any(|p| p["url"] == "about:blank"));
    });
    if let Ok(mut c) = CdpWsClient::connect(&ws) {
        let _ = c.send_command("Browser.close", json!({}));
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while browser.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = browser.kill();
            let _ = browser.wait();
            panic!("temporary headless Edge did not exit");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if let Err(error) = checked {
        std::panic::resume_unwind(error);
    }
}
