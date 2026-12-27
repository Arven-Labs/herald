//! O proxy local (`CONNECT` e `http://` absoluto). Resolve cada destino, decide com `policy` e
//! conecta no mesmo `SocketAddr` que conferiu.

use std::convert::Infallible;
use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, UdpSocket};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Empty};
use hyper::body::{Bytes, Incoming};
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::service::service_fn;
use hyper::upgrade::OnUpgrade;
use hyper::{client, server, Method, Request, Response, StatusCode, Version};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpStream;
use tokio::runtime::Builder;
use tokio::sync::{oneshot, Semaphore};
use tokio::time::{timeout, Instant};
use url::Host;

use crate::policy::{decide, is_dot_local, is_localhost, Origin, Refusal, Target};

/// O que foi feito de um destino.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Ainda sem resultado, ou o navegador desistiu antes: algo pode ter saído.
    Pending,
    /// Aprovado e conectado. Num `CONNECT`, só diz que o TCP abriu.
    Allowed,
    /// Barrado pela política: nada foi conectado.
    Refused(Refusal),
    /// DNS, conexão ou resposta falhou. O pedido pode ter sido enviado.
    Failed,
}

/// Um destino pedido ao proxy: só `host:porta`, nunca caminho ou query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub destination: String,
    pub outcome: Outcome,
}

/// O que o proxy recebeu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requests {
    pub entries: Vec<Entry>,
    /// Destinos além do teto de `entries`.
    #[cfg_attr(not(test), allow(dead_code))] // só os testes do proxy leem
    pub dropped: u64,
    /// Destinos recusados pela política, inclusive além do teto.
    pub refused: u64,
    /// Sem destino para registrar: pedido lido sem destino válido (400) ou conexão acima do
    /// teto. Não conta o que o `hyper` recusa antes (linha inválida, cabeçalho grande demais).
    pub rejected: u64,
}

/// Um nome DNS tem até 253 caracteres; mais a porta.
const DESTINATION_CHARS: usize = 260;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// DNS e todas as tentativas de conexão de um destino.
    pub(crate) connect: Duration,
    /// Do envio do pedido até o cabeçalho da resposta.
    pub(crate) response: Duration,
    /// Para o navegador mandar o cabeçalho do pedido.
    pub(crate) header: Duration,
    /// Conexões simultâneas, contando túneis.
    pub(crate) connections: usize,
    /// Entradas guardadas no registro.
    pub(crate) log: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            response: Duration::from_secs(10),
            header: Duration::from_secs(10),
            connections: 256,
            log: 1000,
        }
    }
}

/// A única costura de I/O, para o teste usar DNS falso sem rede. Não decide nada.
pub(crate) trait Net: Send + Sync + 'static {
    fn resolve(
        &self,
        host: &str,
        port: u16,
    ) -> impl Future<Output = io::Result<Vec<IpAddr>>> + Send;

    fn connect(&self, addr: SocketAddr) -> impl Future<Output = io::Result<TcpStream>> + Send;

    /// O destino é desta máquina? Não envia pacote. `Err` quando não deu para conferir (sem rota,
    /// sem descritor livre).
    fn is_own_address(&self, destination: SocketAddr) -> io::Result<bool>;
}

pub(crate) struct SystemNet;

impl Net for SystemNet {
    async fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>> {
        let addrs = tokio::net::lookup_host((host, port)).await?;
        Ok(addrs.map(|addr| addr.ip()).collect())
    }

    async fn connect(&self, addr: SocketAddr) -> io::Result<TcpStream> {
        TcpStream::connect(addr).await
    }

