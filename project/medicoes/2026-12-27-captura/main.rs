//! Dirige o navegador a partir de um roteiro JSON em argv[1]. Cada passo imprime uma linha JSON.
use std::time::Duration;

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::browser::{
    GetBrowserCommandLineParams, SetDownloadBehaviorBehavior, SetDownloadBehaviorParams,
};
use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
use chromiumoxide::handler::viewport::Viewport;
use chromiumoxide::page::ScreenshotParams;
use futures::StreamExt;
use serde_json::{json, Value};
use tokio::io::AsyncBufReadExt;

fn say(value: Value) {
    println!("{value}");
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

async fn limit<T, E: std::fmt::Display>(
    seconds: u64,
    future: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, String> {
    match tokio::time::timeout(Duration::from_secs(seconds), future).await {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => Err("prazo estourado".to_string()),
    }
}

#[tokio::main]
async fn main() {
    let spec: Value = serde_json::from_str(&std::env::args().nth(1).expect("roteiro"))
        .expect("roteiro JSON");

    let mut builder = BrowserConfig::builder()
        .chrome_executable(text(&spec, "exe"))
        .user_data_dir(text(&spec, "profile"))
        .launch_timeout(Duration::from_secs(30))
        .request_timeout(Duration::from_secs(20))
        .surface_invalid_messages();
    if spec["no_sandbox"] == true {
        builder = builder.no_sandbox();
    }
    if spec["respect_https"] == true {
        builder = builder.respect_https_errors();
    }
    if spec["no_default_args"] == true {
        builder = builder.disable_default_args();
    }
    if let Some(width) = spec["width"].as_u64() {
        builder = builder.viewport(Viewport {
            width: width as u32,
            ..Viewport::default()
        });
    }
    for pair in spec["args"].as_array().into_iter().flatten() {
        let key = pair[0].as_str().unwrap_or_default().to_string();
        builder = match pair[1].as_str() {
            Some(value) => builder.arg((key.as_str(), value)),
            None => builder.arg(key),
        };
    }
    for pair in spec["env"].as_array().into_iter().flatten() {
        builder = builder.env(
            pair[0].as_str().unwrap_or_default(),
            pair[1].as_str().unwrap_or_default(),
        );
    }

    let launched = match builder.build() {
        Ok(config) => limit(40, Browser::launch(config)).await,
        Err(e) => Err(e),
    };
    let (mut browser, mut handler) = match launched {
        Ok(pair) => pair,
        Err(e) => {
            say(json!({"step": "launch", "ok": false, "error": e}));
            return;
        }
    };
    let events = tokio::spawn(async move {
        let mut invalid = 0u32;
        while let Some(event) = handler.next().await {
            if event.is_err() {
                invalid += 1;
                if invalid > 200 {
                    break;
                }
            }
        }
        invalid
    });
    say(json!({"step": "launch", "ok": true, "ws": browser.websocket_address()}));

    let page = match limit(20, browser.new_page("about:blank")).await {
        Ok(page) => page,
        Err(e) => {
            say(json!({"step": "page", "ok": false, "error": e}));
            return;
        }
    };

    let mut stdin = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    for step in spec["steps"].as_array().into_iter().flatten() {
        let kind = text(step, "do");
        let label = step["label"].clone();
        let outcome: Result<Value, String> = match kind {
            "goto" => limit(15, page.goto(text(step, "url")))
                .await
                .map(|_| Value::Null),
            "eval" => match EvaluateParams::builder()
                .expression(text(step, "js"))
                .await_promise(true)
                .return_by_value(true)
                .user_gesture(step["gesture"] == true)
                .build()
            {
                Ok(params) => limit(25, page.evaluate(params))
                    .await
                    .map(|r| r.value().cloned().unwrap_or(Value::Null)),
                Err(e) => Err(e),
            },
            "wait" => {
                tokio::time::sleep(Duration::from_millis(step["ms"].as_u64().unwrap_or(500))).await;
                Ok(Value::Null)
            }
            "shot" => {
                let params = ScreenshotParams::builder().full_page(true).build();
                match limit(25, page.screenshot(params)).await {
                    Ok(png) => std::fs::write(text(step, "path"), png)
                        .map(|_| Value::Null)
                        .map_err(|e| e.to_string()),
                    Err(e) => Err(e),
                }
            }
            "cmdline" => limit(10, browser.execute(GetBrowserCommandLineParams::default()))
                .await
                .map(|r| json!(r.result.arguments)),
            "deny_downloads" => limit(
                10,
                browser.execute(SetDownloadBehaviorParams::new(
                    SetDownloadBehaviorBehavior::Deny,
                )),
            )
            .await
            .map(|_| Value::Null),
            "pages" => limit(10, browser.fetch_targets())
                .await
                .map(|t| json!(t.iter().filter(|t| t.r#type == "page").count())),
            // Para o script inspecionar os processos: espera uma linha na entrada.
            "hold" => {
                say(json!({"step": "waiting"}));
                stdin.next_line().await.map(|_| Value::Null).map_err(|e| e.to_string())
            }
            other => Err(format!("passo desconhecido: {other}")),
        };
        match outcome {
            Ok(value) => say(json!({"step": kind, "label": label, "ok": true, "value": value})),
            Err(e) => say(json!({"step": kind, "label": label, "ok": false, "error": e})),
        }
    }

    match text(&spec, "end") {
        "kill" => {
            let _ = browser.kill().await;
        }
        "drop" => {}
        _ => {
            let _ = limit(10, browser.close()).await;
            let _ = limit(10, browser.wait()).await;
        }
    }
    drop(browser);
    let invalid = tokio::time::timeout(Duration::from_secs(5), events).await;
    say(json!({"step": "end", "invalid_messages": invalid.ok().and_then(Result::ok)}));
}
