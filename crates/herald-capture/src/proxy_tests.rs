//! O proxy com DNS e conexão falsos: o teste nunca sai para a rede. Cada endereço "público" pedido
//! vai parar num servidor local, e o falso guarda qual `SocketAddr` o proxy quis.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::policy::{Refusal, Target};
use crate::proxy::{Limits, Net, Outcome, Proxy, SystemNet};

const PUBLIC: &str = "93.184.216.34";
const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";

fn ip(text: &str) -> IpAddr {
    text.parse().expect("test address")
}

#[derive(Default)]
pub(crate) struct State {
    dns: Mutex<HashMap<String, VecDeque<Vec<IpAddr>>>>,
    silent: Mutex<Vec<String>>,
    resolved: Mutex<Vec<String>>,
    connected: Mutex<Vec<SocketAddr>>,
    upstream: Mutex<Option<SocketAddr>>,
    dead: Mutex<Vec<IpAddr>>,
    hanging: Mutex<Vec<IpAddr>>,
    own: Mutex<Vec<IpAddr>>,
    unroutable: Mutex<Vec<IpAddr>>,
}

#[derive(Clone, Default)]
pub(crate) struct Fake(Arc<State>);

impl Fake {
    /// Cada resposta vale para uma consulta; a última se repete.
    pub(crate) fn dns(self, name: &str, answers: &[&[&str]]) -> Self {
        let answers = answers
            .iter()
            .map(|a| a.iter().map(|i| ip(i)).collect())
            .collect();
        self.0.dns.lock().unwrap().insert(name.into(), answers);
        self
    }

    pub(crate) fn to(self, upstream: SocketAddr) -> Self {
        *self.0.upstream.lock().unwrap() = Some(upstream);
        self
    }

    fn connected(&self) -> Vec<SocketAddr> {
        self.0.connected.lock().unwrap().clone()
    }

    fn resolved(&self) -> Vec<String> {
        self.0.resolved.lock().unwrap().clone()
    }
}

impl Net for Fake {
    async fn resolve(&self, host: &str, _port: u16) -> io::Result<Vec<IpAddr>> {
        self.0.resolved.lock().unwrap().push(host.into());
        if self.0.silent.lock().unwrap().iter().any(|s| s == host) {
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        let mut dns = self.0.dns.lock().unwrap();
        let answers = dns
            .get_mut(host)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        if answers.len() > 1 {
            Ok(answers.pop_front().unwrap_or_default())
        } else {
            Ok(answers.front().cloned().unwrap_or_default())
        }
    }

    async fn connect(&self, addr: SocketAddr) -> io::Result<tokio::net::TcpStream> {
        self.0.connected.lock().unwrap().push(addr);
        if self.0.dead.lock().unwrap().contains(&addr.ip()) {
            return Err(io::Error::from(io::ErrorKind::ConnectionRefused));
        }
        // Fora da instrução do `if`: a trava não pode atravessar o `await`.
        let hangs = self.0.hanging.lock().unwrap().contains(&addr.ip());
        if hangs {
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        let upstream = *self.0.upstream.lock().unwrap();
        match upstream {
            Some(upstream) => tokio::net::TcpStream::connect(upstream).await,
            None => Err(io::Error::from(io::ErrorKind::ConnectionRefused)),
        }
    }

    fn is_own_address(&self, destination: SocketAddr) -> io::Result<bool> {
        if self
            .0
            .unroutable
            .lock()
            .unwrap()
            .contains(&destination.ip())
        {
            return Err(io::Error::from(io::ErrorKind::NetworkUnreachable));
        }
        Ok(self.0.own.lock().unwrap().contains(&destination.ip()))
    }
}

fn limits() -> Limits {
    Limits {
        connect: Duration::from_millis(500),
        response: Duration::from_millis(500),
        header: Duration::from_millis(500),
        ..Limits::default()
    }
}

fn public() -> Target {
    Target::public("http://a.test").expect("target")
}

fn local_app(url: &str) -> Target {
    Target::local_app(url).expect("target")
}

fn start(target: Target, fake: &Fake) -> Proxy {
    Proxy::start_with(target, fake.clone(), limits()).expect("proxy starts")
}

fn read_head(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&head).into_owned()
}

/// Servidor de destino: guarda o cabeçalho recebido e responde `reply`. Com `reply` vazio, cala.
fn upstream(reply: &'static str) -> (SocketAddr, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (heads, received) = channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let heads = heads.clone();
            thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                loop {
                    let head = read_head(&mut stream);
                    if head.is_empty() {
                        break;
                    }
                    let _ = heads.send(head);
                    if reply.is_empty() {
                        thread::sleep(Duration::from_secs(5));
                        break;
                    }
                    if stream.write_all(reply.as_bytes()).is_err() {
                        break;
                    }
                }
            });
        }
    });
    (addr, received)
}