    fn is_own_address(&self, destination: SocketAddr) -> io::Result<bool> {
        let any: IpAddr = if destination.is_ipv4() {
            Ipv4Addr::UNSPECIFIED.into()
        } else {
            Ipv6Addr::UNSPECIFIED.into()
        };
        let socket = UdpSocket::bind((any, 0))?;
        socket.connect(destination)?;
        let ip = destination.ip().to_canonical();
        if socket.local_addr()?.ip().to_canonical() == ip {
            return Ok(true);
        }
        // Um IPv4 secundário não é a origem escolhida, mas aceita `bind`. Onde o sistema deixa
        // fazer `bind` em endereço alheio (`ip_nonlocal_bind`), o teste não diz nada e é ignorado.
        let foreign: IpAddr = if ip.is_ipv4() {
            Ipv4Addr::new(192, 0, 2, 1).into()
        } else {
            Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 1).into()
        };
        match UdpSocket::bind((ip, 0)) {
            Ok(_) => Ok(UdpSocket::bind((foreign, 0)).is_err()),
            Err(error) if error.kind() == io::ErrorKind::AddrNotAvailable => Ok(false),
            // Outro erro (falta de descritor, por exemplo) não prova que o endereço é alheio.
            Err(error) => Err(error),
        }
    }
}

struct Shared<N> {
    net: N,
    limits: Limits,
    local: Option<Origin>,
    /// Endereços do nome do app local, fixados na partida.
    pinned: Vec<IpAddr>,
    port: u16,
    requests: Arc<Mutex<Requests>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<N> Shared<N> {
    /// Anota o destino na chegada; `None` se o registro está cheio.
    fn record(&self, destination: &str) -> Option<usize> {
        let mut requests = lock(&self.requests);
        if requests.entries.len() >= self.limits.log {
            requests.dropped += 1;
            return None;
        }
        requests.entries.push(Entry {
            destination: destination.chars().take(DESTINATION_CHARS).collect(),
            outcome: Outcome::Pending,
        });
        Some(requests.entries.len() - 1)
    }

    fn settle(&self, index: Option<usize>, outcome: Outcome) {
        let mut requests = lock(&self.requests);
        requests.refused += u64::from(matches!(outcome, Outcome::Refused(_)));
        if let Some(entry) = index.and_then(|index| requests.entries.get_mut(index)) {
            entry.outcome = outcome;
        }
    }

    fn reject(&self) {
        lock(&self.requests).rejected += 1;
    }
}

enum Failure {
    Refused(Refusal),
    Failed,
}

/// Resolve, decide e conecta. Só endereço aprovado chega ao `connect`.
async fn destination<N: Net>(
    shared: &Shared<N>,
    host: &Host<String>,
    port: u16,
) -> Result<TcpStream, Failure> {
    let local = shared
        .local
        .as_ref()
        .is_some_and(|origin| origin.host == *host && origin.port == port);
    if !local && is_dot_local(host) {
        return Err(Failure::Refused(Refusal::LocalName));
    }
    let deadline = Instant::now() + shared.limits.connect;
    let attempt = async {
        let addrs: Vec<IpAddr> = match host {
            Host::Ipv4(ip) => vec![(*ip).into()],
            Host::Ipv6(ip) => vec![(*ip).into()],
            Host::Domain(_) if is_localhost(host) => {
                vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()]
            }
            Host::Domain(_) if local => shared.pinned.clone(),
            Host::Domain(name) => shared
                .net
                .resolve(name, port)
                .await
                .map_err(|_| Failure::Failed)?,
        };
        decide(&addrs, port, shared.port, local).map_err(Failure::Refused)?;
        let mut reachable = Vec::new();
        for ip in addrs {
            let addr = SocketAddr::new(ip, port);
            if !local {
                match shared.net.is_own_address(addr) {
                    Ok(true) => return Err(Failure::Refused(Refusal::OwnMachine)),
                    Ok(false) => {}
                    // Não deu para conferir: este endereço fica de fora.
                    Err(_) => continue,
                }
            }
            reachable.push(addr);
        }
        // Cada endereço leva a sua parte do prazo que resta: um que não responde não pode
        // gastar o tempo dos outros.
        let count = reachable.len();
        for (tried, addr) in reachable.into_iter().enumerate() {
            let left = count - tried;
            let share = deadline.saturating_duration_since(Instant::now())
                / u32::try_from(left).unwrap_or(u32::MAX);
            if let Ok(Ok(stream)) = timeout(share, shared.net.connect(addr)).await {
                return Ok(stream);
            }
        }
        Err(Failure::Failed)
    };
    timeout(shared.limits.connect, attempt)
        .await
        .unwrap_or(Err(Failure::Failed))
}

