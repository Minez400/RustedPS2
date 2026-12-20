use ps2_io::deflate::{adler32, crc32, inflate_gzip, inflate_raw, inflate_zlib, DeflateError};
use ps2_io::dns::{decode_dns_response, encode_dns_query};
use ps2_io::http::{
    decode_chunked_in_place, format_http_request, parse_http_response, parse_url,
    resolve_relative_url, HttpError, HttpMethod,
};
use ps2_io::json;
use ps2_io::net::{GetHostByNameResPkt, IpConfig, Ipv4Addr, RecvPkt, RestsPkt, SendPkt};
use ps2_io::rtc::{bcd_to_u8, Ps2DateTime};

#[test]
fn rtc_decodes_sony_cdvd_bcd_clock_accurately() {
    assert_eq!(bcd_to_u8(0x26), 26);
    assert_eq!(bcd_to_u8(0x59), 59);
    // [stat, sec=45, min=32, hour=17, pad, day=30, month=11, year=26 -> 2026]
    let dt = Ps2DateTime::from_cdvd_clock_bytes(&[0, 0x45, 0x32, 0x17, 0, 0x30, 0x11, 0x26]);
    assert_eq!(
        dt,
        Ps2DateTime {
            year: 2026,
            month: 11,
            day: 30,
            hour: 17,
            minute: 32,
            second: 45,
        }
    );
}

#[test]
fn deflate_inflates_stored_fixed_huffman_and_gzip_streams() {
    // 1. Raw DEFLATE stored block: "RUSTPS2"
    let stored = [0x01u8, 0x07, 0x00, 0xF8, 0xFF, b'R', b'U', b'S', b'T', b'P', b'S', b'2'];
    let mut out = [0u8; 64];
    let n = inflate_raw(&stored, &mut out).expect("stored inflate");
    assert_eq!(&out[..n], b"RUSTPS2");

    // 2. Fixed Huffman DEFLATE stream for "Hello PS2!"
    // Verified RFC 1951 fixed-huffman encoding of "Hello"
    let fixed_hello = [0xF3u8, 0x48, 0xCD, 0xC9, 0xC9, 0x07, 0x00];
    let n2 = inflate_raw(&fixed_hello, &mut out).expect("fixed huffman inflate");
    assert_eq!(&out[..n2], b"Hello");

    // 3. RFC 1952 GZIP wrapping fixed-huffman "Hello" with valid CRC32 + ISIZE
    let mut gz = Vec::new();
    gz.extend_from_slice(&[0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF]);
    gz.extend_from_slice(&fixed_hello);
    gz.extend_from_slice(&crc32(b"Hello").to_le_bytes());
    gz.extend_from_slice(&5u32.to_le_bytes());
    let n3 = inflate_gzip(&gz, &mut out).expect("gzip inflate");
    assert_eq!(&out[..n3], b"Hello");

    // 4. Corrupted GZIP trailer must fail checksum check
    let mut bad_gz = gz.clone();
    let last = bad_gz.len() - 5;
    bad_gz[last] ^= 0xFF;
    assert_eq!(inflate_gzip(&bad_gz, &mut out), Err(DeflateError::ChecksumMismatch));

    // 5. RFC 1950 ZLIB wrapping fixed-huffman "Hello" with valid & corrupted Adler-32
    let mut zl = Vec::new();
    zl.extend_from_slice(&[0x78, 0x9C]);
    zl.extend_from_slice(&fixed_hello);
    zl.extend_from_slice(&adler32(b"Hello").to_be_bytes());
    let n4 = inflate_zlib(&zl, &mut out).expect("zlib inflate");
    assert_eq!(&out[..n4], b"Hello");
    let last_zl = zl.len() - 1;
    zl[last_zl] ^= 0x01;
    assert_eq!(inflate_zlib(&zl, &mut out), Err(DeflateError::ChecksumMismatch));
}

