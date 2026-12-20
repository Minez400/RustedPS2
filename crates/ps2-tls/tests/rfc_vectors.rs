fn hex_bytes(s: &str) -> Vec<u8> {
    let clean: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    assert!(clean.len().is_multiple_of(2));
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).unwrap())
        .collect()
}

fn hex32(s: &str) -> [u8; 32] {
    let v = hex_bytes(s);
    let mut out = [0u8; 32];
    out.copy_from_slice(&v);
    out
}

#[test]
fn sha256_hmac_hkdf_and_tls13_labels_match_rfc_vectors() {
    // FIPS 180-4: SHA-256("abc")
    assert_eq!(
        ps2_tls::sha256::Sha256::digest(b"abc"),
        hex32("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    // FIPS 180-4: SHA-256("")
    let empty_hash = ps2_tls::sha256::Sha256::digest(b"");
    assert_eq!(
        empty_hash,
        hex32("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    );
    // Multi-block streaming SHA-256 matches one-shot digest
    let mut st = ps2_tls::sha256::Sha256::new();
    st.update(b"abcdbcdecdefdefgefghfghighijhijk");
    st.update(b"ijkljklmklmnlmnomnopnopq");
    assert_eq!(
        st.finalize(),
        hex32("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1")
    );

    // RFC 4231 Test Case 2: HMAC-SHA256("Jefe", "what do ya want for nothing?")
    assert_eq!(
        ps2_tls::sha256::hmac_sha256(b"Jefe", b"what do ya want for nothing?"),
        hex32("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")
    );

    // RFC 8448 §3: Early Secret = HKDF-Extract(0, 0)
    let early = ps2_tls::sha256::hkdf_extract(&[0u8; 32], &[0u8; 32]);
    assert_eq!(
        early,
        hex32("33ad0a1c607ec03b09e6cd9893680ce210adf300aa1f2660e1b22e10f170f92a")
    );
    // RFC 8448 §3: Derive-Secret(early, "derived", "")
    let derived = ps2_tls::sha256::derive_secret(&early, b"derived", &empty_hash);
    assert_eq!(
        derived,
        hex32("6f2615a108c702c5678f54fc9dbab69716c076189c48250cebeac3576c3611ba")
    );

    // TlsRng deterministic output differs across consecutive blocks
    let mut rng = ps2_tls::rng::TlsRng::from_seed([0x42; 32]);
    let mut a = [0u8; 32];
    let mut b = [0u8; 32];
    rng.fill_bytes(&mut a);
    rng.fill_bytes(&mut b);
    assert_ne!(a, [0u8; 32]);
    assert_ne!(a, b);
}

#[test]
fn x25519_matches_rfc7748_test_vectors_and_rejects_low_order_points() {
    use ps2_tls::x25519::{x25519, x25519_public_key, x25519_shared_secret};

    // RFC 7748 §5.2 test vector 1
    let scalar1 = hex32("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4");
    let u1 = hex32("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c");
    assert_eq!(
        x25519(scalar1, u1),
        hex32("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552")
    );

    // RFC 7748 §5.2 iterated test vector (k=9, u=9 -> 1 and 1000 iterations)
    let mut k = [0u8; 32];
    k[0] = 9;
    let mut u = k;
    let k1 = x25519(k, u);
    assert_eq!(
        k1,
        hex32("422c8e7a6227d7bca1350b3e2bb7279f7897b87bb6854b783c60e80311ae3079")
    );
    for _ in 0..1000 {
        let next = x25519(k, u);
        u = k;
        k = next;
    }
    assert_eq!(
        k,
        hex32("684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51")
    );

    // RFC 7748 §6.1 Diffie-Hellman Alice/Bob key exchange
    let alice_sk = hex32("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
    let alice_pk = x25519_public_key(alice_sk);
    assert_eq!(
        alice_pk,
        hex32("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
    );
    let bob_sk = hex32("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
    let bob_pk = x25519_public_key(bob_sk);
    assert_eq!(
        bob_pk,
        hex32("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f")
    );
    let shared_a = x25519_shared_secret(alice_sk, bob_pk).expect("valid shared secret");
    let shared_b = x25519_shared_secret(bob_sk, alice_pk).expect("valid shared secret");
    assert_eq!(shared_a, shared_b);
    assert_eq!(
        shared_a,
        hex32("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742")
    );

    // Low-order point (all zeros) must be rejected
    assert_eq!(x25519_shared_secret(alice_sk, [0u8; 32]), None);
}

#[test]
fn chacha20_poly1305_and_aes128_gcm_match_rfc8439_and_nist_vectors() {
    use ps2_tls::aes_gcm::{aes128_gcm_open, aes128_gcm_seal};
    use ps2_tls::chacha20::{chacha20_poly1305_open, chacha20_poly1305_seal};

    // 1. RFC 8439 §2.8.2 ("Ladies and Gentlemen of the class of '99...")
    let key = hex32("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f");
    let nonce_v = hex_bytes("070000004041424344454647");
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&nonce_v);
    let aad = hex_bytes("50515253c0c1c2c3c4c5c6c7");
    let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
    let expected_ct = hex_bytes(
        "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d6\
         3dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b36\
         92ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc\
         3ff4def08e4b7a9de576d26586cec64b6116",
    );
    let expected_tag = hex_bytes("1ae10b594f09e26a7e902ecbd0600691");

    let mut buf = pt.to_vec();
    let tag = chacha20_poly1305_seal(&key, &nonce, &aad, &mut buf);
    assert_eq!(buf, expected_ct);
    assert_eq!(&tag[..], &expected_tag[..]);

    // Tampered tag must fail and leave ciphertext untouched
    let mut bad_tag = tag;
    bad_tag[15] ^= 0x01;
    assert!(!chacha20_poly1305_open(&key, &nonce, &aad, &mut buf, &bad_tag));
    assert_eq!(buf, expected_ct);

    // Authentic tag must decrypt cleanly
    assert!(chacha20_poly1305_open(&key, &nonce, &aad, &mut buf, &tag));
    assert_eq!(&buf[..], &pt[..]);

    // 2. NIST SP 800-38D AES-128-GCM Test Case 4 (with AAD + 60-byte plaintext)
    let aes_key_v = hex_bytes("feffe9928665731c6d6a8f9467308308");
    let mut aes_key = [0u8; 16];
    aes_key.copy_from_slice(&aes_key_v);
    let iv_v = hex_bytes("cafebabefacedbaddecaf888");
    let mut iv = [0u8; 12];
    iv.copy_from_slice(&iv_v);
    let gcm_aad = hex_bytes("feedfacedeadbeeffeedfacedeadbeefabaddad2");
    let gcm_pt = hex_bytes(
        "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a72\
         1c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
    );
    let gcm_expected_ct = hex_bytes(
        "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e\
         21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091",
    );
    let gcm_expected_tag = hex_bytes("5bc94fbc3221a5db94fae95ae7121a47");

    let mut gcm_buf = gcm_pt.clone();
    let gcm_tag = aes128_gcm_seal(&aes_key, &iv, &gcm_aad, &mut gcm_buf);
    assert_eq!(gcm_buf, gcm_expected_ct);
    assert_eq!(&gcm_tag[..], &gcm_expected_tag[..]);

    let mut bad_gcm_tag = gcm_tag;
    bad_gcm_tag[0] ^= 0x80;
    assert!(!aes128_gcm_open(&aes_key, &iv, &gcm_aad, &mut gcm_buf, &bad_gcm_tag));
    assert!(aes128_gcm_open(&aes_key, &iv, &gcm_aad, &mut gcm_buf, &gcm_tag));
    assert_eq!(gcm_buf, gcm_pt);
}

#[test]
fn tls13_record_layer_encrypts_decrypts_strips_padding_and_checks_x509_san() {
    use ps2_tls::record::{TrafficKey, CONTENT_APPLICATION_DATA, CONTENT_HANDSHAKE};
    use ps2_tls::x509::{host_matches_pattern, inspect_leaf_cert};
    use ps2_tls::{CipherSuite, TlsError};

    // 1. Both cipher suites roundtrip multiple sequential records (seq=0, seq=1) with nonce XOR
    for suite in [CipherSuite::ChaCha20Poly1305Sha256, CipherSuite::Aes128GcmSha256] {
        let secret = [0xABu8; 32];
        let mut tx = TrafficKey::from_secret(suite, &secret);
        let mut rx = TrafficKey::from_secret(suite, &secret);

        let mut rec = [0u8; 128];
        let rlen = tx
            .encrypt_record(CONTENT_HANDSHAKE, b"hello tls13", &mut rec)
            .expect("encrypt rec 0");
        assert_eq!(rec[0], CONTENT_APPLICATION_DATA);
        let hdr: [u8; 5] = rec[..5].try_into().unwrap();
        let (ctype, plen) = rx
            .decrypt_record(&hdr, &mut rec[5..rlen])
            .expect("decrypt rec 0");
        assert_eq!(ctype, CONTENT_HANDSHAKE);
        assert_eq!(&rec[5..5 + plen], b"hello tls13");

        // Second record with trailing zero padding inside inner plaintext (RFC 8446 §5.4)
        let rlen2 = tx
            .encrypt_record_padded(CONTENT_APPLICATION_DATA, b"GET /", 7, &mut rec)
            .expect("encrypt padded rec 1");
        let hdr2: [u8; 5] = rec[..5].try_into().unwrap();
        let (ctype2, plen2) = rx
            .decrypt_record(&hdr2, &mut rec[5..rlen2])
            .expect("decrypt rec 1");
        assert_eq!(ctype2, CONTENT_APPLICATION_DATA);
        assert_eq!(&rec[5..5 + plen2], b"GET /");

        // Replaying record 1 under seq=2 must fail authentication
        let rlen3 = tx
            .encrypt_record(CONTENT_APPLICATION_DATA, b"tamper", &mut rec)
            .expect("encrypt rec 2");
        rec[8] ^= 0xFF;
        let hdr3: [u8; 5] = rec[..5].try_into().unwrap();
        assert_eq!(
            rx.decrypt_record(&hdr3, &mut rec[5..rlen3]),
            Err(TlsError::DecryptFailed)
        );
    }

    // 2. Hostname wildcard rules (RFC 6125)
    assert!(host_matches_pattern("pt.wikipedia.org", "PT.WIKIPEDIA.ORG"));
    assert!(host_matches_pattern("*.wikipedia.org", "pt.wikipedia.org"));
    assert!(!host_matches_pattern("*.wikipedia.org", "wikipedia.org"));
    assert!(!host_matches_pattern("*.wikipedia.org", "a.b.wikipedia.org"));
    assert!(!host_matches_pattern("*.org", "wikipedia.org"));

    // 3. Synthetic minimal X.509 DER with SAN OID 2.5.29.17 -> dNSName "*.wikipedia.org"
    fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
        let mut v = vec![tag];
        if body.len() < 128 {
            v.push(body.len() as u8);
        } else {
            v.push(0x82);
            v.extend_from_slice(&(body.len() as u16).to_be_bytes());
        }
        v.extend_from_slice(body);
        v
    }
    let san_oid = der_tlv(0x06, &[0x55, 0x1D, 0x11]); // 2.5.29.17
    let dns_entry = der_tlv(0x82, b"*.wikipedia.org");
    let san_seq = der_tlv(0x30, &dns_entry);
    let san_octet = der_tlv(0x04, &san_seq);
    let mut ext_body = Vec::new();
    ext_body.extend_from_slice(&san_oid);
    ext_body.extend_from_slice(&san_octet);
    let ext = der_tlv(0x30, &ext_body);
    let exts = der_tlv(0xA3, &der_tlv(0x30, &ext));
    let mut tbs_body = Vec::new();
    tbs_body.extend_from_slice(&der_tlv(0xA0, &der_tlv(0x02, &[2]))); // version v3
    tbs_body.extend_from_slice(&der_tlv(0x02, &[1])); // serial
    tbs_body.extend_from_slice(&der_tlv(0x30, &[])); // sig alg
    tbs_body.extend_from_slice(&der_tlv(0x30, &[])); // issuer
    tbs_body.extend_from_slice(&der_tlv(0x30, &[])); // validity
    tbs_body.extend_from_slice(&der_tlv(0x30, &[])); // subject
    tbs_body.extend_from_slice(&der_tlv(0x30, &[])); // spki
    tbs_body.extend_from_slice(&exts);
    let tbs = der_tlv(0x30, &tbs_body);
    let mut cert_body = Vec::new();
    cert_body.extend_from_slice(&tbs);
    cert_body.extend_from_slice(&der_tlv(0x30, &[]));
    cert_body.extend_from_slice(&der_tlv(0x03, &[0]));
    let cert_der = der_tlv(0x30, &cert_body);

    let ok = inspect_leaf_cert(&cert_der, "pt.wikipedia.org").expect("parse cert");
    assert!(ok.has_san);
    assert!(ok.hostname_matched);
    let mismatch = inspect_leaf_cert(&cert_der, "evil.example.com").expect("parse cert");
    assert!(!mismatch.hostname_matched);
}

#[test]
fn tls13_key_schedule_matches_rfc8448_and_full_fragmented_handshake_succeeds() {
    use ps2_tls::handshake::{TlsBuffers, TlsConfig, TlsStream};
    use ps2_tls::key_schedule::{finished_verify_data, KeySchedule};
    use ps2_tls::record::{
        NetStream, TrafficKey, CONTENT_APPLICATION_DATA, CONTENT_CHANGE_CIPHER_SPEC,
        CONTENT_HANDSHAKE, TLS_LEGACY_VERSION,
    };
    use ps2_tls::rng::TlsRng;
    use ps2_tls::sha256::Sha256;
    use ps2_tls::x25519::{x25519_public_key, x25519_shared_secret};
    use ps2_tls::x509::TlsVerifyMode;
    use ps2_tls::{CipherSuite, TlsError};

    // 1. RFC 8448 §3 exact key-schedule verification (Handshake Secret + traffic secrets)
    let rfc_shared = hex32("8bd4054fb55b9d63fdfbacf9f04b9f0d35e6d63f537563efd46272900f89492d");
    let rfc_hello_hash = hex32("860c06edc07858ee8e78f0e7428c58edd6b43f2ca3e6e95f02ed063cf0e1cad8");
    let mut ks = KeySchedule::new();
    let hs = ks.advance_handshake(&rfc_shared, &rfc_hello_hash);
    assert_eq!(
        hs.client_handshake_secret,
        hex32("b3eddb126e067f35a780b3abf45e2d8f3b1a950738f52e9600746a0e27a55a21")
    );
    assert_eq!(
        hs.server_handshake_secret,
        hex32("b67b7d690cc16c4e75e54213cb2d37b4e9c912bcded9105d42befd59d391ad38")
    );

    // 2. In-memory mock TLS 1.3 server exercising:
    //    - ChangeCipherSpec middlebox record
    //    - Certificate fragmented across 3 separate encrypted TLS records
    //    - Post-handshake NewSessionTicket silently skipped
    //    - Encrypted HTTP response + CloseNotify EOF
    struct MockServerStream {
        server_sk: [u8; 32],
        client_buf: Vec<u8>,
        to_client: Vec<u8>,
        read_pos: usize,
        responded_hello: bool,
        responded_app: bool,
        transcript: Sha256,
        s_hs: Option<TrafficKey>,
        c_hs: Option<TrafficKey>,
        s_ap: Option<TrafficKey>,
        c_ap: Option<TrafficKey>,
        ks: KeySchedule,
    }

    impl MockServerStream {
        fn new() -> Self {
            Self {
                server_sk: [0x55; 32],
                client_buf: Vec::new(),
                to_client: Vec::new(),
                read_pos: 0,
                responded_hello: false,
                responded_app: false,
                transcript: Sha256::new(),
                s_hs: None,
                c_hs: None,
                s_ap: None,
                c_ap: None,
                ks: KeySchedule::new(),
            }
        }

        fn push_plain_rec(&mut self, ctype: u8, body: &[u8]) {
            self.to_client.push(ctype);
            self.to_client.extend_from_slice(&TLS_LEGACY_VERSION);
            self.to_client.extend_from_slice(&(body.len() as u16).to_be_bytes());
            self.to_client.extend_from_slice(body);
        }

        fn push_enc_rec(&mut self, use_app: bool, inner_type: u8, body: &[u8]) {
            let mut rec = vec![0u8; body.len() + 64];
            let k = if use_app {
                self.s_ap.as_mut().unwrap()
            } else {
                self.s_hs.as_mut().unwrap()
            };
            let n = k.encrypt_record(inner_type, body, &mut rec).unwrap();
            self.to_client.extend_from_slice(&rec[..n]);
        }

        fn build_server_flight(&mut self, ch_hs: &[u8]) {
            // Find client x25519 key share (0x00 0x1d 0x00 0x20 + 32 bytes) inside ClientHello
            let mut client_pub = [0u8; 32];
            let needle = [0x00u8, 0x1D, 0x00, 0x20];
            let pos = ch_hs.windows(4).position(|w| w == needle).expect("x25519 share");
            client_pub.copy_from_slice(&ch_hs[pos + 4..pos + 36]);

            // Copy client's legacy_session_id (offset 4 + 2 + 32 = 38)
            let sid_len = ch_hs[38] as usize;
            let sid = &ch_hs[39..39 + sid_len];

            self.transcript.update(ch_hs);

            // Build ServerHello choosing ChaCha20-Poly1305 (0x1303)
            let server_pub = x25519_public_key(self.server_sk);
            let mut sh_body = Vec::new();
            sh_body.extend_from_slice(&TLS_LEGACY_VERSION);
            sh_body.extend_from_slice(&[0x77u8; 32]); // server random
            sh_body.push(sid.len() as u8);
            sh_body.extend_from_slice(sid);
            sh_body.extend_from_slice(&0x1303u16.to_be_bytes());
            sh_body.push(0); // compression null
            let mut exts = Vec::new();
            // supported_versions (0x002b) = 0x0304
            exts.extend_from_slice(&[0x00, 0x2B, 0x00, 0x02, 0x03, 0x04]);
            // key_share (0x0033) = x25519 + 32 bytes
            exts.extend_from_slice(&[0x00, 0x33, 0x00, 0x24, 0x00, 0x1D, 0x00, 0x20]);
            exts.extend_from_slice(&server_pub);
            sh_body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
            sh_body.extend_from_slice(&exts);

            let mut sh_hs = vec![2u8, 0, (sh_body.len() >> 8) as u8, sh_body.len() as u8];
            sh_hs.extend_from_slice(&sh_body);
            self.transcript.update(&sh_hs);
            self.push_plain_rec(CONTENT_HANDSHAKE, &sh_hs);
            // Middlebox ChangeCipherSpec right after ServerHello
            self.push_plain_rec(CONTENT_CHANGE_CIPHER_SPEC, &[1]);

            let shared = x25519_shared_secret(self.server_sk, client_pub).unwrap();
            let hhash = self.transcript.clone().finalize();
            let hs_sec = self.ks.advance_handshake(&shared, &hhash);
            self.s_hs = Some(TrafficKey::from_secret(
                CipherSuite::ChaCha20Poly1305Sha256,
                &hs_sec.server_handshake_secret,
            ));
            self.c_hs = Some(TrafficKey::from_secret(
                CipherSuite::ChaCha20Poly1305Sha256,
                &hs_sec.client_handshake_secret,
            ));

            // EncryptedExtensions (empty)
            let ee = [8u8, 0, 0, 2, 0, 0];
            self.transcript.update(&ee);
            self.push_enc_rec(false, CONTENT_HANDSHAKE, &ee);

            // Minimal valid leaf cert with real Ed25519 SPKI + CN="ps2.test" wrapped in TLS 1.3 Certificate,
            // intentionally fragmented across 3 separate TLS records!
            let ed_seed = [0x42u8; 32];
            let (ed_pk, _) = ps2_tls::sig_verify::ed25519_sign_seed(&ed_seed, b"");
            let fake_cert = build_cn_ed25519_cert("ps2.test", &ed_pk);
            let mut cert_body = Vec::new();
            cert_body.push(0); // empty request context
            let entry_len = 3 + fake_cert.len() + 2;
            cert_body.extend_from_slice(&[(entry_len >> 16) as u8, (entry_len >> 8) as u8, entry_len as u8]);
            cert_body.extend_from_slice(&[
                (fake_cert.len() >> 16) as u8,
                (fake_cert.len() >> 8) as u8,
                fake_cert.len() as u8,
            ]);
            cert_body.extend_from_slice(&fake_cert);
            cert_body.extend_from_slice(&[0, 0]); // empty cert extensions
            let mut cert_hs = vec![11u8, (cert_body.len() >> 16) as u8, (cert_body.len() >> 8) as u8, cert_body.len() as u8];
            cert_hs.extend_from_slice(&cert_body);
            self.transcript.update(&cert_hs);
            // Split Certificate across 3 fragments!
            let p1 = cert_hs.len() / 3;
            let p2 = (cert_hs.len() * 2) / 3;
            self.push_enc_rec(false, CONTENT_HANDSHAKE, &cert_hs[..p1]);
            self.push_enc_rec(false, CONTENT_HANDSHAKE, &cert_hs[p1..p2]);
            self.push_enc_rec(false, CONTENT_HANDSHAKE, &cert_hs[p2..]);

            // Real RFC 8446 §4.4.3 Ed25519 CertificateVerify over transcript hash
            let cert_hash = self.transcript.clone().finalize();
            let mut cv_input = [0x20u8; 130];
            cv_input[64..98].copy_from_slice(b"TLS 1.3, server CertificateVerify\0");
            cv_input[98..130].copy_from_slice(&cert_hash);
            let (_, ed_sig) = ps2_tls::sig_verify::ed25519_sign_seed(&ed_seed, &cv_input);
            let mut cv = vec![15u8, 0, 0, 68, 0x08, 0x07, 0x00, 64];
            cv.extend_from_slice(&ed_sig);
            self.transcript.update(&cv);
            self.push_enc_rec(false, CONTENT_HANDSHAKE, &cv);

            // Server Finished
            let sfin_v = finished_verify_data(
                &hs_sec.server_handshake_secret,
                &self.transcript.clone().finalize(),
            );
            let mut sfin = vec![20u8, 0, 0, 32];
            sfin.extend_from_slice(&sfin_v);
            self.transcript.update(&sfin);
            self.push_enc_rec(false, CONTENT_HANDSHAKE, &sfin);

            let ap_sec = self.ks.advance_application(&self.transcript.clone().finalize());
            self.s_ap = Some(TrafficKey::from_secret(
                CipherSuite::ChaCha20Poly1305Sha256,
                &ap_sec.server_app_secret,
            ));
            self.c_ap = Some(TrafficKey::from_secret(
                CipherSuite::ChaCha20Poly1305Sha256,
                &ap_sec.client_app_secret,
            ));
        }
    }

    fn build_cn_ed25519_cert(cn: &str, ed_pk: &[u8; 32]) -> Vec<u8> {
        fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
            let mut v = vec![tag];
            if body.len() < 128 {
                v.push(body.len() as u8);
            } else {
                v.push(0x82);
                v.extend_from_slice(&(body.len() as u16).to_be_bytes());
            }
            v.extend_from_slice(body);
            v
        }
        let oid_cn = tlv(0x06, &[0x55, 0x04, 0x03]);
        let cn_val = tlv(0x0C, cn.as_bytes());
        let mut atv = oid_cn;
        atv.extend_from_slice(&cn_val);
        let subj = tlv(0x30, &tlv(0x31, &tlv(0x30, &atv)));
        // SPKI for Ed25519 (OID 1.3.101.112 = 2B 65 70)
        let alg_id = tlv(0x30, &tlv(0x06, &[0x2B, 0x65, 0x70]));
        let mut bit_body = vec![0u8];
        bit_body.extend_from_slice(ed_pk);
        let mut spki_body = alg_id;
        spki_body.extend_from_slice(&tlv(0x03, &bit_body));
        let spki = tlv(0x30, &spki_body);
        let mut validity_body = tlv(0x17, b"250101000000Z");
        validity_body.extend_from_slice(&tlv(0x17, b"350101000000Z"));

        let mut tbs = Vec::new();
        tbs.extend_from_slice(&tlv(0x02, &[1])); // serial
        tbs.extend_from_slice(&tlv(0x30, &[])); // sig
        tbs.extend_from_slice(&tlv(0x30, &[])); // issuer
        tbs.extend_from_slice(&tlv(0x30, &validity_body)); // validity
        tbs.extend_from_slice(&subj);
        tbs.extend_from_slice(&spki);
        let mut cert = tlv(0x30, &tbs);
        cert.extend_from_slice(&tlv(0x30, &[]));
        cert.extend_from_slice(&tlv(0x03, &[0]));
        tlv(0x30, &cert)
    }

    impl NetStream for MockServerStream {
        fn write_chunk(&mut self, src: &[u8]) -> Result<usize, TlsError> {
            self.client_buf.extend_from_slice(src);
            if !self.responded_hello && self.client_buf.len() >= 5 {
                let rlen = u16::from_be_bytes([self.client_buf[3], self.client_buf[4]]) as usize;
                if self.client_buf.len() >= 5 + rlen {
                    let ch = self.client_buf[5..5 + rlen].to_vec();
                    self.client_buf.drain(..5 + rlen);
                    self.build_server_flight(&ch);
                    self.responded_hello = true;
                }
            } else if self.responded_hello && !self.responded_app {
                // Consume CCS + Client Finished + Client HTTP request
                while self.client_buf.len() >= 5 {
                    let ctype = self.client_buf[0];
                    let rlen = u16::from_be_bytes([self.client_buf[3], self.client_buf[4]]) as usize;
                    if self.client_buf.len() < 5 + rlen {
                        break;
                    }
                    let hdr: [u8; 5] = self.client_buf[..5].try_into().unwrap();
                    let mut pay = self.client_buf[5..5 + rlen].to_vec();
                    self.client_buf.drain(..5 + rlen);
                    if ctype == CONTENT_CHANGE_CIPHER_SPEC {
                        continue;
                    }
                    if let Some(ref mut chs) = self.c_hs {
                        if let Ok((CONTENT_HANDSHAKE, _)) = chs.decrypt_record(&hdr, &mut pay) {
                            self.c_hs = None;
                            continue;
                        }
                    }
                    if let Some(ref mut cap) = self.c_ap {
                        let (it, plen) = cap.decrypt_record(&hdr, &mut pay).expect("decrypt req");
                        assert_eq!(it, CONTENT_APPLICATION_DATA);
                        assert_eq!(&pay[..plen], b"GET / HTTP/1.1\r\nHost: ps2.test\r\n\r\n");
                        // Send a post-handshake NewSessionTicket first, then HTTP body + CloseNotify
                        self.push_enc_rec(true, CONTENT_HANDSHAKE, &[4, 0, 0, 4, 1, 2, 3, 4]);
                        self.push_enc_rec(true, CONTENT_APPLICATION_DATA, b"HTTP/1.1 200 OK\r\n\r\nHi PS2!");
                        self.push_enc_rec(true, 21, &[1, 0]); // Alert: warning, close_notify
                        self.responded_app = true;
                    }
                }
            }
            Ok(src.len())
        }

        fn read_chunk(&mut self, dst: &mut [u8], _timeout_ms: u32) -> Result<usize, TlsError> {
            // Simulate small ps2ips chunks (<= 29 bytes at a time!)
            let avail = self.to_client.len().saturating_sub(self.read_pos);
            if avail == 0 {
                return Ok(0);
            }
            let take = avail.min(dst.len()).min(29);
            dst[..take].copy_from_slice(&self.to_client[self.read_pos..self.read_pos + take]);
            self.read_pos += take;
            Ok(take)
        }
    }

    let mut bufs = Box::new(TlsBuffers::new());
    let mut rng = TlsRng::from_seed([0x19; 32]);
    let cfg = TlsConfig {
        server_name: "ps2.test",
        alpn: &[b"http/1.1"],
        verify: TlsVerifyMode::RequireHostname,
    };
    let mut tls = TlsStream::connect(MockServerStream::new(), cfg, &mut rng, &mut bufs)
        .expect("full TLS 1.3 handshake must succeed");
    assert_eq!(tls.cipher_suite(), CipherSuite::ChaCha20Poly1305Sha256);
    tls.write_all(b"GET / HTTP/1.1\r\nHost: ps2.test\r\n\r\n")
        .expect("write HTTP request");
    let mut resp = Vec::new();
    let mut chunk = [0u8; 64];
    loop {
        let n = tls.read(&mut chunk, 2000).expect("read response");
        if n == 0 {
            break;
        }
        resp.extend_from_slice(&chunk[..n]);
    }
    assert_eq!(&resp, b"HTTP/1.1 200 OK\r\n\r\nHi PS2!");
}

#[test]
fn ed25519_and_ecdsa_p256_match_rfc8032_and_rfc6979_vectors() {
    use ps2_tls::sig_verify::{ed25519_sign_seed, verify_ecdsa_p256_sha256, verify_ed25519};

    // 1. RFC 8032 §7.1 Test Vector 1 (empty message)
    let seed1 = hex32("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
    let pk1 = hex32("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    let sig1 = hex_bytes(
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
         5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    );
    let (derived_pk1, derived_sig1) = ed25519_sign_seed(&seed1, b"");
    assert_eq!(derived_pk1, pk1);
    assert_eq!(&derived_sig1[..], &sig1[..]);
    assert!(verify_ed25519(&pk1, b"", &sig1));
    assert!(!verify_ed25519(&pk1, b"x", &sig1));
    let mut bad_sig1 = sig1.clone();
    bad_sig1[63] ^= 0x01;
    assert!(!verify_ed25519(&pk1, b"", &bad_sig1));

    // 2. RFC 8032 §7.1 Test Vector 2 (1-byte message 0x72)
    let pk2 = hex32("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
    let sig2 = hex_bytes(
        "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
         085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
    );
    assert!(verify_ed25519(&pk2, &[0x72], &sig2));

    // 3. RFC 8032 §7.1 Test Vector 3 (2-byte message 0xaf82)
    let pk3 = hex32("fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025");
    let sig3 = hex_bytes(
        "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac\
         18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
    );
    assert!(verify_ed25519(&pk3, &[0xAF, 0x82], &sig3));

    // 4. RFC 6979 Appendix A.2.5 ECDSA P-256 / SHA-256 ("sample")
    let p256_pub_vec = hex_bytes(
        "04\
         60FED4BA255A9D31C961EB74C6356D68C049B8923B61FA6CE669622E60F29FB6\
         7903FE1008B8BC99A41AE9E95628BC64F2F1B20C2D7E9F5177A3C294D4462299",
    );
    let mut p256_pub = [0u8; 65];
    p256_pub.copy_from_slice(&p256_pub_vec);
    // DER encoding of r = EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716,
    //                 s = F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8
    let p256_sig = hex_bytes(
        "3046\
         022100EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716\
         022100F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8",
    );
    assert!(verify_ecdsa_p256_sha256(&p256_pub, b"sample", &p256_sig));
    assert!(!verify_ecdsa_p256_sha256(&p256_pub, b"tamper", &p256_sig));
    let mut bad_p256 = p256_sig.clone();
    bad_p256[10] ^= 0x01;
    assert!(!verify_ecdsa_p256_sha256(&p256_pub, b"sample", &bad_p256));
}

#[test]
fn x509_checks_ipv4_san_validity_and_strict_der() {
    use ps2_tls::x509::inspect_leaf_cert;

    fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
        let mut v = vec![tag];
        if body.len() < 128 {
            v.push(body.len() as u8);
        } else {
            v.push(0x82);
            v.extend_from_slice(&(body.len() as u16).to_be_bytes());
        }
        v.extend_from_slice(body);
        v
    }

    let san_oid = der_tlv(0x06, &[0x55, 0x1D, 0x11]);
    let ip_entry = der_tlv(0x87, &[192, 168, 1, 10]); // iPAddress SAN
    let san_octet = der_tlv(0x04, &der_tlv(0x30, &ip_entry));
    let mut ext_body = san_oid;
    ext_body.extend_from_slice(&san_octet);
    let exts = der_tlv(0xA3, &der_tlv(0x30, &der_tlv(0x30, &ext_body)));
    let mut validity_body = der_tlv(0x17, b"240101000000Z");
    validity_body.extend_from_slice(&der_tlv(0x17, b"300101000000Z"));
    let mut tbs = Vec::new();
    tbs.extend_from_slice(&der_tlv(0x02, &[1]));
    tbs.extend_from_slice(&der_tlv(0x30, &[]));
    tbs.extend_from_slice(&der_tlv(0x30, &[]));
    tbs.extend_from_slice(&der_tlv(0x30, &validity_body));
    tbs.extend_from_slice(&der_tlv(0x30, &[]));
    tbs.extend_from_slice(&der_tlv(0x30, &[]));
    tbs.extend_from_slice(&exts);
    let mut cert = der_tlv(0x30, &tbs);
    cert.extend_from_slice(&der_tlv(0x30, &[]));
    cert.extend_from_slice(&der_tlv(0x03, &[0]));
    let der = der_tlv(0x30, &cert);

    let ok = inspect_leaf_cert(&der, "192.168.1.10").expect("valid IP SAN cert");
    assert!(ok.hostname_matched);
    assert!(ok.validity.is_some());
    assert!(!inspect_leaf_cert(&der, "192.168.1.11").unwrap().hostname_matched);

    // Trailing garbage after outer DER SEQUENCE must fail strict DER validation.
    let mut trailing = der.clone();
    trailing.push(0x00);
    assert!(inspect_leaf_cert(&trailing, "192.168.1.10").is_err());
}
