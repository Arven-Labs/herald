//! MEDIÇÃO da 5c-2, para ser lida no log do CI. NÃO MESCLAR: termina em `panic!` de propósito.
#![allow(warnings, clippy::all, clippy::pedantic)]

use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::browser::{
    PermissionDescriptor, PermissionSetting, SetPermissionParams,
};
use chromiumoxide::cdp::browser_protocol::emulation::SetTouchEmulationEnabledParams;
use chromiumoxide::cdp::browser_protocol::input::{
    DispatchMouseEventParams, DispatchMouseEventType, MouseButton,
};
use chromiumoxide::cdp::browser_protocol::page::{CaptureScreenshotParams, Viewport as Clip};
use chromiumoxide::cdp::browser_protocol::target::GetTargetsParams;
use chromiumoxide::handler::viewport::Viewport;
use chromiumoxide::page::Page;
use futures_util::StreamExt;

use crate::browser::our_args;
use crate::browser_tests::Dir;

const PAGES: [(&str, &str); 4] = [
    (
        "/vh",
        "<!doctype html><link rel=icon href=data:,><body style=margin:0>\
         <div style='height:100vh;background:#f00'></div><div style='height:2000px;background:#00f'></div>\
         <script>window.log=[];addEventListener('resize',()=>log.push(innerWidth+'x'+innerHeight))</script>",
    ),
    (
        "/bands",
        "<!doctype html><link rel=icon href=data:,><body style=margin:0><script>\
         for(let i=0;i<20;i++){const d=document.createElement('div');\
         d.style.cssText='height:1000px;background:rgb('+(i*12)+',100,'+(255-i*12)+')';document.body.append(d)}</script>",
    ),
    (
        "/noise",
        "<!doctype html><link rel=icon href=data:,><body style=margin:0><script>let s=1;\
         for(let i=0;i<16;i++){const c=document.createElement('canvas');c.width=3840;c.height=1024;\
         c.style.display='block';const x=c.getContext('2d');const d=x.createImageData(3840,1024);\
         const w=new Uint32Array(d.data.buffer);for(let j=0;j<w.length;j++){s^=s<<13;s^=s>>>17;s^=s<<5;w[j]=s|0xff000000}\
         x.putImageData(d,0,0);document.body.append(c)}</script>",
    ),
    (
        "/popup",
        "<!doctype html><link rel=icon href=data:,><body style=margin:0>\
         <button style='position:absolute;left:0;top:0;width:200px;height:100px' onclick=\"window.open('/vh')\">a</button>\
         <a style='position:absolute;left:0;top:200px;width:200px;height:100px' href=/bands target=_blank>b</a>",
    ),
];

fn server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let mut buffer = [0_u8; 4096];
                let Ok(read @ 1..) = stream.read(&mut buffer) else {
                    return;
                };
                let head = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let body = PAGES.iter().find(|p| p.0 == path).map_or("", |p| p.1);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\
                     Content-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    addr
}

/// Soma do RSS dos processos com `needle` na linha de comando, em MB.
fn rss(needle: &str) -> u64 {
    fs::read_dir("/proc")
        .expect("proc")
        .flatten()
        .filter(|e| {
            fs::read(e.path().join("cmdline"))
                .is_ok_and(|l| String::from_utf8_lossy(&l).contains(needle))
        })
        .filter_map(|e| fs::read_to_string(e.path().join("status")).ok())
        .filter_map(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("VmRSS:"))
                .and_then(|v| v.trim().trim_end_matches(" kB").parse::<u64>().ok())
        })
        .sum::<u64>()
        / 1024
}

fn own_rss() -> u64 {
    fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches(" kB").parse::<u64>().ok())
        .unwrap_or(0)
        / 1024
}

async fn js(page: &Page, script: &str) -> String {
    match page.evaluate(script).await {
        Ok(result) => format!("{:?}", result.value()),
        Err(error) => format!("ERRO {error}"),
    }
}

async fn open(page: &Page, addr: SocketAddr, path: &str) {
    page.goto(format!("http://{addr}{path}"))
        .await
        .expect("goto");
    tokio::time::sleep(Duration::from_secs(1)).await;
}

