//! O proxy local (`CONNECT` e `http://` absoluto).

use std::future::Future;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::time::Duration;

use tokio::net::TcpStream;

use crate::policy::{Refusal, Target};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Allowed,
    Refused(Refusal),
    Failed,
}

/// Um destino pedido ao proxy: só `host:porta`, nunca caminho ou query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub destination: String,
    pub outcome: Outcome,
}

/// O que o proxy recebeu. `dropped` conta o que passou do teto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requests {
    pub entries: Vec<Entry>,
    pub dropped: u64,
}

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

    /// IP de origem que o sistema usaria para este destino. Não envia pacote.
    fn source_ip(&self, destination: SocketAddr) -> io::Result<IpAddr>;
}

struct SystemNet;

impl Net for SystemNet {
    async fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>> {
        Ok(Vec::new())
    }

    async fn connect(&self, addr: SocketAddr) -> io::Result<TcpStream> {
        TcpStream::connect(addr).await
    }

    fn source_ip(&self, destination: SocketAddr) -> io::Result<IpAddr> {
        Ok(destination.ip())
    }
}

/// O proxy em `127.0.0.1`. O `Drop` o encerra e fecha os túneis.
pub struct Proxy {
    addr: SocketAddr,
}

impl Proxy {
    pub fn start(target: Target) -> io::Result<Self> {
        Self::start_with(target, SystemNet, Limits::default())
    }

    pub(crate) fn start_with<N: Net>(target: Target, net: N, limits: Limits) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                let _ = stream.read(&mut [0_u8; 4096]);
                let _ = stream.write_all(
                    b"HTTP/1.1 501 Not Implemented\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        Ok(Self { addr })
    }

    /// Endereço para o `--proxy-server` do navegador.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Os destinos pedidos até agora e o que foi feito de cada um.
    #[must_use]
    pub fn requests(&self) -> Requests {
        Requests::default()
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {}
}