/// Destino de túnel: devolve o que recebe.
fn echo() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let mut buffer = [0_u8; 1024];
                while let Ok(n @ 1..) = stream.read(&mut buffer) {
                    if stream.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

fn open(proxy: &Proxy) -> TcpStream {
    let stream = TcpStream::connect(proxy.addr()).expect("connect to proxy");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout");
    stream
}

/// Um pedido numa conexão nova; devolve tudo o que o proxy respondeu até fechar.
fn ask(proxy: &Proxy, request: &str) -> String {
    let mut stream = open(proxy);
    stream.write_all(request.as_bytes()).expect("send");
    let mut answer = Vec::new();
    let mut buffer = [0_u8; 1024];
    while let Ok(n @ 1..) = stream.read(&mut buffer) {
        answer.extend_from_slice(&buffer[..n]);
    }
    String::from_utf8_lossy(&answer).into_owned()
}

fn get(proxy: &Proxy, url: &str) -> String {
    ask(
        proxy,
        &format!("GET {url} HTTP/1.1\r\nHost: ignored\r\nConnection: close\r\n\r\n"),
    )
}

fn status(answer: &str) -> String {
    answer.split(' ').nth(1).unwrap_or("none").to_owned()
}

/// `CONNECT`; devolve a conexão e o cabeçalho da resposta.
fn tunnel(proxy: &Proxy, authority: &str, early: &str) -> (TcpStream, String) {
    let mut stream = open(proxy);
    let request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n{early}");
    stream.write_all(request.as_bytes()).expect("send");
    let head = read_head(&mut stream);
    (stream, head)
}

fn outcomes(proxy: &Proxy) -> Vec<(String, Outcome)> {
    proxy
        .requests()
        .entries
        .into_iter()
        .map(|e| (e.destination, e.outcome))
        .collect()
}

fn refused(destination: &str, refusal: Refusal) -> (String, Outcome) {
    (destination.to_owned(), Outcome::Refused(refusal))
}

fn allowed(destination: &str) -> (String, Outcome) {
    (destination.to_owned(), Outcome::Allowed)
}

#[test]
fn connects_to_the_checked_address_resolving_once() {
    let (server, _) = upstream(OK);
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(server);
    let proxy = start(public(), &fake);
    let answer = get(&proxy, "http://a.test/x");
    assert_eq!(status(&answer), "200", "{answer}");
    assert!(answer.ends_with("ok"), "{answer}");
    assert_eq!(fake.connected(), vec![SocketAddr::new(ip(PUBLIC), 80)]);
    assert_eq!(fake.resolved(), vec!["a.test"]);
    assert_eq!(outcomes(&proxy), vec![allowed("a.test:80")]);
}

#[test]
fn mixed_answer_is_refused_without_connecting() {
    let (server, _) = upstream(OK);
    let fake = Fake::default()
        .dns("a.test", &[&[PUBLIC, "127.0.0.1"]])
        .to(server);
    let proxy = start(public(), &fake);
    assert_eq!(status(&get(&proxy, "http://a.test/")), "403");
    assert_eq!(fake.connected(), Vec::new());
    assert_eq!(
        outcomes(&proxy),
        vec![refused("a.test:80", Refusal::LocalAddress)]
    );
}

#[test]
fn rebinding_is_refused_on_the_second_connection() {
    let (server, _) = upstream(OK);
    let fake = Fake::default()
        .dns("a.test", &[&[PUBLIC], &["127.0.0.1"]])
        .to(server);
    let proxy = start(public(), &fake);
    assert_eq!(status(&get(&proxy, "http://a.test/")), "200");
    assert_eq!(status(&get(&proxy, "http://a.test/")), "403");
    assert_eq!(fake.connected().len(), 1);
}

#[test]
fn public_https_target_never_reaches_a_private_address() {
    let fake = Fake::default()
        .dns("x.test", &[&["192.168.0.1"]])
        .to(echo());
    let proxy = start(Target::public("https://x.test").expect("target"), &fake);
    let (_, head) = tunnel(&proxy, "x.test:443", "");
    assert_eq!(status(&head), "403", "{head}");
    assert_eq!(fake.connected(), Vec::new());
}

#[test]
fn other_spellings_of_local_addresses_are_refused() {
    let (server, _) = upstream(OK);
    // O DNS falso daria um IP público: só a normalização explica a recusa.
    let fake = Fake::default()
        .dns("localhost.", &[&[PUBLIC]])
        .dns("x.localhost", &[&[PUBLIC]])
        .dns("2130706433", &[&[PUBLIC]])
        .to(server);
    let proxy = start(public(), &fake);
    let hosts = [
        "localhost",
        "localhost.",
        "x.localhost",
        "2130706433",
        "[::1]",
        "[::ffff:127.0.0.1]",
        "169.254.169.254",
    ];
    let wrong: Vec<String> = hosts
        .iter()
        .map(|h| (h, status(&get(&proxy, &format!("http://{h}/")))))
        .filter(|(_, s)| s != "403")
        .map(|(h, s)| format!("{h}: {s}"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    let recorded = outcomes(&proxy);
    assert_eq!(recorded.len(), hosts.len(), "{recorded:?}");
    assert!(
        recorded.iter().all(|(host, o)| {
            // O endereço de metadados ninguém alcança; os outros são locais.
            let why = if host.starts_with("169.254.") {
                Refusal::ForbiddenAddress
            } else {
                Refusal::LocalAddress
            };
            *o == Outcome::Refused(why)
        }),
        "{recorded:?}"
    );
    assert_eq!(fake.connected(), Vec::new());
}

#[test]
fn local_app_still_refuses_forbidden_addresses() {
    let wrong: Vec<String> = ["0.0.0.0", "169.254.1.1", "fe80::1", "fd00:ec2::254"]
        .iter()
        .filter_map(|address| {
            let fake = Fake::default().dns("h.test", &[&[address]]).to(echo());
            let proxy = start(local_app("http://h.test"), &fake);
            let answer = status(&get(&proxy, "http://h.test/"));
            (answer != "403" || !fake.connected().is_empty())
                .then(|| format!("{address}: {answer}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn own_machine_by_global_address_is_refused() {
    for own in [PUBLIC, "2606:2800:220:1::1"] {
        let fake = Fake::default().dns("a.test", &[&[own]]).to(echo());
        fake.0.own.lock().unwrap().push(ip(own));
        let proxy = start(public(), &fake);
        assert_eq!(status(&get(&proxy, "http://a.test/")), "403", "{own}");
        assert_eq!(fake.connected(), Vec::new(), "{own}");
        assert_eq!(
            outcomes(&proxy),
            vec![refused("a.test:80", Refusal::OwnMachine)]
        );
    }
}

#[test]
fn local_app_opens_only_the_typed_origin() {
    let (server, _) = upstream(OK);
    let fake = Fake::default().to(server);
    let proxy = start(local_app("http://localhost:5173"), &fake);
    assert_eq!(status(&get(&proxy, "http://localhost:5173/")), "200");
    assert_eq!(status(&get(&proxy, "http://localhost:3000/")), "403");
    assert_eq!(status(&get(&proxy, "http://127.0.0.1:5173/")), "403");
    assert_eq!(
        fake.connected(),
        vec![SocketAddr::new(ip("127.0.0.1"), 5173)]
    );
    assert_eq!(fake.resolved(), Vec::<String>::new());
}

#[test]
fn local_app_name_is_pinned_at_start() {
    let (server, _) = upstream(OK);
    let fake = Fake::default()
        .dns("intranet", &[&["192.168.1.10"], &["10.0.0.9"]])
        .to(server);
    let proxy = start(local_app("http://intranet"), &fake);
    assert_eq!(status(&get(&proxy, "http://intranet/")), "200");
    assert_eq!(status(&get(&proxy, "http://intranet/")), "200");
    let pinned = SocketAddr::new(ip("192.168.1.10"), 80);
    assert_eq!(fake.connected(), vec![pinned, pinned]);
    assert_eq!(fake.resolved(), vec!["intranet"]);
}

#[test]
fn local_app_that_does_not_resolve_fails_to_start() {
    let fake = Fake::default();
    assert!(Proxy::start_with(local_app("http://nowhere"), fake, limits()).is_err());
}

#[test]
fn every_request_on_a_kept_connection_is_checked() {
    let (server, _) = upstream(OK);
    let fake = Fake::default()
        .dns("a.test", &[&[PUBLIC]])
        .dns("b.test", &[&["127.0.0.1"]])
        .to(server);
    let proxy = start(public(), &fake);
    let mut stream = open(&proxy);
    stream
        .write_all(b"GET http://a.test/ HTTP/1.1\r\nHost: a.test\r\n\r\n")
        .expect("send");
    let head = read_head(&mut stream);
    assert_eq!(status(&head), "200", "{head}");
    let mut body = [0_u8; 2];
    stream.read_exact(&mut body).expect("body");
    stream
        .write_all(b"GET http://b.test/ HTTP/1.1\r\nHost: a.test\r\n\r\n")
        .expect("send");
    let head = read_head(&mut stream);
    assert_eq!(status(&head), "403", "{head}");
    assert_eq!(fake.connected().len(), 1);
}

#[test]
fn requests_without_a_proxy_destination_are_rejected() {
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(echo());
    let proxy = start(public(), &fake);
    let lines = [
        "GET /x HTTP/1.1",
        "CONNECT a.test HTTP/1.1",
        "GET ftp://a.test/ HTTP/1.1",
        "GET https://a.test/ HTTP/1.1",
        "GET http://user@a.test/ HTTP/1.1",
        // Com porta, só a checagem do `@` recusa.
        "GET http://user@a.test:8080/ HTTP/1.1",
        "CONNECT user@a.test:443 HTTP/1.1",
    ];
    let wrong: Vec<String> = lines
        .iter()
        .map(|line| {
            let request = format!("{line}\r\nHost: a.test\r\nConnection: close\r\n\r\n");
            (line, status(&ask(&proxy, &request)))
        })
        .filter(|(_, s)| s != "400")
        .map(|(line, s)| format!("{line}: {s}"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(fake.connected(), Vec::new());
}

#[test]
fn outgoing_request_is_rebuilt() {
    let (server, heads) = upstream(OK);
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(server);
    let proxy = start(public(), &fake);
    let answer = ask(
        &proxy,
        "GET http://a.test:8081/x?q=1 HTTP/1.1\r\nHost: intern\r\n\
         Connection: close, host, x-hop\r\nX-Hop: 1\r\n\
         Proxy-Authorization: Basic abc\r\nX-Keep: 2\r\n\r\n",
    );
    assert_eq!(status(&answer), "200", "{answer}");
    let head = heads
        .recv_timeout(Duration::from_secs(3))
        .expect("upstream got the request")
        .to_ascii_lowercase();
    assert!(head.starts_with("get /x?q=1 http/1.1\r\n"), "{head}");
    assert_eq!(head.matches("\r\nhost:").count(), 1, "{head}");
    assert!(head.contains("\r\nhost: a.test:8081\r\n"), "{head}");
    assert!(head.contains("\r\nx-keep: 2\r\n"), "{head}");
    assert!(!head.contains("proxy-authorization"), "{head}");
    assert!(!head.contains("x-hop"), "{head}");
}

#[test]
fn response_hop_by_hop_headers_are_removed() {
    let (server, _) = upstream(
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nProxy-Authenticate: Basic\r\n\
         Connection: x-secret\r\nX-Secret: 1\r\nX-Keep: 2\r\n\r\nok",
    );
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(server);
    let proxy = start(public(), &fake);
    let answer = get(&proxy, "http://a.test/").to_ascii_lowercase();
    assert!(answer.contains("x-keep: 2"), "{answer}");
    assert!(!answer.contains("x-secret"), "{answer}");
    assert!(!answer.contains("proxy-authenticate"), "{answer}");
}

#[test]
fn tunnel_carries_early_bytes_and_both_directions() {
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(echo());
    let proxy = start(public(), &fake);
    let (mut stream, head) = tunnel(&proxy, "a.test:443", "hello");
    assert_eq!(status(&head), "200", "{head}");
    let mut buffer = [0_u8; 5];
    stream.read_exact(&mut buffer).expect("early bytes");
    assert_eq!(&buffer, b"hello");
    stream.write_all(b"again").expect("send");
    stream.read_exact(&mut buffer).expect("later bytes");
    assert_eq!(&buffer, b"again");
    assert_eq!(fake.connected(), vec![SocketAddr::new(ip(PUBLIC), 443)]);
}

#[test]
fn the_next_address_is_tried_when_one_does_not_answer() {
    let (server, _) = upstream(OK);
    let fake = Fake::default()
        .dns("a.test", &[&[PUBLIC, "93.184.216.35"]])
        .to(server);
    fake.0.dead.lock().unwrap().push(ip(PUBLIC));
    let proxy = start(public(), &fake);
    assert_eq!(status(&get(&proxy, "http://a.test/")), "200");
    assert_eq!(
        fake.connected(),
        vec![
            SocketAddr::new(ip(PUBLIC), 80),
            SocketAddr::new(ip("93.184.216.35"), 80)
        ]
    );
}

#[test]
fn address_without_a_route_is_not_tried() {
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(echo());
    fake.0.unroutable.lock().unwrap().push(ip(PUBLIC));
    let proxy = start(public(), &fake);
    assert_eq!(status(&get(&proxy, "http://a.test/")), "502");
    assert_eq!(fake.connected(), Vec::new());
    assert_eq!(
        outcomes(&proxy),
        vec![("a.test:80".to_owned(), Outcome::Failed)]
    );
}

#[test]
fn bad_answers_from_the_server_become_502_in_time() {
    let replies = [
        "HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 101 Switching Protocols\r\nConnection: upgrade\r\nUpgrade: x\r\n\r\n",
        "",
    ];
    for reply in replies {
        let (server, _) = upstream(reply);
        let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(server);
        let proxy = start(public(), &fake);
        let started = Instant::now();
        assert_eq!(status(&get(&proxy, "http://a.test/")), "502", "{reply:?}");
        assert!(started.elapsed() < Duration::from_secs(3), "{reply:?}");
    }
}

#[test]
fn a_silent_dns_becomes_502_in_time() {
    let fake = Fake::default();
    fake.0.silent.lock().unwrap().push("a.test".into());
    let proxy = start(public(), &fake);
    let started = Instant::now();
    assert_eq!(status(&get(&proxy, "http://a.test/")), "502");
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_client_that_never_finishes_the_header_is_dropped() {
    let proxy = start(public(), &Fake::default());
    let mut stream = open(&proxy);
    stream
        .write_all(b"GET http://a.test/ HTTP/1.1\r\n")
        .expect("send");
    let started = Instant::now();
    let read = stream.read(&mut [0_u8; 64]);
    assert!(matches!(read, Ok(0)), "{read:?}");
    let waited = started.elapsed();
    assert!(waited >= Duration::from_millis(300), "{waited:?}");
    assert!(waited < Duration::from_secs(2), "{waited:?}");
}

#[test]
fn tunnels_count_against_the_connection_limit() {
    assert_eq!(Limits::default().connections, 256);
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(echo());
    let limits = Limits {
        connections: 2,
        ..limits()
    };
    let proxy = Proxy::start_with(public(), fake.clone(), limits).expect("proxy starts");
    let (_first, head) = tunnel(&proxy, "a.test:443", "");
    assert_eq!(status(&head), "200", "{head}");
    let (_second, head) = tunnel(&proxy, "a.test:443", "");
    assert_eq!(status(&head), "200", "{head}");
    // Fechada, e não apenas esperando: um estouro do prazo de leitura não serve.
    let mut third = open(&proxy);
    let _ = third.write_all(b"CONNECT a.test:443 HTTP/1.1\r\nHost: a.test:443\r\n\r\n");
    let read = third.read(&mut [0_u8; 64]);
    let closed = match &read {
        Ok(n) => *n == 0,
        Err(error) => error.kind() == io::ErrorKind::ConnectionReset,
    };
    assert!(closed, "{read:?}");
    assert_eq!(fake.connected().len(), 2);
    assert_eq!(proxy.requests().rejected, 1);
    // A vaga volta quando um túnel fecha.
    drop(_first);
    let started = Instant::now();
    loop {
        let (_next, head) = tunnel(&proxy, "a.test:443", "");
        if status(&head) == "200" {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(3), "slot not freed");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn an_address_that_hangs_leaves_time_for_the_next() {
    let (server, _) = upstream(OK);
    let fake = Fake::default()
        .dns("a.test", &[&[PUBLIC, "93.184.216.35"]])
        .to(server);
    fake.0.hanging.lock().unwrap().push(ip(PUBLIC));
    let proxy = start(public(), &fake);
    assert_eq!(status(&get(&proxy, "http://a.test/")), "200");
}

#[test]
fn an_abandoned_request_stays_in_the_record_as_pending() {
    let fake = Fake::default();
    fake.0.silent.lock().unwrap().push("a.test".into());
    let limits = Limits {
        connect: Duration::from_secs(10),
        ..limits()
    };
    let proxy = Proxy::start_with(public(), fake.clone(), limits).expect("proxy starts");
    let mut stream = open(&proxy);
    stream
        .write_all(b"GET http://a.test/ HTTP/1.1\r\nHost: a.test\r\n\r\n")
        .expect("send");
    let started = Instant::now();
    while fake.resolved().is_empty() && started.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(20));
    }
    drop(stream);
    thread::sleep(Duration::from_millis(200));
    assert_eq!(
        outcomes(&proxy),
        vec![("a.test:80".to_owned(), Outcome::Pending)]
    );
}

#[test]
fn a_port_that_cannot_be_read_is_not_port_80() {
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(echo());
    let proxy = start(public(), &fake);
    assert_eq!(status(&get(&proxy, "http://a.test:99999/")), "400");
    assert_eq!(fake.connected(), Vec::new());
    assert_eq!(proxy.requests().rejected, 1);
}

#[test]
fn one_own_address_refuses_before_any_connection() {
    let fake = Fake::default()
        .dns("a.test", &[&["93.184.216.35", PUBLIC]])
        .to(echo());
    fake.0.own.lock().unwrap().push(ip(PUBLIC));
    let proxy = start(public(), &fake);
    assert_eq!(status(&get(&proxy, "http://a.test/")), "403");
    assert_eq!(fake.connected(), Vec::new());
}

#[test]
fn a_silent_dns_for_the_local_app_fails_the_start_in_time() {
    let fake = Fake::default();
    fake.0.silent.lock().unwrap().push("intranet".into());
    let started = Instant::now();
    assert!(Proxy::start_with(local_app("http://intranet"), fake, limits()).is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_long_destination_is_cut_in_the_record() {
    let proxy = start(public(), &Fake::default());
    let host = vec!["a".repeat(60); 5].join(".");
    assert_eq!(status(&get(&proxy, &format!("http://{host}/"))), "502");
    let requests = proxy.requests();
    assert_eq!(requests.entries[0].destination.len(), 260);
}

#[test]
fn the_real_network_knows_its_own_addresses() {
    let own = |address: &str| SystemNet.is_own_address(address.parse().expect("address"));
    assert!(own("127.0.0.1:80").expect("route"));
    // Endereço da máquina que o sistema não usaria como origem, como um IPv4 secundário.
    assert!(own("127.0.0.2:80").expect("route"));
    assert!(!own("93.184.216.34:80").expect("route"));
}

#[test]
fn dropping_the_proxy_closes_open_tunnels() {
    let fake = Fake::default().dns("a.test", &[&[PUBLIC]]).to(echo());
    let proxy = start(public(), &fake);
    let (mut stream, head) = tunnel(&proxy, "a.test:443", "");
    assert_eq!(status(&head), "200", "{head}");
    drop(proxy);
    let read = stream.read(&mut [0_u8; 64]);
    assert!(matches!(read, Ok(0)), "{read:?}");
}

#[test]
fn the_record_is_capped() {
    let limits = Limits { log: 2, ..limits() };
    let proxy = Proxy::start_with(public(), Fake::default(), limits).expect("proxy starts");
    for port in 1..=4 {
        assert_eq!(
            status(&get(&proxy, &format!("http://10.0.0.1:{port}/"))),
            "403"
        );
    }
    let requests = proxy.requests();
    assert_eq!(requests.entries.len(), 2);
    assert_eq!(requests.dropped, 2);
}

#[test]
fn dot_local_names_are_refused_outside_the_typed_app() {
    let (server, _) = upstream(OK);
    let fake = Fake::default()
        .dns("a.local", &[&[PUBLIC]])
        .dns("printer.local", &[&["192.168.1.20"]])
        .to(server);
    let proxy = start(public(), &fake);
    assert_eq!(status(&get(&proxy, "http://a.local/")), "403");
    assert_eq!(
        outcomes(&proxy),
        vec![refused("a.local:80", Refusal::LocalName)]
    );
    let app = start(local_app("http://printer.local"), &fake);
    assert_eq!(status(&get(&app, "http://printer.local/")), "200");
}

#[test]
fn the_real_network_reaches_the_typed_local_app() {
    let (server, _) = upstream(OK);
    let url = format!("http://{server}");
    let proxy = Proxy::start_with(local_app(&url), SystemNet, Limits::default()).expect("starts");
    let answer = get(&proxy, &format!("{url}/"));
    assert_eq!(status(&answer), "200", "{answer}");
}

#[test]
fn the_real_network_never_reaches_loopback_for_a_public_target() {
    let (server, heads) = upstream(OK);
    let proxy = Proxy::start_with(public(), SystemNet, Limits::default()).expect("starts");
    assert_eq!(status(&get(&proxy, &format!("http://{server}/"))), "403");
    assert!(heads.recv_timeout(Duration::from_millis(300)).is_err());
}