async fn shot(page: &Page, width: f64, height: f64) -> Result<String, String> {
    let params = CaptureScreenshotParams::builder()
        .clip(Clip {
            x: 0.,
            y: 0.,
            width,
            height,
            scale: 1.,
        })
        .capture_beyond_viewport(true)
        .build();
    page.execute(params)
        .await
        .map(|r| AsRef::<str>::as_ref(&r.result.data).to_owned())
        .map_err(|e| e.to_string())
}

/// Lê pixels de um PNG em base64 dentro da própria página.
async fn pixels(page: &Page, data: &str, rows: &[u32]) -> String {
    let script = format!(
        "new Promise(done=>{{const i=new Image();i.onload=()=>{{const c=document.createElement('canvas');\
         c.width=1;c.height=1;const x=c.getContext('2d');done(i.width+'x'+i.height+' '+JSON.stringify({rows:?}.map(y=>{{\
         x.drawImage(i,10,y,1,1,0,0,1,1);return y+':'+Array.from(x.getImageData(0,0,1,1).data).slice(0,3)}})))}};\
         i.onerror=()=>done('erro ao ler');i.src='data:image/png;base64,{data}'}})"
    );
    js(page, &script).await
}

async fn measure(out: &mut String, width: u32, height: u32) {
    let chrome = ["/usr/lib/chromium/chromium", "/opt/google/chrome/chrome"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .expect("chrome");
    let profile = Dir::new();
    let needle = profile.0.to_string_lossy().into_owned();
    let mut builder = BrowserConfig::builder()
        .chrome_executable(&chrome)
        .user_data_dir(&profile.0)
        .disable_default_args()
        .viewport(Viewport {
            width,
            height,
            is_landscape: width > height,
            ..Viewport::default()
        })
        .request_timeout(Duration::from_secs(90));
    for (name, value) in our_args("127.0.0.1:1".parse().expect("addr")) {
        if name.starts_with("proxy") {
            continue;
        }
        builder = match value {
            Some(value) => builder.arg((name, value.as_str())),
            None => builder.arg(name),
        };
    }
    let (mut browser, mut handler) = Browser::launch(builder.build().expect("config"))
        .await
        .expect("launch");
    let events = tokio::spawn(async move { while handler.next().await.is_some() {} });
    let addr = server();
    let page = browser.new_page("about:blank").await.expect("page");
    let _ = writeln!(out, "=== viewport {width}x{height}");

    if width == 1280 {
        // Toque e orientação.
        let touch = "[matchMedia('(pointer: coarse)').matches,matchMedia('(hover: hover)').matches,'ontouchstart' in window,navigator.maxTouchPoints,screen.orientation.type].join()";
        open(&page, addr, "/vh").await;
        let _ = writeln!(out, "toque antes: {}", js(&page, touch).await);
        let off = page
            .execute(SetTouchEmulationEnabledParams::new(false))
            .await;
        let _ = writeln!(out, "desligar toque: {:?}", off.map(|_| ()));
        let _ = writeln!(out, "toque sem reload: {}", js(&page, touch).await);
        open(&page, addr, "/vh").await;
        let _ = writeln!(out, "toque depois do reload: {}", js(&page, touch).await);

        // 100vh.
        let metrics = page.layout_metrics().await.expect("metrics");
        let _ = writeln!(out, "vh content: {:?}", metrics.css_content_size);
        match shot(&page, 1280., 2800.).await {
            Ok(data) => {
                let _ = writeln!(
                    out,
                    "vh pixels: {}",
                    pixels(&page, &data, &[0, 799, 801, 2799]).await
                );
            }
            Err(e) => {
                let _ = writeln!(out, "vh ERRO {e}");
            }
        }
        let _ = writeln!(out, "vh resizes: {}", js(&page, "log.join(' ')").await);

        // Perto do teto.
        open(&page, addr, "/bands").await;
        for height in [16384., 16385.] {
            match shot(&page, 1280., height).await {
                Ok(data) => {
                    let rows = [10, 8010, 12010, 15010, 16010, 16383];
                    let _ = writeln!(out, "bands {height}: {}", pixels(&page, &data, &rows).await);
                }
                Err(e) => {
                    let _ = writeln!(out, "bands {height} ERRO {e}");
                }
            }
        }

        // Permissões.
        open(&page, addr, "/vh").await;
        for name in [
            "accelerometer",
            "gyroscope",
            "magnetometer",
            "ambient-light-sensor",
            "background-sync",
            "payment-handler",
            "screen-wake-lock",
            "geolocation",
            "notifications",
            "camera",
        ] {
            let query = format!(
                "navigator.permissions.query({{name:'{name}'}}).then(p=>p.state,e=>'query: '+e.message)"
            );
            let before = js(&page, &query).await;
            let set = browser
                .execute(SetPermissionParams::new(
                    PermissionDescriptor::new(name),
                    PermissionSetting::Denied,
                ))
                .await
                .map(|_| "ok".to_owned())
                .unwrap_or_else(|e| e.to_string());
            let after = js(&page, &query).await;
            let _ = writeln!(out, "perm {name}: antes {before} set {set} depois {after}");
        }
        let ask = "Promise.race([Notification.requestPermission(),new Promise(r=>setTimeout(()=>r('sem resposta'),3000))])";
        let _ = writeln!(out, "notification request: {}", js(&page, ask).await);

        // Janelas novas.
        open(&page, addr, "/popup").await;
        let count = || async {
            browser
                .execute(GetTargetsParams::default())
                .await
                .map(|r| {
                    r.result
                        .target_infos
                        .iter()
                        .map(|t| format!("{}:{}", t.r#type, t.url))
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_else(|e| e.to_string())
        };
        let _ = writeln!(out, "alvos antes: {}", count().await);
        let _ = writeln!(
            out,
            "open sem clique: {}",
            js(&page, "String(window.open('/vh'))").await
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
        let _ = writeln!(out, "alvos depois sem clique: {}", count().await);
        for (label, y) in [("botão window.open", 50.), ("link _blank", 250.)] {
            for kind in [
                DispatchMouseEventType::MousePressed,
                DispatchMouseEventType::MouseReleased,
            ] {
                let mut event = DispatchMouseEventParams::new(kind, 50., y);
                event.button = Some(MouseButton::Left);
                event.click_count = Some(1);
                let sent = page.execute(event).await;
                let _ = writeln!(out, "{label}: evento {:?}", sent.map(|_| ()));
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            let _ = writeln!(out, "{label}: alvos {}", count().await);
        }
    } else {
        // Pior caso de memória.
        open(&page, addr, "/noise").await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        let _ = writeln!(
            out,
            "rss antes: navegador {} MB, teste {} MB",
            rss(&needle),
            own_rss()
        );
        let done = Arc::new(AtomicBool::new(false));
        let watcher = {
            let (done, needle) = (done.clone(), needle.clone());
            thread::spawn(move || {
                let mut peak = (0, 0);
                while !done.load(Ordering::Relaxed) {
                    peak = (peak.0.max(rss(&needle)), peak.1.max(own_rss()));
                    thread::sleep(Duration::from_millis(100));
                }
                peak
            })
        };
        let start = Instant::now();
        let data = shot(&page, f64::from(width), 16384.).await;
        let took = start.elapsed();
        done.store(true, Ordering::Relaxed);
        let peak = watcher.join().expect("watcher");
        let _ = writeln!(
            out,
            "ruído 3840x16384: {:?}, base64 {:?} bytes, pico navegador {} MB, pico teste {} MB",
            took,
            data.as_ref().map(String::len),
            peak.0,
            peak.1
        );
    }
    let _ = browser.close().await;
    let _ = browser.wait().await;
    events.abort();
}

#[test]
fn medicao_5c2() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let mut out = String::new();
    runtime.block_on(async {
        measure(&mut out, 1280, 800).await;
        eprintln!("{out}");
        measure(&mut out, 3840, 2160).await;
    });
    panic!("MEDIÇÃO\n{out}");
}