/// Destino de um pedido de proxy. O cabeçalho `Host` recebido nunca escolhe o destino.
fn requested(request: &Request<Incoming>) -> Option<(Host<String>, u16)> {
    let uri = request.uri();
    if uri.authority()?.as_str().contains('@') {
        return None;
    }
    let port = if request.method() == Method::CONNECT {
        if uri.scheme().is_some() {
            return None;
        }
        uri.port_u16()?
    } else {
        if uri.scheme_str() != Some("http") {
            return None;
        }
        match uri.port_u16() {
            Some(port) => port,
            // Uma porta escrita e ilegível (`:99999`) não vira 80.
            None if uri.authority()?.as_str() == uri.host()? => 80,
            None => return None,
        }
    };
    Some((Host::parse(uri.host()?).ok()?, port))
}

const HOP_BY_HOP: [&str; 9] = [
    "connection",
    "proxy-connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

fn strip_hop_by_hop(headers: &mut HeaderMap) {
    let listed: Vec<String> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    for name in listed.iter().map(String::as_str).chain(HOP_BY_HOP) {
        headers.remove(name);
    }
}

type Body = UnsyncBoxBody<Bytes, hyper::Error>;

fn status(code: StatusCode) -> Response<Body> {
    let body = Empty::<Bytes>::new()
        .map_err(|never| match never {})
        .boxed_unsync();
    let mut response = Response::new(body);
    *response.status_mut() = code;
    response
}

/// Reenvia um pedido `http://` numa conexão nova. `None` é falha do destino.
async fn forward(
    request: Request<Incoming>,
    stream: TcpStream,
    host: &Host<String>,
    port: u16,
    limit: Duration,
) -> Option<Response<Body>> {
    let (mut parts, body) = request.into_parts();
    let path = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    parts.uri = path.parse().ok()?;
    parts.version = Version::HTTP_11;
    // Antes de inserir o `Host`: um `Connection: host` o apagaria.
    strip_hop_by_hop(&mut parts.headers);
    let authority = if port == 80 {
        host.to_string()
    } else {
        format!("{host}:{port}")
    };
    parts
        .headers
        .insert(header::HOST, HeaderValue::from_str(&authority).ok()?);
    let (mut sender, connection) = client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .ok()?;
    tokio::spawn(connection);
    let response = timeout(limit, sender.send_request(Request::from_parts(parts, body)))
        .await
        .ok()?
        .ok()?;
    // Um 407 pareceria pedido de senha do proxy; um 101 não foi pedido.
    if matches!(
        response.status(),
        StatusCode::PROXY_AUTHENTICATION_REQUIRED | StatusCode::SWITCHING_PROTOCOLS
    ) {
        return None;
    }
    let (mut parts, body) = response.into_parts();
    strip_hop_by_hop(&mut parts.headers);
    Some(Response::from_parts(parts, body.boxed_unsync()))
}

/// Túnel aceito, esperando o hyper entregar a conexão.
type Pending = Arc<Mutex<Option<(OnUpgrade, TcpStream)>>>;

async fn handle<N: Net>(
    shared: Arc<Shared<N>>,
    mut request: Request<Incoming>,
    pending: Pending,
) -> Response<Body> {
    let Some((host, port)) = requested(&request) else {
        shared.reject();
        return status(StatusCode::BAD_REQUEST);
    };
    let entry = shared.record(&format!("{host}:{port}"));
    let stream = match destination(&shared, &host, port).await {
        Ok(stream) => stream,
        Err(Failure::Refused(refusal)) => {
            shared.settle(entry, Outcome::Refused(refusal));
            return status(StatusCode::FORBIDDEN);
        }
        Err(Failure::Failed) => {
            shared.settle(entry, Outcome::Failed);
            return status(StatusCode::BAD_GATEWAY);
        }
    };
    if request.method() == Method::CONNECT {
        *lock(&pending) = Some((hyper::upgrade::on(&mut request), stream));
        shared.settle(entry, Outcome::Allowed);
        return status(StatusCode::OK);
    }
    match forward(request, stream, &host, port, shared.limits.response).await {
        Some(response) => {
            shared.settle(entry, Outcome::Allowed);
            response
        }
        None => {
            shared.settle(entry, Outcome::Failed);
            status(StatusCode::BAD_GATEWAY)
        }
    }
}

/// Uma conexão do navegador, inclusive o túnel que sair dela.
async fn serve<N: Net>(shared: Arc<Shared<N>>, stream: TcpStream) {
    let pending = Pending::default();
    let header_limit = shared.limits.header;
    let service = {
        let pending = Arc::clone(&pending);
        service_fn(move |request| {
            let shared = Arc::clone(&shared);
            let pending = Arc::clone(&pending);
            async move { Ok::<_, Infallible>(handle(shared, request, pending).await) }
        })
    };
    let _ = server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(header_limit)
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await;
    let accepted = lock(&pending).take();
    let Some((upgrade, mut upstream)) = accepted else {
        return;
    };
    if let Ok(upgraded) = upgrade.await {
        let mut browser = TokioIo::new(upgraded);
        let _ = tokio::io::copy_bidirectional(&mut browser, &mut upstream).await;
    }
}

async fn accept<N: Net>(shared: Arc<Shared<N>>, listener: tokio::net::TcpListener) {
    let permits = Arc::new(Semaphore::new(shared.limits.connections));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            // Sem descritor livre, por exemplo: esperar em vez de girar.
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        // Acima do teto a conexão é fechada.
        let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
            shared.reject();
            continue;
        };
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            serve(shared, stream).await;
            drop(permit);
        });
    }
}

