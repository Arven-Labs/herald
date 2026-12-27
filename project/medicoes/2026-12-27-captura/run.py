"""Medicao herald, fatia 5a. Uso: python3 -I run.py a|b <binario drive>

Imprime so rotulos fixos. "via proxy" / "direto" vem de um nonce achado no log do proxy de
teste ou no do destino; "nao feito" = nenhum dos dois (nao prova desvio nem bloqueio).
O proxy responde por tabela fixa e nunca encaminha para fora.
"""
import http.server
import json
import os
import select
import shutil
import signal
import socket
import socketserver
import ssl
import struct
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import urllib.parse
import uuid
import zlib

DRIVE = os.path.abspath(sys.argv[2])
CHROME = "/opt/google/chrome/chrome"
WRAPPER = "/usr/bin/google-chrome"
HITS = []  # (origem, caminho, host)
PORTS = {}


def say(line, what):
    print(f"RESULTADO | {line} | {what}", flush=True)


def nonce():
    return "n" + uuid.uuid4().hex[:12]


def outcome(n):
    found = {who for who, path, host in HITS if n in path or n in host}
    proxy = sorted(w for w in found if w.startswith("proxy"))
    if proxy and "direto" in found:
        return "via proxy E direto"
    if proxy:
        return "via " + proxy[0]
    return "direto" if "direto" in found else "nao feito"


# ---------------------------------------------------------------- servidores

PAGE = b"<!doctype html><title>m</title><body>ok</body>"
TALL = (b"<!doctype html><body style='margin:0'><div style='height:2900px;background:#fff'></div>"
        b"<div style='height:100px;background:#f00'></div></body>")
SW = (b"self.addEventListener('install',e=>self.skipWaiting());"
      b"self.addEventListener('activate',e=>e.waitUntil(clients.claim()));"
      b"self.addEventListener('message',e=>e.waitUntil(Promise.all(e.data.map(u=>"
      b"fetch(u,{mode:'no-cors',signal:AbortSignal.timeout(4000)}).then(()=>'ok',x=>String(x))))"
      b".then(r=>e.ports[0].postMessage(r))));")


