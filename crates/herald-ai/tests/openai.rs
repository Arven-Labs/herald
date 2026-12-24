//! Testes de contrato do cliente de chat (`herald_ai::openai`).
//!
//! Cada teste sobe um servidor HTTP/1.1 descartável em `127.0.0.1:0` (std, sem dependência) e
//! confere o pedido recebido e o resultado. Sem rede externa e sem chave real.

use std::collections::HashMap;
use std::future::Future;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use herald_ai::openai::{
    ChatRequest, Client, Error, Limits, LimitsError, LimitsSpec, Message, Role, Usage,
    CAP_RESPONSE_BYTES, CAP_TIMEOUT, DEFAULT_CONNECT_TIMEOUT, DEFAULT_MAX_RESPONSE_BYTES,
    DEFAULT_TOTAL_TIMEOUT,
};
use serde_json::{json, Value};

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

#[derive(Debug, Default)]
struct Captured {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

struct ResponseSpec {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    chunk_size: Option<usize>,
    between_chunks: Duration,
    delay: Duration,
}

impl ResponseSpec {
    fn json(body: String) -> Self {
        Self {
            status: "200 OK",
            headers: Vec::new(),
            body: body.into_bytes(),
            chunk_size: None,
            between_chunks: Duration::ZERO,
            delay: Duration::ZERO,
        }
    }

    fn status_json(status: &'static str, body: String) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into_bytes(),
            chunk_size: None,
            between_chunks: Duration::ZERO,
            delay: Duration::ZERO,
        }
    }

    fn with_header(mut self, name: &'static str, value: String) -> Self {
        self.headers.push((name, value));
        self
    }

    fn chunked(mut self, chunk_size: usize) -> Self {
        self.chunk_size = Some(chunk_size);
        self
    }

    fn slow_chunks(mut self, between_chunks: Duration) -> Self {
        self.between_chunks = between_chunks;
        self
    }