async fn pin<N: Net>(net: &N, local: Option<&Origin>, limit: Duration) -> io::Result<Vec<IpAddr>> {
    let Some(origin) = local else {
        return Ok(Vec::new());
    };
    match &origin.host {
        Host::Domain(name) if !is_localhost(&origin.host) => {
            timeout(limit, net.resolve(name, origin.port)).await?
        }
        _ => Ok(Vec::new()),
    }
}

/// O proxy em `127.0.0.1`. O `Drop` o encerra e fecha os túneis.
pub struct Proxy {
    addr: SocketAddr,
    requests: Arc<Mutex<Requests>>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Proxy {
    /// Sobe o proxy numa thread com runtime próprio. Bloqueia quem chama enquanto resolve o nome
    /// do app local (até 10 s): em código async, use `spawn_blocking`.
    ///
    /// O navegador deve morrer antes do `Proxy`: depois, outro processo pode ocupar a porta.
    pub(crate) fn start_with<N: Net>(target: Target, net: N, limits: Limits) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let requests = Arc::new(Mutex::new(Requests::default()));
        let record = Arc::clone(&requests);
        let (ready, started) = mpsc::channel::<io::Result<()>>();
        let (stop, stopped) = oneshot::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("herald-proxy".into())
            .spawn(move || {
                let runtime = match Builder::new_current_thread().enable_all().build() {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                runtime.block_on(async move {
                    let prepared = async {
                        let listener = tokio::net::TcpListener::from_std(listener)?;
                        let local = target.local;
                        let pinned = pin(&net, local.as_ref(), limits.connect).await?;
                        let shared = Shared {
                            net,
                            limits,
                            local,
                            pinned,
                            port: addr.port(),
                            requests: record,
                        };
                        Ok::<_, io::Error>((Arc::new(shared), listener))
                    };
                    match prepared.await {
                        Ok((shared, listener)) => {
                            tokio::spawn(accept(shared, listener));
                            let _ = ready.send(Ok(()));
                            let _ = stopped.await;
                        }
                        Err(error) => {
                            let _ = ready.send(Err(error));
                        }
                    }
                });
                // Não espera um DNS preso no pool de threads.
                runtime.shutdown_background();
            })?;
        started
            .recv()
            .map_err(|_| io::Error::other("proxy thread stopped"))??;
        Ok(Self {
            addr,
            requests,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// Endereço para o `--proxy-server` do navegador.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Os destinos pedidos até agora e o que foi feito de cada um.
    #[must_use]
    pub fn requests(&self) -> Requests {
        lock(&self.requests).clone()
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
