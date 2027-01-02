//! Os comandos que chamam o provedor, pelo IPC do runtime de teste do Tauri (ADR 0010 e 0013):
//! projeto registrado, prévia, provedor HTTP local e o registro conferido depois.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use herald_app_lib::ai::{PREVIEW_STALE, PROFILE_CHANGED};
use herald_app_lib::configure;
use herald_app_lib::projects::DataDir;
use herald_store::{ProjectId, Store};
use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, MockRuntime, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Base(PathBuf);

impl Base {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "herald-regenerate-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("repo")).expect("pasta do projeto");
        fs::write(dir.join("repo/README.md"), "# produto").expect("README");
        Self(dir)
    }

    fn store(&self) -> Store {
        Store::open(&self.0.join("data")).expect("abrir registro")
    }

    fn register(&self) -> i64 {
        let root = fs::canonicalize(self.0.join("repo")).expect("canonicalizar");
        self.store().add(&root).expect("registrar").get()
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn window(base: &Base) -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = configure(mock_builder())
        .build(tauri::generate_context!())
        .expect("montar o app");
    let dir: DataDir = Ok(base.0.join("data"));
    app.manage(Arc::new(dir));
    let webview = app.get_webview_window("main").unwrap_or_else(|| {
        WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("criar a janela main")
    });
    (app, webview)
}

fn ask(webview: &WebviewWindow<MockRuntime>, cmd: &str, body: Value) -> Result<Value, Value> {
    get_ipc_response(
        webview,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("url"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|reply| reply.deserialize::<Value>().expect("JSON da resposta"))
}

/// Lê cabeçalhos e corpo inteiros: responder com corpo por ler faz o cliente ver um reset.
fn read_request(stream: &mut TcpStream) {
    let mut request = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if request.len() >= end + 4 + length {
                return;
            }
        }
        match stream.read(&mut chunk) {
            Ok(n) if n > 0 => request.extend_from_slice(&chunk[..n]),
            _ => return,
        }
    }
}

/// Atende UM pedido com `section` como resposta do modelo; devolve se algum pedido chegou.
fn serve_once(section: &Value) -> (String, JoinHandle<bool>) {
    serve_once_after(section, || {})
}

/// [`serve_once`] que roda `before_reply` com o pedido já recebido e ainda sem resposta: é o que
/// acontece no registro enquanto o modelo escreve.
fn serve_once_after(
    section: &Value,
    before_reply: impl FnOnce() + Send + 'static,
) -> (String, JoinHandle<bool>) {
    let body = json!({"choices": [{"message": {"content": section.to_string()}}]}).to_string();
    let listener = TcpListener::bind("127.0.0.1:0").expect("ouvir");
    listener.set_nonblocking(true).expect("nonblocking");
    let address = listener.local_addr().expect("endereço");
    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
                read_request(&mut stream);
                before_reply();
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    });
    (format!("http://{address}/v1"), handle)
}

fn audience() -> Value {
    json!({
        "target_audience": {"text": "publico novo", "basis": "inferred"},
        "customer_profiles": [],
        "user_pain_points": []
    })
}

#[test]
fn regenerating_returns_the_section_and_writes_nothing() {
    let base = Base::new();
    let id = base.register();
    let (url, server) = serve_once(&audience());
    let config = json!({"provider": "ollama", "base_url": url, "model": "m"});
    let (_app, webview) = window(&base);
    ask(&webview, "save_provider", json!({"config": config})).expect("salvar provedor");
    let preview =
        ask(&webview, "preview_profile", json!({"id": id, "limits": {}})).expect("prévia");

    // Recusado antes de sair qualquer coisa: o servidor só atende o pedido seguinte.
    let stale = ask(
        &webview,
        "regenerate_section",
        json!({"id": id, "section": "audience", "limits": {}, "token": "outro", "expected": config}),
    );
    assert_eq!(stale, Err(json!(PREVIEW_STALE)));

    let reply = ask(
        &webview,
        "regenerate_section",
        json!({
            "id": id,
            "section": "audience",
            "limits": {},
            "token": preview["token"],
            "expected": config,
        }),
    );
    assert_eq!(reply, Ok(audience()));
    assert!(
        server.join().expect("servidor"),
        "o provedor não foi chamado"
    );

    let store = base.store();
    let project = ProjectId::new(id);
    assert_eq!(store.profile(project).expect("ler"), None);
    assert!(!store.first_send_done(project).expect("marca"));
}