#[test]
fn dns_encodes_rfc1035_query_and_decodes_compressed_a_record() {
    let mut q = [0u8; 128];
    let qlen = encode_dns_query(0x1234, "info.cern.ch", &mut q).expect("encode dns");
    assert_eq!(&q[0..2], &[0x12, 0x34]);
    assert_eq!(q[12], 4); // "info"
    assert_eq!(&q[13..17], b"info");

    // Construct matching DNS response with compressed pointer (0xC0 0x0C) -> 188.184.21.108
    let mut resp = Vec::new();
    resp.extend_from_slice(&q[..qlen]);
    resp[2] = 0x81; // QR=1, RD=1
    resp[3] = 0x80; // RA=1, RCODE=0
    resp[7] = 1; // ANCOUNT=1
    resp.extend_from_slice(&[
        0xC0, 0x0C, // pointer to QNAME
        0x00, 0x01, // TYPE = A
        0x00, 0x01, // CLASS = IN
        0x00, 0x00, 0x00, 0x3C, // TTL = 60
        0x00, 0x04, // RDLENGTH = 4
        188, 184, 21, 108,
    ]);

    let ip = decode_dns_response(&resp, 0x1234).expect("decode dns");
    assert_eq!(ip, Ipv4Addr::new(188, 184, 21, 108));
}

#[test]
fn http_url_parser_relative_resolution_request_response_and_chunked_work() {
    let u = parse_url("http://example.com:8080/api/v1?x=1").expect("parse url");
    assert_eq!(u.host, "example.com");
    assert_eq!(u.port, 8080);
    assert_eq!(u.path, "/api/v1?x=1");
    assert!(!u.is_https());

    let https_u = parse_url("https://pt.wikipedia.org/wiki/PlayStation_2").expect("parse https url");
    assert_eq!(https_u.scheme, "https");
    assert_eq!(https_u.host, "pt.wikipedia.org");
    assert_eq!(https_u.port, 443);
    assert_eq!(https_u.path, "/wiki/PlayStation_2");
    assert!(https_u.is_https());

    let mut rbuf = [0u8; 160];
    assert_eq!(
        resolve_relative_url("http://info.cern.ch/hypertext/WWW/TheProject.html", "Help.html", &mut rbuf),
        Some("http://info.cern.ch/hypertext/WWW/Help.html")
    );
    assert_eq!(
        resolve_relative_url("http://example.com/a/b", "/root", &mut rbuf),
        Some("http://example.com/root")
    );
    assert_eq!(
        resolve_relative_url("https://pt.wikipedia.org/wiki/PlayStation_2", "//upload.wikimedia.org/img.jpg", &mut rbuf),
        Some("https://upload.wikimedia.org/img.jpg")
    );
    assert_eq!(
        resolve_relative_url("https://pt.wikipedia.org/wiki/PlayStation_2", "/wiki/Sony", &mut rbuf),
        Some("https://pt.wikipedia.org/wiki/Sony")
    );

    let mut req = [0u8; 512];
    let rlen = format_http_request(HttpMethod::Get, &u, None, &mut req).expect("format req");
    let req_s = core::str::from_utf8(&req[..rlen]).unwrap();
    assert!(req_s.starts_with("GET /api/v1?x=1 HTTP/1.1\r\nHost: example.com:8080\r\n"));

    let mut raw_resp = b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nHello\r\n5\r\n PS2!\r\n0\r\n\r\n".to_vec();
    let parsed = parse_http_response(&raw_resp).expect("parse resp");
    assert_eq!(parsed.status, 200);
    assert_eq!(parsed.content_type, "text/html");
    assert!(parsed.chunked);
    let body_off = parsed.body_offset;
    let raw_len = parsed.body.len();
    let decoded_len = decode_chunked_in_place(&mut raw_resp, body_off, raw_len).expect("chunked");
    assert_eq!(&raw_resp[body_off..body_off + decoded_len], b"Hello PS2!");
}

#[test]
fn json_zero_alloc_reads_strings_ints_bools_and_skips_nested_objects() {
    let payload = r#"{ "nested": {"a": [1, 2, 3]}, "title": "RustedPS2", "fps": 60, "ok": true }"#;
    assert_eq!(json::get_str(payload, "title"), Some("RustedPS2"));
    assert_eq!(json::get_i64(payload, "fps"), Some(60));
    assert_eq!(json::get_bool(payload, "ok"), Some(true));
    assert_eq!(json::get_str(payload, "missing"), None);
}