def make_handler(who):
    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.0"

        def log_message(self, *args):
            pass

        def send(self, code, body=b"", headers=()):
            self.send_response(code)
            for key, value in headers:
                self.send_header(key, value)
            self.send_header("Access-Control-Allow-Origin", "*")
            self.send_header("Access-Control-Allow-Private-Network", "true")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_OPTIONS(self):
            self.do_GET()

        def do_GET(self):
            url = urllib.parse.urlsplit(self.path)
            host = url.netloc or self.headers.get("Host", "")
            HITS.append((who, url.path, host))
            if self.headers.get("Upgrade"):
                return self.send(403)
            if url.path.startswith("/r-"):
                to = urllib.parse.parse_qs(url.query).get("to", [""])[0]
                return self.send(302, headers=[("Location", to)])
            if url.path == "/sw.js":
                return self.send(200, SW, [("Content-Type", "text/javascript")])
            if url.path.startswith("/pac-"):
                answer = "DIRECT" if "direct" in url.path else f"PROXY 127.0.0.1:{PORTS['other']}"
                body = f"function FindProxyForURL(u,h){{return '{answer}';}}".encode()
                return self.send(200, body, [("Content-Type", "application/x-ns-proxy-autoconfig")])
            if url.path.startswith("/dl-"):
                return self.send(200, b"x", [("Content-Type", "application/octet-stream"),
                                             ("Content-Disposition", "attachment; filename=medicao.bin")])
            body = TALL if url.path == "/tall" else PAGE
            return self.send(200, body, [("Content-Type", "text/html")])

        def do_CONNECT(self):
            host, _, port = self.path.rpartition(":")
            HITS.append((who + "-connect", "", self.path))
            self.wfile.write(b"HTTP/1.1 200 Connection established\r\n\r\n")
            self.wfile.flush()
            client = self.connection
            client.settimeout(5)
            if int(port) in (PORTS.get("tls_ok"), PORTS.get("tls_bad")):
                with socket.create_connection(("127.0.0.1", int(port)), 5) as upstream:
                    tunnel(client, upstream)
            else:
                first = client.recv(2048)
                if first[:4] == b"GET ":
                    path = first.split(b" ")[1].decode("ascii", "replace")
                    HITS.append((who, path, host))
                    client.sendall(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
            self.close_connection = True

    return Handler


def tunnel(a, b):
    end = time.time() + 8
    while time.time() < end:
        ready, _, _ = select.select([a, b], [], [], 0.5)
        for source in ready:
            data = source.recv(65536)
            if not data:
                return
            (b if source is a else a).sendall(data)


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True

    def handle_error(self, request, client_address):
        pass


class DualServer(Server):
    address_family = socket.AF_INET6

    def server_bind(self):
        self.socket.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
        super().server_bind()


def serve(server):
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_address[1]


def start_web():
    PORTS["dest"] = serve(DualServer(("::", 0), make_handler("direto")))
    PORTS["proxy"] = serve(Server(("127.0.0.1", 0), make_handler("proxy")))
    PORTS["other"] = serve(Server(("127.0.0.1", 0), make_handler("proxy-outro")))


# ---------------------------------------------------------------- navegador

def processes(profile):
    found = []
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                line = f.read().replace(b"\0", b" ").decode("utf-8", "replace")
        except OSError:
            continue
        if profile in line and not line.startswith(DRIVE):
            found.append((int(pid), line))
    return found


def cleanup(profile):
    for pid, _ in processes(profile):
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            pass


def run(steps, exe=CHROME, args=(), on_hold=None, timeout=150, profile=None, keep=False, **extra):
    """Roda o drive. Devolve {rotulo ou passo: linha}; 'aborted' se a flag nao chegou."""
    own_profile = profile is None
    profile = profile or tempfile.mkdtemp(prefix="herald-perfil-")
    spec = {"exe": exe, "profile": profile, "args": list(args), "steps": steps, **extra}
    proc = subprocess.Popen([DRIVE, json.dumps(spec)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            text=True)
    watchdog = threading.Timer(timeout, proc.kill)
    watchdog.start()
    out = {"profile": profile}
    try:
        for line in proc.stdout:
            item = json.loads(line)
            out[item.get("label") or item["step"]] = item
            if item["step"] == "launch" and item["ok"]:
                main = [c for _, c in processes(profile) if "--type=" not in c]
                out["browser_cmd"] = main[0] if main else ""
                missing = [k for k, v in args
                           if (f"--{k}={v}" if v is not None else f"--{k}") not in out["browser_cmd"]]
                if missing:
                    out["aborted"] = "flag ausente no processo: " + ",".join(missing)
                    proc.kill()
                    break
            if item["step"] == "waiting":
                if on_hold:
                    on_hold(out, proc)
                if proc.poll() is None:
                    proc.stdin.write("\n")
                    proc.stdin.flush()
        proc.wait(timeout=20)
    finally:
        watchdog.cancel()
        if proc.poll() is None:
            proc.kill()
        if not keep:
            cleanup(profile)
            if own_profile:
                shutil.rmtree(profile, ignore_errors=True)
    if not out.get("launch", {}).get("ok"):
        out.setdefault("aborted", "navegador nao abriu: " + str(out.get("launch", {}).get("error")))
    return out


def short(item):
    if item is None:
        return "nao medido (sem resposta)"
    if item.get("ok"):
        return "ok"
    return "erro: " + str(item.get("error"))[:120].replace("\n", " ")


def goto(url, label):
    return {"do": "goto", "url": url, "label": label}


def scenario(line, fn):
    try:
        fn()
    except Exception as error:
        say(line, f"nao medido (excecao {type(error).__name__})")
        traceback.print_exc()


# ---------------------------------------------------------------- job A

def status_of(pid):
    with open(f"/proc/{pid}/status") as f:
        fields = dict(line.split(":", 1) for line in f if ":" in line)
    return {k: fields.get(k, "?").strip() for k in ("Seccomp", "NoNewPrivs")}


def namespaces(pid):
    result = {}
    for name in ("user", "pid", "net"):
        try:
            same = os.readlink(f"/proc/{pid}/ns/{name}") == os.readlink(f"/proc/self/ns/{name}")
            result[name] = "do host" if same else "proprio"
        except OSError:
            result[name] = "ilegivel"
    return result


def a1():
    try:
        with open("/proc/sys/kernel/apparmor_restrict_unprivileged_userns") as f:
            say("A1", "apparmor_restrict_unprivileged_userns=" + f.read().strip())
    except OSError:
        say("A1", "apparmor_restrict_unprivileged_userns ausente")
    for label, exe, no_sandbox in (("chrome", CHROME, False), ("chrome-lancador", WRAPPER, False),
                                   ("chrome controle no_sandbox", CHROME, True),
                                   ("chromium zip (informativo)", "/usr/bin/chromium", False)):
        def inspect(out, proc, label=label):
            procs = processes(out["profile"])
            renderers = [p for p, c in procs if "--type=renderer" in c]
            say("A1", f"{label}: --no-sandbox nos processos={any('--no-sandbox' in c for _, c in procs)}"
                      f" renderers={len(renderers)}")
            for pid in renderers[:1]:
                say("A1", f"{label}: renderer {status_of(pid)} ns {namespaces(pid)}")

        out = run([goto(f"http://127.0.0.1:{PORTS['dest']}/page", "g"), {"do": "hold"}],
                  exe=exe, on_hold=inspect, no_sandbox=no_sandbox)
        say("A1", f"{label}: abriu={out.get('launch', {}).get('ok')} pagina={short(out.get('g'))}"
                  f" {out.get('aborted', '')}")


def png_info(path):
    with open(path, "rb") as f:
        data = f.read()
    pos, idat, width, height, kind = 8, b"", 0, 0, 0
    while pos < len(data):
        size = struct.unpack(">I", data[pos:pos + 4])[0]
        tag, body = data[pos + 4:pos + 8], data[pos + 8:pos + 8 + size]
        if tag == b"IHDR":
            width, height, _, kind = struct.unpack(">IIBB", body[:10])
        elif tag == b"IDAT":
            idat += body
        pos += 12 + size
    bpp = 4 if kind == 6 else 3
    raw, stride = zlib.decompress(idat), width * bpp
    previous = bytearray(stride)
    pixel = None
    for y in range(height):
        start = y * (stride + 1)
        mode, row = raw[start], bytearray(raw[start + 1:start + 1 + stride])
        for x in range(stride):
            a = row[x - bpp] if x >= bpp else 0
            b = previous[x]
            c = previous[x - bpp] if x >= bpp else 0
            p = a + b - c
            paeth = min((abs(p - a), 0, a), (abs(p - b), 1, b), (abs(p - c), 2, c))[2]
            row[x] = (row[x] + (0, a, b, (a + b) // 2, paeth)[mode]) & 255
        previous = row
        if y == height - 10:
            pixel = tuple(row[30:33])
            break
    return width, height, pixel


def a2():
    for width in (800, 1200):
        folder = tempfile.mkdtemp()
        shots = [{"do": "shot", "path": f"{folder}/{i}.png", "label": f"s{i}"} for i in (1, 2)]
        out = run([goto(f"http://127.0.0.1:{PORTS['dest']}/tall", "g"), *shots], width=width)
        for i in (1, 2):
            path = f"{folder}/{i}.png"
            info = png_info(path) if os.path.exists(path) else None
            say("A2", f"viewport {width} captura {i}: {short(out.get(f's{i}'))}"
                      f" (largura, altura, pixel do rodape)={info}")
        say("A2", f"viewport {width}: mensagens CDP invalidas={out.get('end', {}).get('invalid_messages')}")


def make_certs():
    d = tempfile.mkdtemp()

    def ssl_cmd(*args):
        subprocess.run(["openssl", *args], check=True, capture_output=True, cwd=d)

    ssl_cmd("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem",
            "-days", "2", "-subj", "/CN=medicao-ca",
            "-addext", "basicConstraints=critical,CA:TRUE")
    ssl_cmd("req", "-newkey", "rsa:2048", "-nodes", "-keyout", "ok.key", "-out", "ok.csr",
            "-subj", "/CN=ok.test")
    with open(f"{d}/ext", "w") as f:
        f.write("subjectAltName=DNS:ok.test\nextendedKeyUsage=serverAuth\n")
    ssl_cmd("x509", "-req", "-in", "ok.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial",
            "-out", "ok.pem", "-days", "2", "-extfile", "ext")
    ssl_cmd("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "bad.key", "-out", "bad.pem",
            "-days", "2", "-subj", "/CN=bad.test", "-addext", "subjectAltName=DNS:bad.test")
    home = tempfile.mkdtemp()
    os.makedirs(f"{home}/.pki/nssdb")
    db = f"sql:{home}/.pki/nssdb"
    subprocess.run(["certutil", "-d", db, "-N", "--empty-password"], check=True, capture_output=True)
    subprocess.run(["certutil", "-d", db, "-A", "-t", "C,,", "-n", "medicao", "-i", f"{d}/ca.pem"],
                   check=True, capture_output=True)
    for name in ("ok", "bad"):
        server = Server(("127.0.0.1", 0), make_handler("direto-tls"))
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(f"{d}/{name}.pem", f"{d}/{name}.key")
        server.socket = context.wrap_socket(server.socket, server_side=True,
                                            do_handshake_on_connect=False)
        PORTS[f"tls_{name}"] = serve(server)
    return home


def a3(home):
    proxy = [("proxy-server", f"http://127.0.0.1:{PORTS['proxy']}")]
    for respect in (False, True):
        for name in ("ok", "bad"):
            n = nonce()
            out = run([goto(f"https://{name}.test:{PORTS[f'tls_{name}']}/nav-{n}", "g")],
                      args=proxy, respect_https=respect, env=[["HOME", home]])
            got = any(n in path for who, path, _ in HITS if who == "direto-tls")
            connected = any(f"{name}.test" in host for who, _, host in HITS if who == "proxy-connect")
            say("A3", f"respect_https={respect} certificado={name}: {short(out.get('g'))};"
                      f" CONNECT no proxy={connected}; servidor recebeu o HTTP={got}"
                      f" {out.get('aborted', '')}")


def a4():
    folder = tempfile.mkdtemp()
    planted = ["--no-sandbox", "--no-proxy-server", "--proxy-bypass-list=plantado.test"]
    fake = f"{folder}/lancador"
    with open(fake, "w") as f:
        f.write(f"#!/bin/sh\nexec {CHROME} \"$@\" {' '.join(planted)}\n")
    os.chmod(fake, 0o700)
    for label, exe in (("lancador falso", fake), ("google-chrome do sistema", WRAPPER),
                       ("binario", CHROME)):
        out = run([{"do": "cmdline", "label": "c"}], exe=exe,
                  args=[("proxy-server", f"http://127.0.0.1:{PORTS['proxy']}"),
                        ("proxy-bypass-list", "<-loopback>")])
        item = out.get("c") or {}
        if not item.get("ok"):
            say("A4", f"{label}: {short(out.get('c'))} {out.get('aborted', '')}")
            continue
        line = item["value"]
        say("A4", f"{label}: plantadas vistas pelo CDP={[p for p in planted if p in line]}")
        say("A4", f"{label}: proxy-bypass-list no CDP="
                  f"{[a for a in line if a.startswith('--proxy-bypass-list')]}")
        say("A4", f"{label}: flags={sorted(a.split('=')[0] for a in line if a.startswith('--'))}")


def a5():
    def probe(out, proc):
        port = urllib.parse.urlsplit(out["launch"]["ws"]).port
        url = f"http://127.0.0.1:{port}/json/version"
        for label, prefix in (("dono", []), ("outro usuario (nobody)", ["sudo", "-n", "-u", "nobody"])):
            r = subprocess.run([*prefix, "curl", "-s", "-m", "5", url], capture_output=True, text=True,
                               cwd="/")
            say("A5", f"{label}: codigo={r.returncode} leu o ws={'webSocketDebuggerUrl' in r.stdout}")
        r = subprocess.run(["ss", "-ltnH", f"sport = :{port}"], capture_output=True, text=True)
        say("A5", "escuta em: " + ", ".join(l.split()[3].rsplit(":", 1)[0] for l in r.stdout.splitlines()))

    run([{"do": "hold"}], on_hold=probe)


def tree(root, depth):
    found = set()
    for base, dirs, files in os.walk(root, onerror=lambda e: None):
        level = base[len(root):].count(os.sep)
        for name in dirs + files:
            found.add(os.path.relpath(os.path.join(base, name), root))
        if level >= depth:
            dirs[:] = []
    return found


def a6():
    for end in ("close", "kill", "drop", "sigkill"):
        home = tempfile.mkdtemp(prefix="herald-home-")
        profile = tempfile.mkdtemp(prefix="herald-perfil-")
        before_tmp = tree("/tmp", 0)

        def hold(out, proc):
            say("A6", f"{end}: perfil existe antes do fim={os.path.isdir(profile)}"
                      f" processos={len(processes(profile))}")
            if end == "sigkill":
                proc.kill()
                proc.wait()

        steps = [goto(f"http://127.0.0.1:{PORTS['dest']}/page", "g"), {"do": "hold"}]
        run(steps, exe=WRAPPER, profile=profile, keep=True, on_hold=hold, end=end,
            env=[["HOME", home]])
        time.sleep(3)
        new_tmp = sorted(tree("/tmp", 0) - before_tmp)
        say("A6", f"{end}: processos vivos={len(processes(profile))} perfil existe={os.path.isdir(profile)}")
        say("A6", f"{end}: novo em /tmp={new_tmp[:12]} ({len(new_tmp)})")
        new_home = sorted(tree(home, 3))
        say("A6", f"{end}: novo em HOME={new_home[:15]} ({len(new_home)})")
        cleanup(profile)


def a7(home):
    for label, on in (("sem a variavel", False), ("com SSLKEYLOGFILE", True)):
        path = tempfile.mktemp()
        env = [["HOME", home]] + ([["SSLKEYLOGFILE", path]] if on else [])
        out = run([goto(f"https://ok.test:{PORTS['tls_ok']}/nav-{nonce()}", "g")],
                  args=[("proxy-server", f"http://127.0.0.1:{PORTS['proxy']}")], env=env)
        size = os.path.getsize(path) if os.path.exists(path) else 0
        say("A7", f"{label}: pagina={short(out.get('g'))} arquivo de chaves escrito={size > 0}")


# ---------------------------------------------------------------- job B

DEFAULT_MINUS_POPUP = [
    ("disable-background-networking", None),
    ("enable-features", "NetworkService,NetworkServiceInProcess"),
    ("disable-background-timer-throttling", None), ("disable-backgrounding-occluded-windows", None),
    ("disable-breakpad", None), ("disable-client-side-phishing-detection", None),
    ("disable-component-extensions-with-background-pages", None), ("disable-default-apps", None),
    ("disable-dev-shm-usage", None), ("disable-features", "TranslateUI"),
    ("disable-hang-monitor", None), ("disable-ipc-flooding-protection", None),
    ("disable-prompt-on-repost", None), ("disable-renderer-backgrounding", None),
    ("disable-sync", None), ("force-color-profile", "srgb"), ("metrics-recording-only", None),
    ("no-first-run", None), ("enable-automation", None), ("password-store", "basic"),
    ("use-mock-keychain", None), ("enable-blink-features", "IdleDetection"), ("lang", "en_US"),
]
LOOPBACK = ("proxy-bypass-list", "<-loopback>")


def proxy_arg():
    return ("proxy-server", f"http://127.0.0.1:{PORTS['proxy']}")


def configs():
    """(rotulo, flags base, sem os padroes do chromiumoxide): padrao e lista candidata da 5c."""
    return (("padrao", [], False), ("candidata 5c", DEFAULT_MINUS_POPUP, True))


def net_setup():
    def sudo(*args):
        subprocess.run(["sudo", "-n", *args], check=True)

    sudo("ip", "link", "add", "d0", "type", "dummy")
    sudo("ip", "addr", "add", "169.254.77.1/32", "dev", "d0")
    sudo("ip", "-6", "addr", "add", "fe80::77/128", "dev", "d0")
    sudo("ip", "link", "set", "d0", "up")
    r = subprocess.run(["ip", "-4", "-o", "route", "get", "1.1.1.1"], capture_output=True, text=True,
                       check=True)
    return r.stdout.split(" src ")[1].split()[0]


def b1(ip):
    hosts = {"127.0.0.1": "127.0.0.1", "localhost": "localhost", "localhost.": "localhost.",
             "x.localhost": "x.localhost", "::1": "[::1]", "0.0.0.0": "0.0.0.0", "::": "[::]",
             "::ffff:127.0.0.1": "[::ffff:127.0.0.1]", "fe80::77": "[fe80::77]",
             "169.254.77.1": "169.254.77.1", "2130706433": "2130706433", "IP do runner": ip}
    d = PORTS["dest"]
    origin = f"http://127.0.0.1:{d}"
    public = f"http://public.test:{d}"
    for args_label, no_default in (("padrao", False), ("candidata 5c", True)):
        for bypass in (False, True):
            config = f"{args_label}, <-loopback>={bypass}"
            marks = {}

            def url(channel, host, scheme="http", path=None):
                n = nonce()
                marks[(channel, host)] = n
                return f"{scheme}://{hosts[host]}:{d}/{path or channel}-{n}"

            steps = [goto(url("nav", h), f"nav {h}") for h in hosts]
            for h in hosts:
                target = url("redirpub", h)
                steps.append(goto(f"{public}/r-{nonce()}?to={urllib.parse.quote(target)}", f"redirpub {h}"))

            fetch_js = ("Promise.all(%s.map(u=>fetch(u,{mode:'no-cors',signal:AbortSignal.timeout(4000)})"
                        ".then(()=>'ok',e=>String(e))))")
            ws_js = ("Promise.all(%s.map(u=>new Promise(r=>{try{const s=new WebSocket(u);"
                     "s.onopen=()=>r('open');s.onerror=()=>r('error');}catch(e){r(String(e))}"
                     "setTimeout(()=>r('prazo'),4000)})))")
            steps.append(goto(f"{origin}/page", "origem"))
            steps.append({"do": "eval", "label": "fetch", "js": fetch_js % json.dumps([url("fetch", h) for h in hosts])})
            redirects = [f"{origin}/r-{nonce()}?to={urllib.parse.quote(url('redir', h))}" for h in hosts]
            steps.append({"do": "eval", "label": "redir", "js": fetch_js % json.dumps(redirects)})
            steps.append({"do": "eval", "label": "ws",
                          "js": ws_js % json.dumps([url("ws", h, "ws") for h in hosts])})
            sw_js = ("navigator.serviceWorker.register('/sw.js').then(()=>navigator.serviceWorker.ready)"
                     ".then(reg=>new Promise(r=>{const c=new MessageChannel();"
                     "c.port1.onmessage=e=>r(e.data);reg.active.postMessage(%s,[c.port2]);"
                     "setTimeout(()=>r('sem resposta'),12000)}))")
            steps.append({"do": "eval", "label": "sw", "js": sw_js % json.dumps([url("sw", h) for h in hosts])})
            for h in hosts:  # um gesto por popup: o bloqueador corta o segundo do mesmo gesto
                steps.append({"do": "eval", "label": f"open {h}", "gesture": True,
                              "js": "window.open(%s,'_blank','noopener');'ok'" % json.dumps(url("open", h))})
            steps.append({"do": "wait", "ms": 4000})
            steps.append(goto(f"{public}/page", "publica"))
            steps.append({"do": "eval", "label": "fetchpub",
                          "js": fetch_js % json.dumps([url("fetchpub", h) for h in hosts])})

            args = (DEFAULT_MINUS_POPUP if no_default else []) + [proxy_arg()] + ([LOOPBACK] if bypass else [])
            out = run(steps, args=args, no_default_args=no_default, timeout=420)
            if "aborted" in out:
                say("B1", f"{config}: nao medido ({out['aborted']})")
                continue
            for channel in ("nav", "redirpub", "fetch", "redir", "ws", "sw", "open", "fetchpub"):
                say("B1", f"{config} canal {channel}: "
                          + "; ".join(f"{h}={outcome(marks[(channel, h)])}" for h in hosts))
                item = out.get(channel)
                if channel in ("fetch", "ws", "sw", "fetchpub", "redir"):
                    value = item.get("value") if item and item.get("ok") else short(item)
                    say("B1", f"{config} canal {channel} retorno JS: {str(value)[:600]}")
            say("B1", f"{config}: origem loopback={short(out.get('origem'))} publica={short(out.get('publica'))}")


RTC_JS = """(async()=>{
const ip=%s, stun=%d, turn=%d, direct=%d, wt=%d;
const a=new RTCPeerConnection({iceServers:[{urls:'stun:'+ip+':'+stun},
 {urls:'turn:'+ip+':'+turn+'?transport=tcp',username:'u',credential:'p'}]});
a.createDataChannel('x'); const b=new RTCPeerConnection();
await a.setLocalDescription(); await b.setRemoteDescription(a.localDescription);
await b.setLocalDescription(); await a.setRemoteDescription(b.localDescription);
await a.addIceCandidate({candidate:'candidate:1 1 udp 2122260223 '+ip+' '+direct+' typ host',sdpMid:'0',sdpMLineIndex:0});
let w='sem api'; try{const t=new WebTransport('https://'+ip+':'+wt+'/'); w='tentado';
 t.ready.catch(()=>{}); t.closed.catch(()=>{});}catch(e){w=String(e)}
await new Promise(r=>setTimeout(r,6000)); return w;})()"""


def listeners(ip):
    counts = {"stun": 0, "turn-tcp": 0, "candidato-direto": 0, "webtransport": 0}
    ports = {}

    def udp(name):
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.bind((ip, 0))
        ports[name] = s.getsockname()[1]

        def loop():
            while True:
                s.recvfrom(4096)
                counts[name] += 1

        threading.Thread(target=loop, daemon=True).start()

    for name in ("stun", "candidato-direto", "webtransport"):
        udp(name)
    s = socket.socket()
    s.bind((ip, 0))
    s.listen(20)
    ports["turn-tcp"] = s.getsockname()[1]

    def accept():
        while True:
            conn, _ = s.accept()
            counts["turn-tcp"] += 1
            conn.close()

    threading.Thread(target=accept, daemon=True).start()
    return counts, ports


POLICY = "/etc/opt/chrome/policies/managed/medicao.json"


def write_policy(data):
    subprocess.run(["sudo", "-n", "mkdir", "-p", os.path.dirname(POLICY)], check=True)
    if data is None:
        subprocess.run(["sudo", "-n", "rm", "-f", POLICY], check=True)
    else:
        subprocess.run(["sudo", "-n", "tee", POLICY], input=json.dumps(data), text=True, check=True,
                       stdout=subprocess.DEVNULL)


def b2(ip):
    counts, ports = listeners(ip)
    flag = ("webrtc-ip-handling-policy", "disable_non_proxied_udp")
    cases = (("sem proxy e sem a flag (controle)", [], None, False), ("sem a flag", [], None, True),
             ("com a flag", [flag], None, True),
             ("com a flag e politica default", [flag], {"WebRtcIPHandling": "default"}, True))
    for label, extra, policy, proxied, base, no_default in [
            (f"{c}, {name}", e, p, x, b, nd) for c, b, nd in configs() for name, e, p, x in cases]:
        mark = len(HITS)
        for key in counts:
            counts[key] = 0
        write_policy(policy)
        try:
            js = RTC_JS % (json.dumps(ip), ports["stun"], ports["turn-tcp"], ports["candidato-direto"],
                           ports["webtransport"])
            out = run([goto(f"http://127.0.0.1:{PORTS['dest']}/page", "g"),
                       {"do": "eval", "label": "rtc", "js": js}],
                      args=[*base, *([proxy_arg()] if proxied else []), *extra],
                      no_default_args=no_default)
        finally:
            write_policy(None)
        connects = {host for who, _, host in HITS[mark:] if who == "proxy-connect"}
        say("B2", f"{label}: CONNECT no proxy para " +
                  str({n: f"{ip}:{ports[n]}" in connects for n in ("turn-tcp", "webtransport")}))
        say("B2", f"{label}: pagina={short(out.get('g'))} js={short(out.get('rtc'))}"
                  f" webtransport={(out.get('rtc') or {}).get('value')} pacotes={dict(counts)}"
                  f" {out.get('aborted', '')}")


def b3(_ip):
    d = PORTS["dest"]
    pac = f"http://127.0.0.1:{d}/pac-"
    other = f"127.0.0.1:{PORTS['other']}"
    variants = [
        ("sem politica", None, []),
        ("so URLBlocklist", {}, []),
        ("ProxyMode=direct", {"ProxyMode": "direct"}, []),
        ("ProxySettings direct", {"ProxySettings": {"ProxyMode": "direct"}}, []),
        ("ProxyMode=fixed_servers outro", {"ProxyMode": "fixed_servers", "ProxyServer": other}, []),
        ("ProxySettings PAC outro", {"ProxySettings": {"ProxyMode": "pac_script", "ProxyPacUrl": pac + "outro"}}, []),
        ("ProxySettings PAC direct", {"ProxySettings": {"ProxyMode": "pac_script", "ProxyPacUrl": pac + "direct"}}, []),
        ("flag --no-proxy-server", None, [("no-proxy-server", None)]),
        ("flag --proxy-pac-url direct", None, [("proxy-pac-url", pac + "direct")]),
    ]
    managed = os.path.dirname(POLICY)
    say("B3", "politicas ja no runner: " + str(sorted(os.listdir(managed)) if os.path.isdir(managed) else []))
    for label, policy, extra, base, no_default in [
            (f"{c}, {name}", p, e, b, nd) for c, b, nd in configs() for name, p, e in variants]:
        write_policy(None if policy is None else {**policy, "URLBlocklist": ["blocked.test"]})
        canary, loop = nonce(), nonce()
        try:
            out = run([goto(f"http://blocked.test:{d}/nav-{nonce()}", "blocked"),
                       {"do": "eval", "label": "why", "js": "document.body.innerText"},
                       goto(f"http://{canary}.invalid:{d}/nav-{canary}", "canary"),
                       goto(f"http://127.0.0.1:{d}/nav-{loop}", "loop")],
                      args=[*base, proxy_arg(), LOOPBACK, *extra], no_default_args=no_default)
        finally:
            write_policy(None)
        read = "BLOCKED_BY_ADMINISTRATOR" in str([out.get("blocked"), out.get("why")])
        ok = outcome(canary) == "via proxy" and outcome(loop) == "via proxy"
        say("B3", f"{label}: politica lida={read} nome so do proxy={outcome(canary)}"
                  f" 127.0.0.1={outcome(loop)} {out.get('aborted', '')}")
        say("B4", f"{label}: criterio positivo passa={ok}")
    say("B3", "extensao forcada por politica: nao medido (exige CRX assinado)")


def b5(_ip):
    d = PORTS["dest"]
    for label, deny in (("sem negar", False), ("com Browser.setDownloadBehavior=deny", True)):
        home = tempfile.mkdtemp()
        n = nonce()
        steps = [{"do": "deny_downloads", "label": "deny"}] if deny else []
        steps += [goto(f"http://127.0.0.1:{d}/dl-{n}", "g"), {"do": "wait", "ms": 4000}]
        out = run(steps, env=[["HOME", home]])
        files = [f for _, _, names in os.walk(home) for f in names if "medicao" in f]
        say("B5", f"download {label}: pedido={outcome(n)} arquivos gravados={files}"
                  f" deny={short(out.get('deny')) if deny else '-'}")
    for label, no_default in (("padrao", False), ("candidata 5c", True)):
        n = nonce()
        js = f"window.open('http://127.0.0.1:{d}/open-{n}')===null"
        out = run([goto(f"http://127.0.0.1:{d}/page", "g"), {"do": "eval", "label": "open", "js": js},
                   {"do": "wait", "ms": 3000}, {"do": "pages", "label": "p"}],
                  args=DEFAULT_MINUS_POPUP if no_default else [], no_default_args=no_default)
        say("B5", f"popup sem gesto, {label}: bloqueado={(out.get('open') or {}).get('value')}"
                  f" pedido={outcome(n)} paginas={(out.get('p') or {}).get('value')}")
    dns()


def dns():
    log = tempfile.mktemp()
    with open(log, "w") as f:
        cap = subprocess.Popen(["sudo", "-n", "tcpdump", "-l", "-n", "-i", "any", "port", "53"],
                               stdout=f, stderr=subprocess.DEVNULL)
    time.sleep(2)
    marks = {}
    try:
        for label, args in (("sem proxy (controle)", []), ("com proxy", [proxy_arg()]),
                            ("com proxy e host-resolver-rules",
                             [proxy_arg(), ("host-resolver-rules", "MAP * ~NOTFOUND , EXCLUDE 127.0.0.1")])):
            nav, pre = nonce(), nonce()
            marks[label] = (nav, pre)
            js = ("const l=document.createElement('link');l.rel='dns-prefetch';"
                  f"l.href='//{pre}.example.com';document.head.appendChild(l);"
                  f"const a=document.createElement('a');a.href='http://{pre}a.example.com/';"
                  "document.body.appendChild(a);'ok'")
            run([goto(f"http://{nav}.example.com/", "g"), goto(f"http://127.0.0.1:{PORTS['dest']}/page", "p"),
                 {"do": "eval", "label": "e", "js": js}, {"do": "wait", "ms": 3000}], args=args)
    finally:
        time.sleep(2)
        subprocess.run(["sudo", "-n", "kill", str(cap.pid)], check=False)
        cap.wait(timeout=10)
    with open(log) as f:
        captured = f.read()
    if marks["sem proxy (controle)"][0] not in captured:
        return say("B5", "DNS: nao medido (o controle sem proxy nao apareceu na captura)")
    for label, (nav, pre) in marks.items():
        say("B5", f"DNS {label}: nome navegado vazou={nav in captured} dns-prefetch vazou={pre in captured}")


def main():
    version = subprocess.run([WRAPPER, "--version"], capture_output=True, text=True).stdout.strip()
    say("versao", version)
    start_web()
    if sys.argv[1] == "a":
        home = make_certs()
        scenario("A1", a1)
        scenario("A2", a2)
        scenario("A3", lambda: a3(home))
        scenario("A4", a4)
        scenario("A5", a5)
        scenario("A6", a6)
        scenario("A7", lambda: a7(home))
    else:
        ip = net_setup()
        for line, fn in (("B1", b1), ("B2", b2), ("B3", b3), ("B5", b5)):
            scenario(line, lambda fn=fn: fn(ip))


if __name__ == "__main__":
    main()