#[test]
fn regenerating_without_the_preview_token_is_refused_by_the_command() {
    let base = Base::new();
    let id = base.register();
    let (_app, webview) = window(&base);
    let config = json!({"provider": "ollama", "base_url": "http://127.0.0.1:9/v1", "model": "m"});
    ask(&webview, "save_provider", json!({"config": config})).expect("salvar provedor");

    let reply = ask(
        &webview,
        "regenerate_section",
        json!({"id": id, "section": "audience", "limits": {}, "expected": config}),
    );
    let refusal = reply.expect_err("sem token o comando precisa recusar");
    assert!(
        refusal.to_string().contains("missing required key token"),
        "{refusal}"
    );
}

#[test]
fn regenerating_leaves_the_saved_profile_byte_for_byte() {
    let base = Base::new();
    let id = base.register();
    let project = ProjectId::new(id);
    base.store()
        .save_sent_profile(project, None, b"perfil guardado, intocado")
        .expect("gravar");
    let (url, server) = serve_once(&audience());
    let config = json!({"provider": "ollama", "base_url": url, "model": "m"});
    let (_app, webview) = window(&base);
    ask(&webview, "save_provider", json!({"config": config})).expect("salvar provedor");
    let preview =
        ask(&webview, "preview_profile", json!({"id": id, "limits": {}})).expect("prévia");

    let reply = ask(
        &webview,
        "regenerate_section",
        json!({
            "id": id,
            "section": "audience",
            "limits": {},
            "token": preview["token"],
            "expected": config,
        }),
    );
    assert_eq!(reply, Ok(audience()));
    assert!(server.join().expect("servidor"));
    assert_eq!(
        base.store().profile(project).expect("ler").as_deref(),
        Some(&b"perfil guardado, intocado"[..])
    );
}

fn confirmed_profile() -> Value {
    let one = json!({"text": "Herald", "basis": "confirmed"});
    json!({
        "identity": {
            "product_name": one, "short_description": one,
            "detailed_description": one, "product_category": one
        },
        "problem_and_solution": {
            "main_problem": one, "proposed_solution": one, "main_use_cases": []
        },
        "features": {
            "main_features": [], "secondary_features": [], "most_marketable_features": []
        },
        "audience": {"target_audience": one, "customer_profiles": [], "user_pain_points": []},
        "positioning": {
            "differentiators": [], "evidenced_advantages": [],
            "suggested_positioning": one, "marketing_angles": []
        },
        "marketing_recommendations": {
            "advertising_approaches": [], "content_themes": [], "features_to_promote_first": []
        }
    })
}

/// Os argumentos com os nomes que a tela manda; a gravação é conferida byte a byte.
#[test]
fn generating_marketing_returns_the_pack_and_writes_nothing() {
    let pack = json!({
        "headlines": ["um"], "subheadlines": [], "short_descriptions": [],
        "long_descriptions": [], "ads": [], "captions": [], "calls_to_action": [],
        "features": [], "slogans": []
    });
    for (reply, expected_error) in [
        (pack.clone(), None),
        (
            json!({"headlines": []}),
            Some("o provedor devolveu textos fora do formato esperado; tente de novo ou use outro modelo"),
        ),
    ] {
        let base = Base::new();
        let id = base.register();
        let project = ProjectId::new(id);
        // Indentado de propósito: regravar o perfil mudaria os bytes. A marca de 1º envio nasce
        // ligada em todo perfil que o app grava; este teste não monta uma linha com ela desligada.
        let stored = serde_json::to_vec_pretty(&confirmed_profile()).expect("bytes");
        base.store()
            .save_sent_profile(project, None, &stored)
            .expect("gravar");
        let (url, server) = serve_once(&reply);
        let config = json!({"provider": "ollama", "base_url": url, "model": "m"});
        let (_app, webview) = window(&base);
        ask(&webview, "save_provider", json!({"config": config})).expect("salvar provedor");

        let got = ask(
            &webview,
            "generate_marketing",
            json!({
                "id": id,
                "language": "pt-BR",
                "style": "direct_response",
                "provider": config,
                "profile": confirmed_profile(),
            }),
        );
        match expected_error {
            None => assert_eq!(got, Ok(pack.clone())),
            Some(text) => assert_eq!(got, Err(json!(text))),
        }
        assert!(
            server.join().expect("servidor"),
            "o provedor não foi chamado"
        );
        assert_eq!(
            base.store().profile(project).expect("ler").as_deref(),
            Some(stored.as_slice())
        );
    }
}

