"""Interface Web E2EE + Ed25519 em arquivo unico para o ps2-chat."""

HTML_PAGE = r"""<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PS2 Chat E2EE</title>
<style>
  :root { color-scheme: dark; --bg:#0a0e1a; --panel:#121c32; --card:#0e1628; --bd:#2f4772; --cyan:#4ce0ff; --green:#57f287; --orange:#ff9f43; --text:#e8eefc; --muted:#8fa3c8; }
  * { box-sizing:border-box; font-family: system-ui, -apple-system, Segoe UI, Roboto, monospace; }
  body { margin:0; background:var(--bg); color:var(--text); min-height:100vh; display:flex; flex-direction:column; }
  header { background:var(--panel); border-bottom:1px solid var(--bd); padding:10px 16px; display:flex; flex-wrap:wrap; align-items:center; gap:10px; justify-content:space-between; }
  .brand { font-weight:700; color:var(--cyan); letter-spacing:.5px; }
  .pill { font-size:12px; padding:3px 8px; border-radius:999px; background:var(--card); border:1px solid var(--bd); color:var(--green); }
  .bar { background:var(--card); border-bottom:1px solid var(--bd); padding:10px 16px; display:flex; flex-wrap:wrap; gap:8px; align-items:center; }
  .bar label { font-size:12px; color:var(--muted); display:flex; flex-direction:column; gap:3px; }
  input, button { background:#182442; color:var(--text); border:1px solid var(--bd); border-radius:6px; padding:7px 10px; font-size:14px; }
  input:focus { outline:1px solid var(--cyan); }
  button { cursor:pointer; font-weight:600; background:#1c4d78; border-color:#2d78b8; }
  button:hover { background:#235e94; }
  button.out { background:#592731; border-color:#8f3c4c; }
  main { flex:1; max-width:920px; width:100%; margin:0 auto; padding:12px 16px; display:flex; flex-direction:column; gap:10px; }
  #log { flex:1; min-height:360px; max-height:66vh; overflow-y:auto; background:var(--card); border:1px solid var(--bd); border-radius:8px; padding:12px; display:flex; flex-direction:column; gap:6px; }
  .msg { line-height:1.4; word-break:break-word; font-size:14px; }
  .ts { color:var(--muted); font-size:12px; margin-right:6px; }
  .u-me { color:var(--green); font-weight:700; }
  .u-other { color:var(--cyan); font-weight:700; }
  .u-bad { color:var(--orange); font-weight:700; }
  .mac { color:var(--muted); font-size:11px; margin-right:4px; }
  form#sendForm { display:flex; gap:8px; }
  form#sendForm input { flex:1; }
  .status { font-size:12px; color:var(--muted); }
  .online { font-size:12px; color:var(--muted); }
</style>
</head>
<body>
<header>
  <span class="brand">PS2 CHAT &bull; Web + PS2 (E2EE)</span>
  <span id="onlineBadge" class="pill">Online: 0</span>
</header>

<div class="bar">
  <label>Nome <input id="inName" value="WebPlayer" maxlength="15" size="12"></label>
  <label>Senha (Ed25519) <input id="inPass" type="password" value="webpass" maxlength="32" size="12"></label>
  <label>Sala <input id="inRoom" value="#geral" maxlength="15" size="9"></label>
  <label>Chave E2EE <input id="inKey" value="rustedps2" maxlength="32" size="12"></label>
  <div style="display:flex;gap:6px;align-self:flex-end;">
    <button id="btnAuth" type="button">Entrar</button>
    <button id="btnOut" type="button" class="out" style="display:none;">Sair</button>
  </div>
</div>

<main>
  <div class="online" id="onlineList">Conectados: -</div>
  <div id="log"></div>
  <form id="sendForm">
    <input id="inMsg" placeholder="Entre com Nome e Senha acima para enviar mensagens..." maxlength="95" disabled>
    <button id="btnSend" type="submit" disabled>Enviar</button>
  </form>
  <div class="status" id="status">Visualizando mensagens criptografadas localmente no navegador (ChaCha20-Poly1305).</div>
</main>

<script>
(() => {
  const enc = new TextEncoder(), dec = new TextDecoder();
  const hex = b => Array.from(b, x => x.toString(16).padStart(2, "0")).join("");
  const unhex = s => {
    const out = new Uint8Array(s.length / 2);
    for (let i = 0; i < out.length; i++) out[i] = parseInt(s.slice(i * 2, i * 2 + 2), 16);
    return out;
  };
  const concat = (...arrs) => {
    let n = 0; for (const a of arrs) n += a.length;
    const out = new Uint8Array(n); let p = 0;
    for (const a of arrs) { out.set(a, p); p += a.length; }
    return out;
  };
  const leBig = b => { let v = 0n; for (let i = b.length - 1; i >= 0; i--) v = (v << 8n) | BigInt(b[i]); return v; };
  const bigLe = (v, len) => { const out = new Uint8Array(len); for (let i = 0; i < len; i++) { out[i] = Number(v & 255n); v >>= 8n; } return out; };
  const mod = (a, m) => ((a % m) + m) % m;
  const modInv = (a, m) => {
    let [t, nt, r, nr] = [0n, 1n, m, mod(a, m)];
    while (nr !== 0n) {
      const q = r / nr;
      [t, nt] = [nt, t - q * nt];
      [r, nr] = [nr, r - q * nr];
    }
    return t < 0n ? t + m : t;
  };
  const modPow = (b, e, m) => {
    let r = 1n; b = mod(b, m);
    while (e > 0n) { if (e & 1n) r = (r * b) % m; b = (b * b) % m; e >>= 1n; }
    return r;
  };

  // --- SHA-256 + HMAC + HKDF ---
  const K256 = new Uint32Array([
    0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
    0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
    0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
    0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
    0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
    0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
    0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
    0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2
  ]);
  const rotr32 = (x, n) => (x >>> n) | (x << (32 - n));
  function sha256(msg) {
    const ml = msg.length, padLen = ((ml + 9 + 63) & ~63);
    const buf = new Uint8Array(padLen);
    buf.set(msg); buf[ml] = 0x80;
    const dv = new DataView(buf.buffer);
    dv.setUint32(padLen - 4, (ml * 8) >>> 0, false);
    dv.setUint32(padLen - 8, Math.floor((ml * 8) / 0x100000000), false);
    const h = new Uint32Array([0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19]);
    const w = new Uint32Array(64);
    for (let o = 0; o < padLen; o += 64) {
      for (let i = 0; i < 16; i++) w[i] = dv.getUint32(o + i * 4, false);
      for (let i = 16; i < 64; i++) {
        const s0 = rotr32(w[i-15],7) ^ rotr32(w[i-15],18) ^ (w[i-15] >>> 3);
        const s1 = rotr32(w[i-2],17) ^ rotr32(w[i-2],19) ^ (w[i-2] >>> 10);
        w[i] = (w[i-16] + s0 + w[i-7] + s1) >>> 0;
      }
      let [a,b,c,d,e,f,g,hh] = h;
      for (let i = 0; i < 64; i++) {
        const S1 = rotr32(e,6) ^ rotr32(e,11) ^ rotr32(e,25);
        const ch = (e & f) ^ (~e & g);
        const t1 = (hh + S1 + ch + K256[i] + w[i]) >>> 0;
        const S0 = rotr32(a,2) ^ rotr32(a,13) ^ rotr32(a,22);
        const maj = (a & b) ^ (a & c) ^ (b & c);
        const t2 = (S0 + maj) >>> 0;
        hh = g; g = f; f = e; e = (d + t1) >>> 0; d = c; c = b; b = a; a = (t1 + t2) >>> 0;
      }
      h[0]+=a; h[1]+=b; h[2]+=c; h[3]+=d; h[4]+=e; h[5]+=f; h[6]+=g; h[7]+=hh;
    }
    const out = new Uint8Array(32), ov = new DataView(out.buffer);
    for (let i = 0; i < 8; i++) ov.setUint32(i * 4, h[i] >>> 0, false);
    return out;
  }
  function hmacSha256(key, data) {
    let k = key.length > 64 ? sha256(key) : key;
    const ipad = new Uint8Array(64), opad = new Uint8Array(64);
    for (let i = 0; i < 64; i++) { const v = k[i] || 0; ipad[i] = v ^ 0x36; opad[i] = v ^ 0x5c; }
    return sha256(concat(opad, sha256(concat(ipad, data))));
  }
  const hkdfExtract = (salt, ikm) => hmacSha256(salt, ikm);
  const hkdfExpand32 = (prk, info) => hmacSha256(prk, concat(info, new Uint8Array([1])));

  // --- SHA-512 (BigInt 64-bit) para Ed25519 ---
  const M64 = 0xffffffffffffffffn;
  const rotr64 = (x, n) => ((x >> BigInt(n)) | (x << BigInt(64 - n))) & M64;
  const K512 = [
    0x428a2f98d728ae22n,0x7137449123ef65cdn,0xb5c0fbcfec4d3b2fn,0xe9b5dba58189dbbcn,
    0x3956c25bf348b538n,0x59f111f1b605d019n,0x923f82a4af194f9bn,0xab1c5ed5da6d8118n,
    0xd807aa98a3030242n,0x12835b0145706fben,0x243185be4ee4b28cn,0x550c7dc3d5ffb4e2n,
    0x72be5d74f27b896fn,0x80deb1fe3b1696b1n,0x9bdc06a725c71235n,0xc19bf174cf692694n,
    0xe49b69c19ef14ad2n,0xefbe4786384f25e3n,0x0fc19dc68b8cd5b5n,0x240ca1cc77ac9c65n,
    0x2de92c6f592b0275n,0x4a7484aa6ea6e483n,0x5cb0a9dcbd41fbd4n,0x76f988da831153b5n,
    0x983e5152ee66dfabn,0xa831c66d2db43210n,0xb00327c898fb213fn,0xbf597fc7beef0ee4n,
    0xc6e00bf33da88fc2n,0xd5a79147930aa725n,0x06ca6351e003826fn,0x142929670a0e6e70n,
    0x27b70a8546d22ffcn,0x2e1b21385c26c926n,0x4d2c6dfc5ac42aedn,0x53380d139d95b3dfn,
    0x650a73548baf63den,0x766a0abb3c77b2a8n,0x81c2c92e47edaee6n,0x92722c851482353bn,
    0xa2bfe8a14cf10364n,0xa81a664bbc423001n,0xc24b8b70d0f89791n,0xc76c51a30654be30n,
    0xd192e819d6ef5218n,0xd69906245565a910n,0xf40e35855771202an,0x106aa07032bbd1b8n,
    0x19a4c116b8d2d0c8n,0x1e376c085141ab53n,0x2748774cdf8eeb99n,0x34b0bcb5e19b48a8n,
    0x391c0cb3c5c95a63n,0x4ed8aa4ae3418acbn,0x5b9cca4f7763e373n,0x682e6ff3d6b2b8a3n,
    0x748f82ee5defb2fcn,0x78a5636f43172f60n,0x84c87814a1f0ab72n,0x8cc702081a6439ecn,
    0x90befffa23631e28n,0xa4506cebde82bde9n,0xbef9a3f7b2c67915n,0xc67178f2e372532bn,
    0xca273eceea26619cn,0xd186b8c721c0c207n,0xeada7dd6cde0eb1en,0xf57d4f7fee6ed178n,
    0x06f067aa72176fban,0x0a637dc5a2c898a6n,0x113f9804bef90daen,0x1b710b35131c471bn,
    0x28db77f523047d84n,0x32caab7b40c72493n,0x3c9ebe0a15c9bebcn,0x431d67c49c100d4cn,
    0x4cc5d4becb3e42b6n,0x597f299cfc657e2an,0x5fcb6fab3ad6faecn,0x6c44198c4a475817n
  ];
  function sha512(msg) {
    const ml = msg.length, padLen = ((ml + 17 + 127) & ~127);
    const buf = new Uint8Array(padLen);
    buf.set(msg); buf[ml] = 0x80;
    let bits = BigInt(ml) * 8n;
    for (let i = 0; i < 8; i++) { buf[padLen - 1 - i] = Number(bits & 255n); bits >>= 8n; }
    const H = [
      0x6a09e667f3bcc908n,0xbb67ae8584caa73bn,0x3c6ef372fe94f82bn,0xa54ff53a5f1d36f1n,
      0x510e527fade682d1n,0x9b05688c2b3e6c1fn,0x1f83d9abfb41bd6bn,0x5be0cd19137e2179n
    ];
    const w = new Array(80);
    for (let o = 0; o < padLen; o += 128) {
      for (let i = 0; i < 16; i++) {
        let v = 0n;
        for (let j = 0; j < 8; j++) v = (v << 8n) | BigInt(buf[o + i * 8 + j]);
        w[i] = v;
      }
      for (let i = 16; i < 80; i++) {
        const s0 = rotr64(w[i-15],1) ^ rotr64(w[i-15],8) ^ (w[i-15] >> 7n);
        const s1 = rotr64(w[i-2],19) ^ rotr64(w[i-2],61) ^ (w[i-2] >> 6n);
        w[i] = (w[i-16] + s0 + w[i-7] + s1) & M64;
      }
      let [a,b,c,d,e,f,g,hh] = H;
      for (let i = 0; i < 80; i++) {
        const S1 = rotr64(e,14) ^ rotr64(e,18) ^ rotr64(e,41);
        const ch = (e & f) ^ ((~e & M64) & g);
        const t1 = (hh + S1 + ch + K512[i] + w[i]) & M64;
        const S0 = rotr64(a,28) ^ rotr64(a,34) ^ rotr64(a,39);
        const maj = (a & b) ^ (a & c) ^ (b & c);
        const t2 = (S0 + maj) & M64;
        hh = g; g = f; f = e; e = (d + t1) & M64; d = c; c = b; b = a; a = (t1 + t2) & M64;
      }
      const n = [a,b,c,d,e,f,g,hh];
      for (let i = 0; i < 8; i++) H[i] = (H[i] + n[i]) & M64;
    }
    const out = new Uint8Array(64);
    for (let i = 0; i < 8; i++) {
      let v = H[i];
      for (let j = 7; j >= 0; j--) { out[i * 8 + j] = Number(v & 255n); v >>= 8n; }
    }
    return out;
  }

  // --- Ed25519 (RFC 8032) ---
  const EDP = (1n << 255n) - 19n;
  const EDL = (1n << 252n) + 27742317777372353535851937790883648493n;
  const EDD = mod(-121665n * modInv(121666n, EDP), EDP);
  const EDD2 = (2n * EDD) % EDP;
  const EDBX = 15112221349535400772501151409588531511454012693041857206046113283949847762202n;
  const EDBY = mod(4n * modInv(5n, EDP), EDP);
  const EDB = [EDBX, EDBY, 1n, (EDBX * EDBY) % EDP];
  function edAdd(p1, p2) {
    const [x1,y1,z1,t1] = p1, [x2,y2,z2,t2] = p2;
    const A = mod((y1 - x1) * (y2 - x2), EDP);
    const B = mod((y1 + x1) * (y2 + x2), EDP);
    const C = mod(t1 * EDD2 * t2, EDP);
    const D = mod(2n * z1 * z2, EDP);
    const E = mod(B - A, EDP), F = mod(D - C, EDP), G = mod(D + C, EDP), H = mod(B + A, EDP);
    return [(E*F)%EDP, (G*H)%EDP, (F*G)%EDP, (E*H)%EDP];
  }
  function edMul(s, pt) {
    let acc = [0n, 1n, 1n, 0n], base = pt;
    while (s > 0n) { if (s & 1n) acc = edAdd(acc, base); base = edAdd(base, base); s >>= 1n; }
    return acc;
  }
  function edCompress([x, y, z]) {
    const zi = modInv(z, EDP), xn = (x * zi) % EDP, yn = (y * zi) % EDP;
    const out = bigLe(yn, 32);
    out[31] |= Number(xn & 1n) << 7;
    return out;
  }
  function edSignSeed(seed32, msg) {
    const az = sha512(seed32);
    const ab = az.slice(0, 32);
    ab[0] &= 248; ab[31] &= 63; ab[31] |= 64;
    const a = leBig(ab);
    const pk = edCompress(edMul(a, EDB));
    const r = leBig(sha512(concat(az.slice(32, 64), msg))) % EDL;
    const R = edCompress(edMul(r, EDB));
    const k = leBig(sha512(concat(R, pk, msg))) % EDL;
    const s = (r + k * a) % EDL;
    return { pk, sig: concat(R, bigLe(s, 32)) };
  }

  // --- ChaCha20-Poly1305 (RFC 8439) ---
  const rotl32 = (x, n) => ((x << n) | (x >>> (32 - n))) >>> 0;
  function qround(s, a, b, c, d) {
    s[a] = (s[a] + s[b]) >>> 0; s[d] = rotl32(s[d] ^ s[a], 16);
    s[c] = (s[c] + s[d]) >>> 0; s[b] = rotl32(s[b] ^ s[c], 12);
    s[a] = (s[a] + s[b]) >>> 0; s[d] = rotl32(s[d] ^ s[a], 8);
    s[c] = (s[c] + s[d]) >>> 0; s[b] = rotl32(s[b] ^ s[c], 7);
  }
  function chachaBlock(key32, counter, nonce12) {
    const st = new Uint32Array(16);
    st[0]=0x61707865; st[1]=0x3320646e; st[2]=0x79622d32; st[3]=0x6b206574;
    const kv = new DataView(key32.buffer, key32.byteOffset, 32);
    const nv = new DataView(nonce12.buffer, nonce12.byteOffset, 12);
    for (let i = 0; i < 8; i++) st[4 + i] = kv.getUint32(i * 4, true);
    st[12] = counter >>> 0;
    for (let i = 0; i < 3; i++) st[13 + i] = nv.getUint32(i * 4, true);
    const x = new Uint32Array(st);
    for (let i = 0; i < 10; i++) {
      qround(x,0,4,8,12); qround(x,1,5,9,13); qround(x,2,6,10,14); qround(x,3,7,11,15);
      qround(x,0,5,10,15); qround(x,1,6,11,12); qround(x,2,7,8,13); qround(x,3,4,9,14);
    }
    const out = new Uint8Array(64), ov = new DataView(out.buffer);
    for (let i = 0; i < 16; i++) ov.setUint32(i * 4, (x[i] + st[i]) >>> 0, true);
    return out;
  }
  function chachaXor(key32, ctr, nonce12, data) {
    const out = new Uint8Array(data.length);
    for (let o = 0; o < data.length; o += 64) {
      const blk = chachaBlock(key32, ctr++, nonce12);
      const take = Math.min(64, data.length - o);
      for (let i = 0; i < take; i++) out[o + i] = data[o + i] ^ blk[i];
    }
    return out;
  }
  function poly1305Tag(otk32, aad, ct) {
    const P1305 = (1n << 130n) - 5n;
    const r = leBig(otk32.slice(0, 16)) & 0x0ffffffc0ffffffc0ffffffc0fffffffn;
    const s = leBig(otk32.slice(16, 32));
    let acc = 0n;
    const feed = bytes => {
      for (let o = 0; o < bytes.length; o += 16) {
        const blk = bytes.slice(o, o + 16);
        const n = leBig(blk) + (1n << BigInt(8 * blk.length));
        acc = ((acc + n) * r) % P1305;
      }
    };
    const pad16 = b => b.length % 16 === 0 ? b : concat(b, new Uint8Array(16 - (b.length % 16)));
    feed(pad16(aad));
    feed(pad16(ct));
    const lens = new Uint8Array(16);
    const lv = new DataView(lens.buffer);
    lv.setUint32(0, aad.length >>> 0, true);
    lv.setUint32(8, ct.length >>> 0, true);
    feed(lens);
    return bigLe((acc + s) & ((1n << 128n) - 1n), 16);
  }
  function aeadSeal(key32, nonce12, aad, plain) {
    const ct = chachaXor(key32, 1, nonce12, plain);
    const otk = chachaBlock(key32, 0, nonce12).slice(0, 32);
    const tag = poly1305Tag(otk, aad, ct);
    return { ct, tag };
  }
  function aeadOpen(key32, nonce12, aad, ct, tag) {
    const otk = chachaBlock(key32, 0, nonce12).slice(0, 32);
    const exp = poly1305Tag(otk, aad, ct);
    let diff = 0; for (let i = 0; i < 16; i++) diff |= exp[i] ^ tag[i];
    if (diff !== 0) return null;
    return chachaXor(key32, 1, nonce12, ct);
  }

  // --- Protocolo ps2-chat ---
  function deriveAuthSeed(name, password, mac6) {
    const salt = sha256(concat(enc.encode("ps2-chat-auth-v1\0"), enc.encode(name), new Uint8Array([0]), mac6, new Uint8Array([0,0,0,1])));
    const pw = enc.encode(password);
    let u = hmacSha256(pw, salt);
    const acc = new Uint8Array(u);
    for (let r = 1; r < 256; r++) {
      u = hmacSha256(pw, u);
      for (let i = 0; i < 32; i++) acc[i] ^= u[i];
    }
    return acc;
  }
  function deriveRoomKey(room, secret) {
    const prk = hkdfExtract(enc.encode("ps2-chat-room-e2ee-v2"), enc.encode(secret));
    return hkdfExpand32(prk, enc.encode(room).slice(0, 32));
  }
  const msgAad = (room, user, macHexLower) => enc.encode(`${room}\t${user}\t${macHexLower}`);

  // --- Estado da UI ---
  const WEB_MAC = new Uint8Array([0x02, 0x57, 0x45, 0x42, 0x00, 0x01]);
  const WEB_MAC_HEX = hex(WEB_MAC);
  let session = null; // { token, name, room }
  let lastId = 0;
  let seenIds = new Set();

  const $ = id => document.getElementById(id);
  const logEl = $("log"), statusEl = $("status");

  function fmtTime(ts) {
    const d = new Date(ts * 1000);
    return d.toTimeString().slice(0, 5);
  }
  function currentRoom() {
    let r = $("inRoom").value.trim() || "#geral";
    return r.startsWith("#") ? r : "#" + r;
  }
  function currentRoomKey() {
    return deriveRoomKey(currentRoom(), $("inKey").value || "rustedps2");
  }
  function appendLine(ts, user, mac, text, badKey) {
    const row = document.createElement("div");
    row.className = "msg";
    const isMe = session && session.name === user;
    const tspan = document.createElement("span");
    tspan.className = "ts"; tspan.textContent = fmtTime(ts);
    const mspan = document.createElement("span");
    mspan.className = "mac"; mspan.textContent = `[${mac.slice(-4).toUpperCase()}]`;
    const uspan = document.createElement("span");
    uspan.className = badKey ? "u-bad" : (isMe ? "u-me" : "u-other");
    uspan.textContent = `${user}: `;
    const bspan = document.createElement("span");
    bspan.textContent = text;
    if (badKey) bspan.style.color = "#ff9f43";
    row.append(tspan, mspan, uspan, bspan);
    logEl.appendChild(row);
    logEl.scrollTop = logEl.scrollHeight;
  }

  async function poll() {
    try {
      const room = currentRoom();
      const res = await fetch(`/api/state?room=${encodeURIComponent(room)}&since=${lastId}${session ? "&token=" + encodeURIComponent(session.token) : ""}`);
      if (!res.ok) return;
      const data = await res.json();
      $("onlineBadge").textContent = `Online: ${data.online.length}`;
      $("onlineList").textContent = "Conectados em " + room + ": " + (data.online.length ? data.online.join(", ") : "-");
      if (data.messages.length) {
        const key = currentRoomKey();
        for (const m of data.messages) {
          if (seenIds.has(m.id)) continue;
          seenIds.add(m.id);
          lastId = Math.max(lastId, m.id);
          const aad = msgAad(room, m.user, m.mac.toLowerCase());
          const pt = aeadOpen(key, unhex(m.nonce_hex), aad, unhex(m.ct_hex), unhex(m.tag_hex));
          if (pt) appendLine(m.ts, m.user, m.mac, dec.decode(pt), false);
          else appendLine(m.ts, m.user, m.mac, "[chave E2EE diferente]", true);
        }
      }
    } catch (_) {}
  }

  function resetLogAndPoll() {
    logEl.innerHTML = "";
    lastId = 0;
    seenIds.clear();
    poll();
  }
  $("inKey").addEventListener("change", resetLogAndPoll);
  $("inRoom").addEventListener("change", resetLogAndPoll);

  $("btnAuth").addEventListener("click", async () => {
    const name = $("inName").value.trim();
    const pass = $("inPass").value;
    const room = currentRoom();
    if (!name || !pass) { statusEl.textContent = "Informe nome e senha."; return; }
    statusEl.textContent = "Autenticando com desafio Ed25519...";
    try {
      const chRes = await fetch("/api/challenge", {
        method: "POST", headers: {"Content-Type":"application/json"},
        body: JSON.stringify({ name, mac: WEB_MAC_HEX })
      });
      const ch = await chRes.json();
      if (!ch.challenge_hex) { statusEl.textContent = ch.error || "Erro no desafio."; return; }
      const seed = deriveAuthSeed(name, pass, WEB_MAC);
      const loginMsg = concat(enc.encode("ps2-chat-login:" + name + "\t"), WEB_MAC, unhex(ch.challenge_hex));
      const { pk, sig } = edSignSeed(seed, loginMsg);
      const loRes = await fetch("/api/login", {
        method: "POST", headers: {"Content-Type":"application/json"},
        body: JSON.stringify({ name, mac: WEB_MAC_HEX, room, challenge_hex: ch.challenge_hex, pk_hex: hex(pk), sig_hex: hex(sig) })
      });
      const lo = await loRes.json();
      if (!lo.ok) { statusEl.textContent = lo.error || "Falha no login."; return; }
      session = { token: lo.token, name, room };
      $("inMsg").disabled = false; $("btnSend").disabled = false;
      $("inMsg").placeholder = "Digite sua mensagem (cifrada no navegador com ChaCha20-Poly1305)...";
      $("btnAuth").style.display = "none"; $("btnOut").style.display = "inline-block";
      $("inName").disabled = true; $("inPass").disabled = true;
      statusEl.textContent = lo.info;
      resetLogAndPoll();
    } catch (e) {
      statusEl.textContent = "Erro de rede ao autenticar.";
    }
  });

  $("btnOut").addEventListener("click", async () => {
    if (session) {
      await fetch("/api/logout", { method:"POST", headers:{"Content-Type":"application/json"}, body: JSON.stringify({ token: session.token }) }).catch(()=>{});
    }
    session = null;
    $("inMsg").disabled = true; $("btnSend").disabled = true;
    $("inMsg").placeholder = "Entre com Nome e Senha acima para enviar mensagens...";
    $("btnAuth").style.display = "inline-block"; $("btnOut").style.display = "none";
    $("inName").disabled = false; $("inPass").disabled = false;
    statusEl.textContent = "Desconectado.";
  });

  $("sendForm").addEventListener("submit", async e => {
    e.preventDefault();
    if (!session) return;
    const txt = $("inMsg").value.trim();
    if (!txt) return;
    const room = currentRoom();
    const key = currentRoomKey();
    const nonce = crypto.getRandomValues(new Uint8Array(12));
    const aad = msgAad(room, session.name, WEB_MAC_HEX);
    const { ct, tag } = aeadSeal(key, nonce, aad, enc.encode(txt.slice(0, 95)));
    $("inMsg").value = "";
    const res = await fetch("/api/send", {
      method: "POST", headers: {"Content-Type":"application/json"},
      body: JSON.stringify({ token: session.token, room, nonce_hex: hex(nonce), tag_hex: hex(tag), ct_hex: hex(ct) })
    });
    const r = await res.json();
    if (!r.ok) statusEl.textContent = r.error || "Erro ao enviar.";
    else poll();
  });

  poll();
  setInterval(poll, 1000);
})();
</script>
</body>
</html>
"""