#[test]
fn ip_config_and_ps2ips_rpc_structs_match_ps2sdk_abi() {
    assert_eq!(core::mem::size_of::<IpConfig>(), 32);
    assert_eq!(core::mem::size_of::<GetHostByNameResPkt>(), 12);
    assert_eq!(core::mem::size_of::<SendPkt>(), 100);
    assert_eq!(core::mem::size_of::<RecvPkt>(), 20);
    assert_eq!(core::mem::size_of::<RestsPkt>(), 144);

    let mut cfg = IpConfig::dhcp_sm0();
    assert_eq!(&cfg.netif_name, b"sm0\0");
    assert_eq!(cfg.dhcp_enabled, 1);
    assert!(!cfg.has_ip());
    cfg.ip = [10, 0, 2, 15];
    assert!(cfg.has_ip());
}

#[test]
fn http_and_json_reject_malformed_inputs_and_resolve_file_urls() {
    // Reject CRLF injection, port 0, and strip #fragment cleanly
    assert_eq!(parse_url("http://example.com:0/"), Err(HttpError::InvalidUrl));
    assert_eq!(
        parse_url("http://example.com/\r\nX-Injected: 1"),
        Err(HttpError::InvalidUrl)
    );
    let frag = parse_url("http://example.com/page#section").expect("strip fragment");
    assert_eq!(frag.path, "/page");

    // Relative resolution on file:// URLs and non-navigable schemes
    let mut rbuf = [0u8; 128];
    assert_eq!(
        resolve_relative_url("file://host:docs/index.html", "guide.html", &mut rbuf),
        Some("file://host:docs/guide.html")
    );
    assert_eq!(
        resolve_relative_url("http://example.com/", "mailto:test@example.com", &mut rbuf),
        None
    );
    assert_eq!(
        resolve_relative_url("http://example.com/", "javascript:void(0)", &mut rbuf),
        None
    );

    // Chunked decoder must reject huge hex chunk sizes without overflowing
    let mut bad_chunk = b"FFFFFFFF\r\nabc\r\n0\r\n\r\n".to_vec();
    let bad_len = bad_chunk.len();
    assert_eq!(
        decode_chunked_in_place(&mut bad_chunk, 0, bad_len),
        Err(HttpError::InvalidResponse)
    );

    // JSON parser must reject empty values and mismatched delimiters
    assert_eq!(json::get_raw(r#"{"a": , "b": 2}"#, "a"), None);
    assert_eq!(json::get_raw(r#"{"a": [1, 2}, "b": 2}"#, "b"), None);
}

#[test]
fn sbv_lmb_patch_and_select_pkt_match_ps2sdk_v2_abi() {
    use ps2_io::net::{DnsGetServerResPkt, SelectPkt};
    use ps2_io::sbv::{
        build_lmb_patch, decode_lui_addiu_v0, encode_mips_jal, inspect_loadfile_dispatch,
        SmodModInfo,
    };

    assert_eq!(core::mem::size_of::<SelectPkt>(), 36);
    assert_eq!(core::mem::size_of::<DnsGetServerResPkt>(), 4);
    assert_eq!(core::mem::size_of::<SmodModInfo>(), SmodModInfo::SIZE);

    // lui $v0, 0x0001; addiu $v0, $v0, -0x0100 (0xFF00) -> 0x0000_FF00
    assert_eq!(decode_lui_addiu_v0(0x3C02_0001, 0x2442_FF00), Some(0x0000_FF00));
    assert_eq!(decode_lui_addiu_v0(0x0000_0000, 0x2442_0000), None);

    let patched = build_lmb_patch(0x0012_0000, 0x0001_2340, 0x0001_4560);
    assert_eq!(patched[5], encode_mips_jal(0x0001_2340));
    assert_eq!(patched[15], encode_mips_jal(0x0001_4560));
    // result = 0x0012_0000 + 96 = 0x0012_0060 -> HI=0x0012, LO=0x0060
    assert_eq!(patched[7], 0x3C11_0012);
    assert_eq!(patched[9], 0x3631_0060);

    // Unpatched BIOS LOADFILE dispatch signature -> returns jump table slot #6
    let disp = [
        0x27BD_FFE8,
        0x2C82_0006,
        0x1440_0003,
        0xAFBF_0010,
        0x0000_0000,
        0x0000_1021,
        0x0004_1080,
        0x3C01_0002, // hi = 0x0002
        0x0000_0000,
        0x8C22_1000, // lo = +0x1000
    ];
    assert_eq!(inspect_loadfile_dispatch(&disp), Some(0x0002_1018));

    // Already patched BIOS (`sltiu $v0, $a0, 7`) -> returns None (idempotent)
    let mut already = disp;
    already[1] = 0x2C82_0007;
    assert_eq!(inspect_loadfile_dispatch(&already), None);

    // HTTP parser extracts Content-Length and tolerates non-UTF8 unrelated headers
    let raw = b"HTTP/1.1 200 OK\r\nX-Raw: \xFF\xFE\r\nContent-Type: text/html\r\nContent-Length: 5\r\n\r\nHello";
    let resp = parse_http_response(raw).expect("parse with non-utf8 header");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.content_length, Some(5));
    assert_eq!(resp.body, b"Hello");
}

#[test]
fn http_relative_dot_segments_file_root_and_partial_chunked_work() {
    use ps2_io::http::decode_chunked_partial_in_place;

    let mut rbuf = [0u8; 128];
    assert_eq!(
        resolve_relative_url("http://example.com/a/b/c.html", ".", &mut rbuf),
        Some("http://example.com/a/b/")
    );
    assert_eq!(
        resolve_relative_url("http://example.com/a/b/c.html", "..", &mut rbuf),
        Some("http://example.com/a/")
    );
    assert_eq!(
        resolve_relative_url("file://mc0:/SAVES/index.html", "/root.html", &mut rbuf),
        Some("file://mc0:/root.html")
    );

    // Truncated chunked body: strict fails, allow_partial yields complete prefix + finished=false
    let mut trunc = b"5\r\nHello\r\n5\r\nWo".to_vec();
    let tlen = trunc.len();
    assert_eq!(
        decode_chunked_partial_in_place(&mut trunc, 0, tlen, false),
        Err(HttpError::InvalidResponse)
    );
    let mut trunc2 = b"5\r\nHello\r\n5\r\nWo".to_vec();
    let tlen2 = trunc2.len();
    let (written, finished) =
        decode_chunked_partial_in_place(&mut trunc2, 0, tlen2, true).expect("partial chunked");
    assert!(!finished);
    assert_eq!(&trunc2[..written], b"HelloWo");
}

#[test]
fn ps2ips_io_chunk_cap_prevents_iop_lwip_buffer_overflow() {
    use ps2_io::net::{ps2ips_clamp_io_len, PS2IPS_MAX_IO_CHUNK};

    // Bundled `ps2ips.irx` has `lwip_buffer` at 0x0CC0 and `rpc_buffer` at 0x10E0 (1056 B gap).
    // With max 64 B alignment lead, `64 + PS2IPS_MAX_IO_CHUNK` must stay strictly below 1056 B.
    assert_eq!(PS2IPS_MAX_IO_CHUNK, 896);
    const { assert!(64 + PS2IPS_MAX_IO_CHUNK <= 1056 - 96) };
    assert_eq!(ps2ips_clamp_io_len(0), 0);
    assert_eq!(ps2ips_clamp_io_len(360), 360);
    assert_eq!(ps2ips_clamp_io_len(896), 896);
    assert_eq!(ps2ips_clamp_io_len(1024), 896);
    assert_eq!(ps2ips_clamp_io_len(262_144), 896);
}

#[test]
fn dns_cache_cookie_jar_and_partial_gzip_work_for_modern_https() {
    use ps2_io::cookies::CookieJar;
    use ps2_io::deflate::inflate_gzip_partial;
    use ps2_io::dns_cache::DnsCache;

    // 1. DNS LRU cache with TTL expiry
    let mut dns = DnsCache::<2>::new();
    dns.insert("pt.wikipedia.org", Ipv4Addr::new(198, 35, 26, 96), 60, 100);
    dns.insert("example.com", Ipv4Addr::new(93, 184, 216, 34), 300, 101);
    assert_eq!(
        dns.lookup("PT.WIKIPEDIA.ORG", 120),
        Some(Ipv4Addr::new(198, 35, 26, 96))
    );
    // Expired after 100 + 60
    assert_eq!(dns.lookup("pt.wikipedia.org", 161), None);
    // Inserting a third entry evicts expired slot without dropping live example.com
    dns.insert("news.ycombinator.com", Ipv4Addr::new(209, 216, 230, 240), 120, 162);
    assert_eq!(
        dns.lookup("example.com", 163),
        Some(Ipv4Addr::new(93, 184, 216, 34))
    );

    // 2. Cookie Jar domain scoping, Secure flag, and Max-Age=0 deletion
    let mut jar = CookieJar::<8>::new();
    jar.store_set_cookie(
        "pt.wikipedia.org",
        "/wiki/PS2",
        "WMF-Last-Access=01-Dec-2026; Path=/; Domain=.wikipedia.org; Secure",
    );
    // Cross-domain injection must be rejected
    jar.store_set_cookie("evil.test", "/", "hijack=1; Domain=wikipedia.org");
    let mut hdr = [0u8; 256];
    // Secure cookie must NOT be sent over plaintext HTTP
    assert_eq!(jar.format_cookie_header("pt.wikipedia.org", "/wiki/PS2", false, &mut hdr), 0);
    let n = jar.format_cookie_header("en.wikipedia.org", "/wiki/Main", true, &mut hdr);
    assert_eq!(
        core::str::from_utf8(&hdr[..n]).unwrap(),
        "Cookie: WMF-Last-Access=01-Dec-2026\r\n"
    );
    // Max-Age=0 deletes cookie
    jar.store_set_cookie(
        "pt.wikipedia.org",
        "/",
        "WMF-Last-Access=; Path=/; Domain=.wikipedia.org; Max-Age=0",
    );
    assert_eq!(jar.format_cookie_header("pt.wikipedia.org", "/", true, &mut hdr), 0);

    // 3. Partial gzip inflates prefix into undersized buffer cleanly
    let fixed_hello = [0xF3u8, 0x48, 0xCD, 0xC9, 0xC9, 0x07, 0x00];
    let mut gz = Vec::new();
    gz.extend_from_slice(&[0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF]);
    gz.extend_from_slice(&fixed_hello);
    gz.extend_from_slice(&crc32(b"Hello").to_le_bytes());
    gz.extend_from_slice(&5u32.to_le_bytes());
    let mut tiny = [0u8; 3];
    let (n_part, truncated) = inflate_gzip_partial(&gz, &mut tiny).expect("partial gzip");
    assert_eq!(n_part, 3);
    assert!(truncated);
    assert_eq!(&tiny, b"Hel");
}

#[test]
fn http_cookies_dns_json_and_deflate_hardening_regressions() {
    use ps2_io::cookies::CookieJar;
    use ps2_io::deflate::adler32;
    use ps2_io::dns::decode_dns_response_for_host;
    use ps2_io::http::{format_http_request, HttpMethod};

    // 1. Interior `/a/../b` normalization + POST Content-Length: 0 + chunked overrides Content-Length + 204
    let mut rbuf = [0u8; 128];
    assert_eq!(
        resolve_relative_url("http://example.com/x/y", "/a/b/../c/./d", &mut rbuf),
        Some("http://example.com/a/c/d")
    );
    let url = parse_url("http://example.com/api").unwrap();
    let mut req = [0u8; 512];
    let rlen = format_http_request(HttpMethod::Post, &url, None, &mut req).unwrap();
    let req_str = core::str::from_utf8(&req[..rlen]).unwrap();
    assert!(req_str.contains("Content-Length: 0\r\n"));

    let smuggle = b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nA\r\n0\r\n\r\n";
    let resp = parse_http_response(smuggle).unwrap();
    assert!(resp.chunked);
    assert_eq!(resp.content_length, None);

    let no_content = b"HTTP/1.1 204 No Content\r\nContent-Length: 10\r\n\r\n";
    let resp204 = parse_http_response(no_content).unwrap();
    assert_eq!(resp204.content_length, Some(0));

    // Reject missing final CRLF on chunked terminator
    let mut bad_end = b"1\r\nA\r\n0\r\nXX".to_vec();
    let bad_end_len = bad_end.len();
    assert_eq!(
        decode_chunked_in_place(&mut bad_end, 0, bad_end_len),
        Err(HttpError::InvalidResponse)
    );

    // 2. Cookies: block CRLF header injection, honor Expires=1970, protect Secure over HTTP
    let mut jar = CookieJar::<8>::new();
    jar.store_set_cookie_at("example.com", "/", "bad=val\r\nX-Inject: 1", true, Some(2_000_000_000));
    let mut chdr = [0u8; 256];
    assert_eq!(jar.format_cookie_header_at("example.com", "/", true, Some(2_000_000_000), &mut chdr), 0);

    jar.store_set_cookie_at("example.com", "/", "sid=ok; Secure; Max-Age=60", true, Some(1000));
    // Non-HTTPS cannot overwrite existing Secure cookie
    jar.store_set_cookie_at("example.com", "/", "sid=evil", false, Some(1010));
    let n = jar.format_cookie_header_at("example.com", "/", true, Some(1010), &mut chdr);
    assert_eq!(core::str::from_utf8(&chdr[..n]).unwrap(), "Cookie: sid=ok\r\n");
    // Expired after 1060
    assert_eq!(jar.format_cookie_header_at("example.com", "/", true, Some(1061), &mut chdr), 0);
    // Expires in 1970 deletes cookie
    jar.store_set_cookie_at("example.com", "/", "sid=x; Expires=Thu, 01 Jan 1970 00:00:00 GMT", true, Some(1020));
    assert_eq!(jar.format_cookie_header_at("example.com", "/", true, Some(1020), &mut chdr), 0);

    // 3. DNS: reject TC=1 truncated packets and mismatched question name
    let mut q = [0u8; 64];
    let qlen = encode_dns_query(0x1234, "example.com", &mut q).unwrap();
    let mut tc_resp = q[..qlen].to_vec();
    tc_resp[2] = 0x83; // QR=1, TC=1
    tc_resp[7] = 1; // ANCOUNT=1
    tc_resp.extend_from_slice(&[0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 1, 2, 3, 4]);
    assert!(decode_dns_response_for_host(&tc_resp, 0x1234, Some("example.com")).is_err());
    tc_resp[2] = 0x81; // QR=1, TC=0
    assert!(decode_dns_response_for_host(&tc_resp, 0x1234, Some("other.com")).is_err());
    assert_eq!(
        decode_dns_response_for_host(&tc_resp, 0x1234, Some("EXAMPLE.COM")).unwrap(),
        (Ipv4Addr::new(1, 2, 3, 4), 60)
    );

    // 4. JSON: strict commas and unescape with UTF-16 surrogate pair
    assert_eq!(json::get_raw(r#"{"a": 1 "b": 2}"#, "b"), None);
    assert_eq!(json::get_raw(r#"{"a": 1,}"#, "a"), None);
    let mut ubuf = [0u8; 64];
    let decoded = json::get_str_unescaped(
        r#"{"msg": "Hi\n\"PS2\"\u0021 \uD83D\uDE00"}"#,
        "msg",
        &mut ubuf,
    )
    .expect("unescape json");
    assert_eq!(decoded, "Hi\n\"PS2\"! 😀");

    // 5. Deferred-modulo Adler-32 over > 5552 bytes matches naive modulo
    let big = vec![0x5Au8; 12_345];
    let mut na = 1u32;
    let mut nb = 0u32;
    for &b in &big {
        na = (na + u32::from(b)) % 65_521;
        nb = (nb + na) % 65_521;
    }
    assert_eq!(adler32(&big), (nb << 16) | na);
}