fn profile_named(name: &str) -> Value {
    let mut profile = confirmed_profile();
    profile["identity"]["product_name"]["text"] = json!(name);
    profile
}

/// Os bytes como o comando os grava, para a comparação byte a byte.
fn profile_bytes(name: &str) -> Vec<u8> {
    serde_json::to_vec(&profile_named(name)).expect("bytes")
}

/// `generate_profile` inteiro sobre um perfil já salvo, com o que `during` fizer no registro entre
/// o pedido sair e a resposta chegar. Devolve a resposta do comando e o projeto.
fn generate_over_a_saved_profile(
    base: &Base,
    during: impl FnOnce() + Send + 'static,
) -> (Result<Value, Value>, ProjectId) {
    let id = base.register();
    let project = ProjectId::new(id);
    base.store()
        .save_sent_profile(project, None, &profile_bytes("antes"))
        .expect("perfil de antes");
    let (url, server) = serve_once_after(&profile_named("gerado"), during);
    let config = json!({"provider": "ollama", "base_url": url, "model": "m"});
    let (_app, webview) = window(base);
    ask(&webview, "save_provider", json!({"config": config})).expect("salvar provedor");
    let reply = ask(
        &webview,
        "generate_profile",
        json!({"id": id, "limits": {}, "expected": config}),
    );
    assert!(
        server.join().expect("servidor"),
        "o provedor não foi chamado"
    );
    (reply, project)
}

fn product_name(base: &Base, project: ProjectId) -> Value {
    let bytes = base.store().profile(project).expect("ler").expect("perfil");
    let profile: Value = serde_json::from_slice(&bytes).expect("JSON");
    profile["identity"]["product_name"]["text"].clone()
}

#[test]
fn generating_over_an_unchanged_profile_replaces_it() {
    let base = Base::new();
    let (reply, project) = generate_over_a_saved_profile(&base, || {});
    assert_eq!(reply.map(|_| ()), Ok(()));
    assert_eq!(product_name(&base, project), json!("gerado"));
}

#[test]
fn generating_does_not_write_over_an_edit_saved_while_the_model_answered() {
    let base = Base::new();
    let data = base.0.join("data");
    let (reply, project) = generate_over_a_saved_profile(&base, move || {
        let store = Store::open(&data).expect("abrir registro");
        let project = store.list().expect("list")[0].id;
        assert_eq!(
            store.replace_profile(project, &profile_bytes("antes"), &profile_bytes("minha")),
            Ok(true),
            "a edição precisa valer"
        );
    });
    assert_eq!(
        reply,
        Err(json!(
            "o perfil salvo mudou enquanto a resposta era gerada: a resposta nova foi descartada e o perfil salvo continua como está"
        ))
    );
    assert_eq!(product_name(&base, project), json!("minha"));
}

#[test]
fn the_conflict_text_serves_the_edit_and_the_proposal() {
    assert_eq!(
        PROFILE_CHANGED,
        "o perfil salvo mudou: nada foi gravado; copie o que quiser manter e clique em Cancelar para ver o atual"
    );
}