    fn delayed(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

fn ok_body() -> String {
    r#"{"choices":[{"message":{"content":"ok"}}]}"#.to_string()
}

fn json_with_len(len: usize) -> String {
    let base = r#"{"choices":[{"message":{"content":"ok"}}]}"#;
    assert!(base.len() <= len, "base maior que {len}");
    let mut body = String::with_capacity(len);
    body.push_str(base);
    while body.len() < len {
        body.push(' ');
    }
    body
}

fn sample_request() -> ChatRequest {
    ChatRequest {
        model: "modelo-teste".to_string(),
        messages: vec![
            Message {
                role: Role::System,
                content: "sistema".to_string(),
            },
            Message {
                role: Role::User,
                content: "usuario".to_string(),
            },
            Message {
                role: Role::Assistant,
                content: "assistente".to_string(),
            },
        ],
        response_format: None,
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

fn read_request(stream: &mut TcpStream) -> Captured {
    let mut buf = Vec::new();
    let mut pedaco = [0u8; 1024];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        let n = stream.read(&mut pedaco).unwrap();
        if n == 0 {
            return Captured::default();
        }
        buf.extend_from_slice(&pedaco[..n]);
    };
    let cabecalhos = String::from_utf8_lossy(&buf[..header_end - 4]).into_owned();
    let mut linhas = cabecalhos.split("\r\n");
    let linha = linhas.next().unwrap_or("");
    let mut partes = linha.split(' ');
    let method = partes.next().unwrap_or("").to_string();
    let path = partes.next().unwrap_or("").to_string();
    let mut headers = HashMap::new();
    for linha in linhas {
        if let Some((nome, valor)) = linha.split_once(':') {
            headers.insert(nome.trim().to_ascii_lowercase(), valor.trim().to_string());
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    while buf.len() < header_end + len {
        let n = stream.read(&mut pedaco).unwrap();
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&pedaco[..n]);
    }
    let body = buf[header_end..buf.len().min(header_end + len)].to_vec();
    Captured {
        method,
        path,
        headers,
        body,
    }
}

fn write_response(stream: &mut TcpStream, spec: &ResponseSpec) {
    let mut head = format!(
        "HTTP/1.1 {}\r\nContent-Type: application/json\r\nConnection: close\r\n",
        spec.status
    );
    for (nome, valor) in &spec.headers {
        head.push_str(&format!("{nome}: {valor}\r\n"));
    }
    if let Some(tamanho) = spec.chunk_size {
        head.push_str("Transfer-Encoding: chunked\r\n\r\n");
        let _ = stream.write_all(head.as_bytes());
        for (i, pedaco) in spec.body.chunks(tamanho).enumerate() {
            if i > 0 && !spec.between_chunks.is_zero() {
                thread::sleep(spec.between_chunks);
            }
            let _ = write!(stream, "{:x}\r\n", pedaco.len());
            let _ = stream.write_all(pedaco);
            let _ = stream.write_all(b"\r\n");
        }
        let _ = stream.write_all(b"0\r\n\r\n");
    } else {
        head.push_str(&format!("Content-Length: {}\r\n\r\n", spec.body.len()));
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&spec.body);
    }
    let _ = stream.flush();
}

fn accept_with_timeout(listener: &TcpListener) -> Option<TcpStream> {
    let prazo = Instant::now() + Duration::from_millis(800);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                return Some(stream);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= prazo {
                    return None;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    }
}

fn serve_once(spec: ResponseSpec) -> (String, JoinHandle<Captured>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let Some(mut stream) = accept_with_timeout(&listener) else {
            return Captured::default();
        };
        let capturado = read_request(&mut stream);
        if !spec.delay.is_zero() {
            thread::sleep(spec.delay);
        }
        write_response(&mut stream, &spec);
        capturado
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn endpoint_appends_chat_completions_with_or_without_trailing_slash() {
    for sufixo in ["/v1", "/v1/"] {
        let (addr, handle) = serve_once(ResponseSpec::json(ok_body()));
        let base = format!("{addr}{sufixo}");
        let resultado = block_on(async {
            let client = Client::new(&base).unwrap();
            client.complete(&sample_request(), None).await
        });
        let reply = resultado.unwrap_or_else(|e| panic!("base {sufixo}: {e:?}"));
        assert_eq!(reply.content, "ok");
        let capturado = handle.join().unwrap();
        assert_eq!(capturado.method, "POST", "base {sufixo}");
        assert_eq!(capturado.path, "/v1/chat/completions", "base {sufixo}");
    }
}

#[test]
fn endpoint_refuses_bad_scheme_userinfo_query_and_fragment() {
    let urls = [
        "ftp://exemplo.test/v1",
        "file:///tmp/v1",
        "http://usuario:segredo@exemplo.test/v1",
        "https://exemplo.test/v1?chave=segredo",
        "https://exemplo.test/v1#segredo",
        "http://usuario@exemplo.test/v1",
        "http://:segredo@exemplo.test/v1",
        "http://usuario:@exemplo.test/v1",
        "",
        "nao-e-url",
        "http://",
    ];
    let mut errados = Vec::new();
    for url in urls {
        match Client::new(url) {
            Err(e) if e == Error::Endpoint => {
                let texto = format!("{e} {e:?}");
                if e.to_string() != "o endereço do provedor não é aceito" {
                    errados.push(format!("{url}: texto {texto}"));
                }
                if texto.contains("segredo") {
                    errados.push(format!("{url}: vazou a URL em {texto}"));
                }
            }
            outro => errados.push(format!("{url}: {:?}", outro.map(|_| ()))),
        }
    }
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn endpoint_http_is_accepted_only_for_loopback_and_https_for_any_host() {
    let aceitas = [
        "http://localhost:11434/v1",
        "http://LOCALHOST:11434/v1",
        "http://127.0.0.1:11434/v1",
        "http://127.8.9.10:11434/v1",
        "http://[::1]:11434/v1",
        "http://[::1]/v1",
        "https://exemplo.test/v1",
    ];
    let mut erradas = Vec::new();
    for url in aceitas {
        if let Err(e) = Client::new(url) {
            erradas.push(format!("{url}: recusou ({e:?})"));
        }
    }
    assert!(erradas.is_empty(), "{erradas:#?}");

    let recusadas = [
        "http://exemplo.test/v1",
        "http://localhost.evil/v1",
        "http://127.0.0.1.evil/v1",
        "http://10.0.0.1/v1",
        "http://0.0.0.0/v1",
        "http://[::ffff:127.0.0.1]/v1",
    ];
    let mut erradas = Vec::new();
    for url in recusadas {
        match Client::new(url) {
            Err(Error::Insecure) => {
                let texto = Error::Insecure.to_string();
                if texto != "o provedor remoto precisa de https; http só é aceito em localhost" {
                    erradas.push(format!("{url}: texto {texto:?}"));
                }
            }
            outro => erradas.push(format!("{url}: {:?}", outro.map(|_| ()))),
        }
    }
    assert!(erradas.is_empty(), "{erradas:#?}");
}

#[test]
fn endpoint_origin_is_the_validated_origin_used_by_the_keyring_account() {
    use herald_ai::openai::endpoint_origin;

    let casos = [
        ("https://api.openai.com/v1/", "https://api.openai.com"),
        ("https://API.OpenAI.com:443/v1", "https://api.openai.com"),
        (
            "https://exemplo.test:8443/v1/x",
            "https://exemplo.test:8443",
        ),
        ("https://exemplo.test/v1", "https://exemplo.test"),
        ("https://exemplo.test/v2", "https://exemplo.test"),
        ("http://localhost:11434/v1", "http://localhost:11434"),
        ("http://127.0.0.1:11434/v1", "http://127.0.0.1:11434"),
        ("http://[::1]:11434/v1", "http://[::1]:11434"),
    ];
    let mut erradas = Vec::new();
    for (url, esperado) in casos {
        match endpoint_origin(url) {
            Ok(origin) if origin == esperado => {}
            outro => erradas.push(format!("{url}: {outro:?}, esperava {esperado}")),
        }
    }
    for url in [
        "http://exemplo.test/v1",
        "http://localhost.evil/v1",
        "ftp://exemplo.test/v1",
        "https://usuario:segredo@exemplo.test/v1",
        "https://exemplo.test/v1?x=1",
    ] {
        let esperado = if url.starts_with("http://") {
            Error::Insecure
        } else {
            Error::Endpoint
        };
        match endpoint_origin(url) {
            Err(e) if e == esperado => {}
            outro => erradas.push(format!("{url}: {outro:?}, esperava {esperado:?}")),
        }
    }
    assert!(erradas.is_empty(), "{erradas:#?}");
}

#[test]
fn request_is_json_with_model_roles_and_optional_format() {
    let formatos = [
        (
            Some(json!({"type": "json_object"})),
            Some(json!({"type": "json_object"})),
        ),
        (None, None),
    ];
    for (formato, esperado) in formatos {
        let (addr, handle) = serve_once(ResponseSpec::json(ok_body()));
        let mut request = sample_request();
        request.response_format = formato;
        let resultado = block_on(async {
            let client = Client::new(&addr).unwrap();
            client.complete(&request, None).await
        });
        resultado.unwrap_or_else(|e| panic!("falhou: {e:?}"));
        let capturado = handle.join().unwrap();
        assert_eq!(capturado.method, "POST");
        assert_eq!(
            capturado.headers.get("content-type").map(String::as_str),
            Some("application/json")
        );
        let body: Value = serde_json::from_slice(&capturado.body).unwrap();
        assert_eq!(body["model"], json!("modelo-teste"));
        assert_eq!(
            body["messages"][0],
            json!({"role": "system", "content": "sistema"})
        );
        assert_eq!(
            body["messages"][1],
            json!({"role": "user", "content": "usuario"})
        );
        assert_eq!(
            body["messages"][2],
            json!({"role": "assistant", "content": "assistente"})
        );
        match esperado {
            Some(valor) => assert_eq!(body["response_format"], valor),
            None => assert!(body.get("response_format").is_none(), "{body}"),
        }
    }
}

#[test]
fn authorization_header_only_with_a_key() {
    for chave in [Some("chave-de-teste"), None] {
        let (addr, handle) = serve_once(ResponseSpec::json(ok_body()));
        let resultado = block_on(async {
            let client = Client::new(&addr).unwrap();
            client.complete(&sample_request(), chave).await
        });
        resultado.unwrap_or_else(|e| panic!("chave {chave:?}: {e:?}"));
        let capturado = handle.join().unwrap();
        match chave {
            Some(k) => {
                let esperado = format!("Bearer {k}");
                assert_eq!(
                    capturado.headers.get("authorization").map(String::as_str),
                    Some(esperado.as_str())
                );
            }
            None => assert!(!capturado.headers.contains_key("authorization")),
        }
    }
}

#[test]
fn errors_and_debug_never_show_secret_or_body() {
    let chave = "chave-de-teste";
    let marcador = "marcador-do-corpo";
    let conteudo = "conteudo-confidencial";
    let mut request = sample_request();
    request.messages[0].content = conteudo.to_string();
    request.response_format = Some(json!({"type": "json_schema", "descricao": conteudo}));
    assert!(!format!("{request:?}").contains(conteudo));
    assert!(!format!("{:?}", request.messages[0]).contains(conteudo));

    let (addr, handle) = serve_once(ResponseSpec::status_json(
        "401 Unauthorized",
        format!("{{\"error\":\"{marcador}\"}}"),
    ));
    let resultado = block_on(async {
        let client = Client::new(&addr).unwrap();
        client.complete(&request, Some(chave)).await
    });
    let erro = resultado.expect_err("401 tem que falhar");
    assert_eq!(erro, Error::Unauthorized);
    for texto in [format!("{erro}"), format!("{erro:?}")] {
        assert!(!texto.contains(chave), "{texto}");
        assert!(!texto.contains(marcador), "{texto}");
    }
    handle.join().unwrap();

    let (addr, _) = serve_once(ResponseSpec::json(format!(
        "{{\"choices\":[{{\"message\":{{\"content\":\"{conteudo}\"}}}}]}}"
    )));
    let reply = block_on(async {
        let client = Client::new(&addr).unwrap();
        client.complete(&sample_request(), None).await
    })
    .expect("resposta válida");
    assert!(!format!("{reply:?}").contains(conteudo));

    let chave_ruim = "chave\nInjected: x";
    let (addr, _) = serve_once(ResponseSpec::json(ok_body()));
    let erro = block_on(async {
        let client = Client::new(&addr).unwrap();
        client.complete(&sample_request(), Some(chave_ruim)).await
    })
    .expect_err("chave com quebra de linha tem que falhar");
    assert_eq!(erro, Error::InvalidKey);
    let texto = format!("{erro} {erro:?}");
    assert_eq!(
        erro.to_string(),
        "a chave de API contém caracteres inválidos"
    );
    assert!(!texto.contains("Injected"), "{texto}");
    assert!(!texto.contains(chave_ruim), "{texto}");
}

#[test]
fn valid_completion_returns_content_and_optional_usage() {
    let cheio = r#"{"id":"x","choices":[{"index":0,"message":{"role":"assistant","content":"perfil pronto"},"finish_reason":"stop"},{"index":1,"message":{"role":"assistant","content":"segunda escolha"}}],"usage":{"prompt_tokens":12,"completion_tokens":34,"total_tokens":46},"extra":"ignorado"}"#.to_string();
    let (addr, handle) = serve_once(ResponseSpec::json(cheio));
    let reply = block_on(async {
        let client = Client::new(&addr).unwrap();
        client.complete(&sample_request(), None).await
    })
    .expect("resposta com usage");
    assert_eq!(reply.content, "perfil pronto");
    assert_eq!(
        reply.usage,
        Some(Usage {
            prompt_tokens: Some(12),
            completion_tokens: Some(34),
            total_tokens: Some(46),
        })
    );
    handle.join().unwrap();

    let (addr, _) = serve_once(ResponseSpec::json(ok_body()).chunked(8));
    let reply = block_on(async {
        let client = Client::new(&addr).unwrap();
        client.complete(&sample_request(), None).await
    })
    .expect("resposta chunked sem usage");
    assert_eq!(reply.content, "ok");
    assert_eq!(reply.usage, None);
}

#[test]
fn invalid_responses_are_malformed() {
    let bodies = [
        "nao-e-json",
        "{}",
        r#"{"choices":[]}"#,
        r#"{"choices":[{"message":{"content":null}}]}"#,
        r#"{"choices":[{"message":{"content":42}}]}"#,
        r#"{"choices":[{"message":{}}]}"#,
        r#"{"choices":[{"message":{"content":"ok"}}],"usage":42}"#,
        r#"{"choices":[{"message":{"content":"ok"}}],"usage":{"prompt_tokens":"12"}}"#,
    ];
    let mut errados = Vec::new();
    for body in bodies {
        let (addr, _) = serve_once(ResponseSpec::json(body.to_string()));
        let resultado = block_on(async {
            let client = Client::new(&addr).unwrap();
            client.complete(&sample_request(), None).await
        });
        match resultado {
            Err(Error::Malformed) => {}
            outro => errados.push(format!("{body} -> {:?}", outro.map(|reply| reply.content))),
        }
    }
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn status_codes_map_to_fixed_errors() {
    let marcador = "detalhe-do-provedor";
    let body = format!("{{\"error\":\"{marcador}\"}}");
    let casos: [(&'static str, Error, &'static str); 6] = [
        (
            "401 Unauthorized",
            Error::Unauthorized,
            "o provedor recusou a autenticação ou a permissão",
        ),
        (
            "403 Forbidden",
            Error::Unauthorized,
            "o provedor recusou a autenticação ou a permissão",
        ),
        (
            "429 Too Many Requests",
            Error::RateLimited,
            "o provedor limitou as requisições; tente de novo depois",
        ),
        (
            "400 Bad Request",
            Error::Status(400),
            "o provedor respondeu com erro HTTP 400",
        ),
        (
            "404 Not Found",
            Error::Status(404),
            "o provedor respondeu com erro HTTP 404",
        ),
        (
            "500 Internal Server Error",
            Error::Status(500),
            "o provedor respondeu com erro HTTP 500",
        ),
    ];
    let mut errados = Vec::new();
    for (status, esperado, texto) in casos {
        let (addr, _) = serve_once(ResponseSpec::status_json(status, body.clone()));
        let resultado = block_on(async {
            let client = Client::new(&addr).unwrap();
            client.complete(&sample_request(), None).await
        });
        match resultado {
            Err(erro) if erro == esperado => {
                if erro.to_string() != texto {
                    errados.push(format!(
                        "{status}: texto {:?}, esperado {texto:?}",
                        erro.to_string()
                    ));
                }
                if erro.to_string().contains(marcador) {
                    errados.push(format!("{status}: vazou corpo em {erro}"));
                }
            }
            outro => errados.push(format!("{status}: {:?}", outro.map(|reply| reply.content))),
        }
    }
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn redirect_is_not_followed() {
    let morto = TcpListener::bind("127.0.0.1:0").unwrap();
    let porta_morta = morto.local_addr().unwrap().port();
    drop(morto);
    let mut errados = Vec::new();
    for status in [
        "301 Moved Permanently",
        "302 Found",
        "307 Temporary Redirect",
    ] {
        let spec = ResponseSpec::status_json(status, String::new())
            .with_header("Location", format!("http://127.0.0.1:{porta_morta}/outra"));
        let (addr, _) = serve_once(spec);
        let resultado = block_on(async {
            let client = Client::new(&addr).unwrap();
            client.complete(&sample_request(), None).await
        });
        match resultado {
            Err(erro) if erro == Error::Redirect => {
                if erro.to_string() != "o provedor respondeu um redirecionamento, que não é seguido"
                {
                    errados.push(format!("{status}: texto {erro:?}"));
                }
            }
            outro => errados.push(format!("{status}: {:?}", outro.map(|reply| reply.content))),
        }
    }
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn response_at_the_limit_is_accepted_and_one_byte_over_is_too_large() {
    let cap = 128u64;
    let limite = Limits::new(LimitsSpec {
        max_response_bytes: cap,
        ..LimitsSpec::default()
    })
    .unwrap();
    let (addr, _) = serve_once(ResponseSpec::json(json_with_len(cap as usize)));
    let resultado = block_on(async {
        let client = Client::with_limits(&addr, limite).unwrap();
        client.complete(&sample_request(), None).await
    });
    let reply = resultado.unwrap_or_else(|e| panic!("no teto exato: {e:?}"));
    assert_eq!(reply.content, "ok");

    let (addr, _) = serve_once(ResponseSpec::json(json_with_len(cap as usize + 1)));
    let resultado = block_on(async {
        let client = Client::with_limits(&addr, limite).unwrap();
        client.complete(&sample_request(), None).await
    });
    assert_eq!(resultado.unwrap_err(), Error::TooLarge);
}

#[test]
fn response_limit_counts_bytes_across_chunks() {
    let cap = 64u64;
    let limite = Limits::new(LimitsSpec {
        max_response_bytes: cap,
        ..LimitsSpec::default()
    })
    .unwrap();
    let (addr, _) = serve_once(ResponseSpec::json(json_with_len(cap as usize + 8)).chunked(8));
    let resultado = block_on(async {
        let client = Client::with_limits(&addr, limite).unwrap();
        client.complete(&sample_request(), None).await
    });
    assert_eq!(resultado.unwrap_err(), Error::TooLarge);
}

#[test]
fn proxy_environment_is_ignored() {
    const CHILD: &str = "HERALD_AI_PROXY_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let (addr, handle) = serve_once(ResponseSpec::json(ok_body()));
        let resultado = block_on(async {
            let client = Client::new(&addr).unwrap();
            client.complete(&sample_request(), None).await
        });
        let reply = resultado.unwrap_or_else(|e| panic!("falhou com proxy de ambiente: {e:?}"));
        assert_eq!(reply.content, "ok");
        let capturado = handle.join().unwrap();
        assert_eq!(capturado.path, "/chat/completions");
        println!("FILHO_PROXY_OK");
        return;
    }
    let morto = TcpListener::bind("127.0.0.1:0").unwrap();
    let porta = morto.local_addr().unwrap().port();
    drop(morto);
    let proxy = format!("http://127.0.0.1:{porta}");
    let exe = std::env::current_exe().unwrap();
    let saida = std::process::Command::new(exe)
        .args([
            "--exact",
            "proxy_environment_is_ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .env("HTTP_PROXY", &proxy)
        .env("http_proxy", &proxy)
        .env("ALL_PROXY", &proxy)
        .env("all_proxy", &proxy)
        .env("HTTPS_PROXY", &proxy)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .env_remove("REQUEST_METHOD")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&saida.stdout);
    let stderr = String::from_utf8_lossy(&saida.stderr);
    assert!(
        saida.status.success() && stdout.contains("FILHO_PROXY_OK"),
        "filho falhou: status={:?}\nstdout={stdout}\nstderr={stderr}",
        saida.status
    );
}

#[test]
fn timeout_is_reported() {
    let limite = Limits::new(LimitsSpec {
        total_timeout: Duration::from_millis(100),
        ..LimitsSpec::default()
    })
    .unwrap();
    let (addr, _) = serve_once(ResponseSpec::json(ok_body()).delayed(Duration::from_millis(300)));
    let resultado = block_on(async {
        let client = Client::with_limits(&addr, limite).unwrap();
        tokio::time::timeout(
            Duration::from_secs(5),
            client.complete(&sample_request(), None),
        )
        .await
    });
    let interno = resultado.expect("a guarda de 5 s não pode estourar");
    assert_eq!(interno.unwrap_err(), Error::Timeout);
}

#[test]
fn slow_chunked_body_is_total_timeout() {
    let limite = Limits::new(LimitsSpec {
        total_timeout: Duration::from_millis(200),
        ..LimitsSpec::default()
    })
    .unwrap();
    let (addr, _) = serve_once(
        ResponseSpec::json(json_with_len(80))
            .chunked(16)
            .slow_chunks(Duration::from_millis(80)),
    );
    let resultado = block_on(async {
        let client = Client::with_limits(&addr, limite).unwrap();
        tokio::time::timeout(
            Duration::from_secs(5),
            client.complete(&sample_request(), None),
        )
        .await
    });
    let interno = resultado.expect("a guarda de 5 s não pode estourar");
    assert_eq!(interno.unwrap_err(), Error::Timeout);
}

#[test]
fn connect_timeout_is_applied_to_the_tls_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let servidor = thread::spawn(move || {
        if let Ok((_stream, _)) = listener.accept() {
            thread::sleep(Duration::from_millis(500));
        }
    });
    let limite = Limits::new(LimitsSpec {
        connect_timeout: Duration::from_millis(100),
        total_timeout: Duration::from_secs(3),
        ..LimitsSpec::default()
    })
    .unwrap();
    let inicio = Instant::now();
    let resultado = block_on(async {
        let client = Client::with_limits(&format!("https://{addr}/v1"), limite).unwrap();
        tokio::time::timeout(
            Duration::from_secs(5),
            client.complete(&sample_request(), None),
        )
        .await
    });
    let decorrido = inicio.elapsed();
    let interno = resultado.expect("a guarda de 5 s não pode estourar");
    assert_eq!(interno.unwrap_err(), Error::Timeout);
    assert!(
        decorrido >= Duration::from_millis(50),
        "o timeout disparou antes do connect_timeout de 100 ms: {decorrido:?}"
    );
    assert!(
        decorrido < Duration::from_secs(1),
        "connect_timeout não cortou o handshake TLS: {decorrido:?}"
    );
    let _ = servidor.join();
}

#[test]
fn connection_failure_is_transport() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let resultado = block_on(async {
        let client = Client::new(&addr).unwrap();
        client.complete(&sample_request(), None).await
    });
    let erro = resultado.unwrap_err();
    assert_eq!(erro, Error::Transport);
    assert_eq!(erro.to_string(), "não foi possível falar com o provedor");
}

#[test]
fn limits_reject_zero_and_above_cap() {
    assert_eq!(DEFAULT_CONNECT_TIMEOUT, Duration::from_secs(10));
    assert_eq!(DEFAULT_TOTAL_TIMEOUT, Duration::from_secs(120));
    assert_eq!(DEFAULT_MAX_RESPONSE_BYTES, 1024 * 1024);
    assert_eq!(CAP_TIMEOUT, Duration::from_secs(600));
    assert_eq!(CAP_RESPONSE_BYTES, 16 * 1024 * 1024);
    let defaults = LimitsSpec::default();
    assert_eq!(defaults.connect_timeout, Duration::from_secs(10));
    assert_eq!(defaults.total_timeout, Duration::from_secs(120));
    assert_eq!(defaults.max_response_bytes, 1024 * 1024);

    let rapido = Duration::from_nanos(1);
    let teto_tempo = Duration::from_secs(600);
    let teto_bytes = 16 * 1024 * 1024u64;
    let base = LimitsSpec::default();
    let casos: Vec<(LimitsSpec, Result<(), LimitsError>)> = vec![
        (
            LimitsSpec {
                connect_timeout: Duration::ZERO,
                ..base
            },
            Err(LimitsError::Zero("connect_timeout")),
        ),
        (
            LimitsSpec {
                total_timeout: Duration::ZERO,
                ..base
            },
            Err(LimitsError::Zero("total_timeout")),
        ),
        (
            LimitsSpec {
                max_response_bytes: 0,
                ..base
            },
            Err(LimitsError::Zero("max_response_bytes")),
        ),
        (
            LimitsSpec {
                connect_timeout: rapido,
                total_timeout: rapido,
                max_response_bytes: 1,
            },
            Ok(()),
        ),
        (
            LimitsSpec {
                connect_timeout: teto_tempo,
                total_timeout: teto_tempo,
                max_response_bytes: teto_bytes,
            },
            Ok(()),
        ),
        (
            LimitsSpec {
                connect_timeout: teto_tempo + rapido,
                ..base
            },
            Err(LimitsError::TooLarge("connect_timeout")),
        ),
        (
            LimitsSpec {
                total_timeout: teto_tempo + rapido,
                ..base
            },
            Err(LimitsError::TooLarge("total_timeout")),
        ),
        (
            LimitsSpec {
                max_response_bytes: teto_bytes + 1,
                ..base
            },
            Err(LimitsError::TooLarge("max_response_bytes")),
        ),
    ];
    let mut errados = Vec::new();
    for (spec, esperado) in casos {
        let obtido = Limits::new(spec).map(|_| ());
        if obtido != esperado {
            errados.push(format!("{spec:?}: {obtido:?}, esperado {esperado:?}"));
        }
    }
    assert!(errados.is_empty(), "{errados:#?}");
    let padrao = Limits::default();
    assert_eq!(padrao.connect_timeout(), Duration::from_secs(10));
    assert_eq!(padrao.total_timeout(), Duration::from_secs(120));
    assert_eq!(padrao.max_response_bytes(), 1024 * 1024);
}
