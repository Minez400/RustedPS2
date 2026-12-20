//! Speed Dial tiles, bookmarks, and built-in help/network HTML pages for `ps2-browser`.

use ps2::prelude::{rgb, Rgba32};

#[derive(Clone, Copy)]
pub struct SpeedDialTile {
    pub title: &'static str,
    pub domain: &'static str,
    pub subtitle: &'static str,
    pub url: &'static str,
    pub badge: &'static str,
    pub accent: Rgba32,
}

/// Iconic PS3-style Speed Dial cards shown on `about:home` (native TLS 1.3 HTTPS + HTTP + host:).
pub const SPEED_DIAL: [SpeedDialTile; 6] = [
    SpeedDialTile {
        title: "Wikipedia PT",
        domain: "pt.wikipedia.org",
        subtitle: "Artigo PlayStation 2 via HTTPS",
        url: "https://pt.wikipedia.org/wiki/PlayStation_2",
        badge: "TLS",
        accent: rgb(16, 146, 92),
    },
    SpeedDialTile {
        title: "Hacker News",
        domain: "news.ycombinator",
        subtitle: "Tecnologia ao vivo em TLS 1.3",
        url: "https://news.ycombinator.com/",
        badge: "TLS",
        accent: rgb(224, 110, 24),
    },
    SpeedDialTile {
        title: "CNN Lite",
        domain: "lite.cnn.com",
        subtitle: "Noticias globais em HTTPS leve",
        url: "https://lite.cnn.com/",
        badge: "NEWS",
        accent: rgb(204, 42, 62),
    },
    SpeedDialTile {
        title: "NPR Text",
        domain: "text.npr.org",
        subtitle: "Jornalismo rapido em TLS 1.3",
        url: "https://text.npr.org/",
        badge: "TLS",
        accent: rgb(32, 112, 224),
    },
    SpeedDialTile {
        title: "Pudim.com.br",
        domain: "pudim.com.br",
        subtitle: "Teste classico de imagem JPEG",
        url: "http://pudim.com.br/",
        badge: "IMG",
        accent: rgb(168, 92, 32),
    },
    SpeedDialTile {
        title: "YouTube PS2",
        domain: "rps2 proxy /yt",
        subtitle: "Buscar e assistir videos R2VS",
        url: "about:youtube",
        badge: "VIDEO",
        accent: rgb(214, 34, 42),
    },
];

pub const BOOKMARKS: [(&str, &str); 10] = [
    ("Pagina Inicial (Speed Dial)", "about:home"),
    ("YouTube PS2 (Streaming R2VS)", "about:youtube"),
    ("Wikipedia PT - PlayStation 2", "https://pt.wikipedia.org/wiki/PlayStation_2"),
    ("Hacker News (HTTPS TLS 1.3)", "https://news.ycombinator.com/"),
    ("CNN Lite (HTTPS TLS 1.3)", "https://lite.cnn.com/"),
    ("NPR Text (HTTPS TLS 1.3)", "https://text.npr.org/"),
    ("DuckDuckGo HTML (HTTPS)", "https://html.duckduckgo.com/html/"),
    ("Pudim.com.br - Imagem JPEG", "http://pudim.com.br/"),
    ("CERN - 1o Site da Web", "http://info.cern.ch/"),
    ("Pagina Local (host:index.html)", "file://host:index.html"),
];

pub const OSK_SHORTCUTS: [(&str, &str); 6] = [
    ("https://", "https://"),
    ("http://", "http://"),
    (".com", ".com"),
    (".org", ".org"),
    (".com.br", ".com.br"),
    ("LIMPAR", ""),
];

pub const ABOUT_HELP_HTML: &[u8] = br#"<html>
<head><title>Controles do Navegador PS2</title></head>
<body>
<h1>Controles no Estilo Console (PS3)</h1>
<p>Navegue livremente com o cursor analogico ou com o D-Pad - clique em qualquer link, aba ou botao da barra superior com [X].</p>
<hr>
<h2>Navegacao Principal</h2>
<li>Analogico Esquerdo: mover o cursor na tela (como mouse do PS3)</li>
<li>Analogico Direito: rolar a pagina suavemente para cima / baixo</li>
<li>D-Pad (Setas): alternar entre links / cards ou rolar a pagina</li>
<li>[X] Cruz: clicar no botao, aba, barra de endereco ou link apontado</li>
<li>[O] Circulo: voltar pagina (ou fechar menu / teclado)</li>
<hr>
<h2>Atalhos Rapidos</h2>
<li>[L1 / R1]: Historico Voltar / Avancar</li>
<li>[L2 / R2]: Alternar entre Abas abertas</li>
<li>[^] Triangulo: abrir Menu Lateral do Navegador (Abas, Tema, Rede)</li>
<li>[Start]: digitar URL ou pesquisar direto na Web (FrogFind)</li>
<li>[Select]: abrir Favoritos</li>
<hr>
<a href="about:home">Voltar para Pagina Inicial</a>
<a href="about:network">Guia de Rede PCSX2 (DEV9)</a>
</body>
</html>"#;

pub const ABOUT_NETWORK_HTML: &[u8] = br#"<html>
<head><title>Configurar Internet no PCSX2 / PS2</title></head>
<body>
<h1>Como Ativar Internet Real no PCSX2</h1>
<p>A pilha de rede nativa 100% Rust do RustedPS2 (rps2-dev9.irx + rps2-smap.irx no IOP e TCP/IP/TLS 1.3 no Emotion Engine) ja esta embutida neste navegador com DHCP automatico em sm0.</p>
<hr>
<h2>Passo a Passo no PCSX2</h2>
<li>1. Abra Configuracoes -> Rede e HDD (DEV9) -> aba Ethernet.</li>
<li>2. Marque "Habilitado".</li>
<li>3. Em "Tipo de Dispositivo Ethernet", escolha "Sockets" (NAT nativo, sem precisar instalar Npcap/WinPcap!).</li>
<li>4. Reinicie o ELF ou clique em "Reconectar Rede" no menu [^]. Em 1 a 2 segundos o selo no topo mudara para ONLINE com seu IP (ex: 10.0.2.15).</li>
<hr>
<h2>HTTPS / TLS 1.3 Nativo no PlayStation 2</h2>
<p>O RustedPS2 implementa TLS 1.3 (RFC 8446) nativo em Rust puro #![no_std] com troca de chaves X25519, cifras ChaCha20-Poly1305 e AES-128-GCM, GZIP, Cache DNS e Cookies de sessao!</p>
<hr>
<a href="https://pt.wikipedia.org/wiki/PlayStation_2">Testar agora: Wikipedia PT (HTTPS)</a>
<a href="https://news.ycombinator.com/">Testar agora: Hacker News (HTTPS)</a>
<a href="https://lite.cnn.com/">Testar agora: CNN Lite (HTTPS)</a>
<a href="http://pudim.com.br/">Testar agora: Pudim.com.br (Imagem JPEG)</a>
<a href="about:home">Voltar para Pagina Inicial</a>
</body>
</html>"#;
