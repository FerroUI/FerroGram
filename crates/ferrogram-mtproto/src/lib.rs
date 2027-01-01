//! `ferrogram-mtproto`: Pure-Rust Telegram MTProto 2.0 protocol, cryptographic engine,
//! Layer 222 schema-driven TL codec, Obfuscated2 framing, and ISO/IEC 18004 QR Code generator.
//!
//! Designed for both native desktop (TCP port 443) and WebAssembly browser
//! (`wss://*.web.telegram.org/apiws`) with zero native OpenSSL or heavy crypto crate bloat.

pub mod build;
pub mod client;
pub mod crypto;
pub mod obfuscated;
pub mod qr;
pub mod tl;

pub use build::{call, tl, Tl};
pub use client::{is_known_prime, DcAuthState, MtProtoClient, MtProtoEvent, MtProtoSession, RpcError};
pub use crypto::{
    base64url_decode, base64url_encode, compute_srp_2fa, hex_decode, hex_encode, random_array,
    random_i64,
};
pub use obfuscated::{dc_endpoint, DcEndpoint, ObfuscatedTransport, TELEGRAM_DCS};
pub use qr::{encode_qr, QrMatrix};
pub use tl::{InputPeer, TlObject, TlReader, TlValue, TlWriter, TELEGRAM_LAYER};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::dh_tmp_aes_key_iv;
    use crate::crypto::{
        aes256_ige_decrypt, aes256_ige_encrypt, calc_new_nonce_hash, compute_auth_key_id,
        decrypt_mtproto2_message, encrypt_mtproto2_message, factorize_pq, pbkdf2_hmac_sha512,
        rsa_pad_encrypt, server_rsa_key_for_fingerprint, sha1, sha256, Aes256, Aes256Ctr, BigUint,
    };
    use crate::tl::{
        encode_client_dh_inner_data, encode_help_get_config, encode_pq_inner_data,
        encode_req_dh_params, encode_req_pq_multi, encode_set_client_dh_params,
    };

    #[test]
    fn nist_aes256_and_sha_vectors_match() {
        // FIPS 197 Appendix C.3 AES-256 test vector
        let key: [u8; 32] = hex_decode(
            "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
        )
        .unwrap()
        .try_into()
        .unwrap();
        let pt: [u8; 16] = hex_decode("00112233445566778899aabbccddeeff")
            .unwrap()
            .try_into()
            .unwrap();
        let expected: [u8; 16] = hex_decode("8ea2b7ca516745bfeafc49904b496089")
            .unwrap()
            .try_into()
            .unwrap();

        let aes = Aes256::new(&key);
        let ct = aes.encrypt_block(&pt);
        assert_eq!(ct, expected, "AES-256 FIPS 197 encrypt mismatch");
        assert_eq!(aes.decrypt_block(&ct), pt, "AES-256 FIPS 197 decrypt mismatch");

        // SHA-1 & SHA-256 "abc" vectors
        assert_eq!(
            hex_encode(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hex_encode(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        // AES-256-IGE roundtrip
        let iv = [0x5au8; 32];
        let mut data = b"FerroGram MTProto 2.0 IGE Test!!".to_vec();
        let orig = data.clone();
        aes256_ige_encrypt(&mut data, &key, &iv);
        assert_ne!(data, orig);
        aes256_ige_decrypt(&mut data, &key, &iv);
        assert_eq!(data, orig);

        // AES-256-CTR roundtrip
        let iv16 = [0x11u8; 16];
        let mut ctr_enc = Aes256Ctr::new(&key, &iv16);
        let mut ctr_dec = Aes256Ctr::new(&key, &iv16);
        let mut msg = b"Obfuscated2 streaming test payload!".to_vec();
        let orig_msg = msg.clone();
        ctr_enc.apply(&mut msg);
        assert_ne!(msg, orig_msg);
        ctr_dec.apply(&mut msg);
        assert_eq!(msg, orig_msg);

        // PBKDF2-HMAC-SHA512 smoke check
        let dk = pbkdf2_hmac_sha512(b"password", b"salt", 2);
        assert_ne!(dk, [0u8; 64]);
    }

    #[test]
    fn pq_factorization_and_mtproto2_golden_dh_vector() {
        // Golden byte-for-byte MTProto 2.0 DH handshake vector from Lonami/grammers
        let step1_random: [u8; 16] = hex_decode("4e44b426241e8b839153122d44585ac6")
            .unwrap()
            .try_into()
            .unwrap();
        let step1_request = hex_decode("f18e7ebe4e44b426241e8b839153122d44585ac6").unwrap();
        assert_eq!(encode_req_pq_multi(&step1_random), step1_request);

        let step1_response = hex_decode(
            "632416054e44b426241e8b839153122d44585ac665ba0b393e1094329eda2c42d62833030819546f942a11278d00000015c4b51c0300000003268d20df9858b2029f4ba16d109296216be86c022bb4c3",
        )
        .unwrap();
        let res_pq = TlReader::new(&step1_response).read_boxed().unwrap();
        let res_pq_obj = res_pq.as_obj().unwrap();
        assert_eq!(res_pq_obj.name, "resPQ");
        let server_nonce = res_pq_obj.int128("server_nonce").unwrap();
        let pq_bytes = res_pq_obj.bytes("pq").unwrap();
        let pq = u64::from_be_bytes(pq_bytes.try_into().unwrap());
        let (p, q) = factorize_pq(pq);
        assert_eq!(p * q, pq);
        assert!(p < q);
        let p_bytes = (p as u32).to_be_bytes();
        let q_bytes = (q as u32).to_be_bytes();

        let fps: Vec<i64> = res_pq_obj
            .vec("server_public_key_fingerprints")
            .iter()
            .filter_map(TlValue::as_long)
            .collect();
        let rsa_key = fps
            .iter()
            .find_map(|&fp| server_rsa_key_for_fingerprint(fp))
            .expect("matched known Telegram RSA public key");

        let step2_random = hex_decode(
            "b9dce68b05ef760fa7edfefeff45aaa8afbac11dc3d333bc3132fd16ab816d63ed93c5bef9d0452add8164a2d5df5804277ee5a06fd4523372707ddbd8106d03766d76fb8bec672bdcddcd225f7766b83663b32a0fda1055175c5582edd10430937666be4fd15510ba5f19aa645973b6e4e9270efac25b58741635fe84dd0af07a4686f750bf34de1073f1e7fa24e9b01a76e537504bd52b8195e5b78c9af2baa982454e1a99eeae0f35944089ad12726d2433a2c18c9698a725364f9c4e939ce4f1aee3891e58b85de90c88cc2eaef5db1841a594c0edc13cb4b7480a7e564fe892f82282d03ed07eb5ceac6644247bb137241166fe194756dfcffd68c6c345",
        )
        .unwrap();
        let new_nonce: [u8; 32] = step2_random[0..32].try_into().unwrap();
        let rsa_rand: [u8; 224] = step2_random[32..256].try_into().unwrap();
        let pq_inner = encode_pq_inner_data(
            pq_bytes,
            &p_bytes,
            &q_bytes,
            &step1_random,
            &server_nonce,
            &new_nonce,
        );
        let enc_data = rsa_pad_encrypt(&pq_inner, &rsa_key, &rsa_rand);
        let step2_req = encode_req_dh_params(
            &step1_random,
            &server_nonce,
            &p_bytes,
            &q_bytes,
            rsa_key.fingerprint,
            &enc_data,
        );
        let expected_step2_req = hex_decode(
            "bee412d74e44b426241e8b839153122d44585ac665ba0b393e1094329eda2c42d62833030444b2e50d000000045e63ac8100000003268d20df9858b2fe0001007ec37ca8a84aa1b26d21bc8ac28b261ffa57b44e29f0d6722261e9b436059cc80ae9768a3ae4fbefe46cfbb76b88a1f80a1ebd95ae5d17bf655ed1015755e04c483a01cf4094a0830864054a71a0ac8a5ec34d6b24a69bf66c9654b32a8c65b0302718351b28f72a9a49610d5259b6edb6da37acc5fedc47d1a09c58df2c7eccbfaf54dfe123ebc253d9069f74e8be128051e5d280b3c9a5e8d3c6da344cb7374a6d410d4e088cc0eda3d8b1108ba4f4a85d79fbd2758000723780bc5459f59fd1cea1b511b77cc1411781d3feb57b14a97726cf3d2146cf43e648a69ff9cb5d48a31f543bd5bc3a023cf382d86d36bbfbbcb5e4a136acee25fd8e3e597e714d",
        )
        .unwrap();
        assert_eq!(step2_req, expected_step2_req, "Step 2 RSA-PAD exact vector!");

        let step2_response = hex_decode(
            "5c07e8d04e44b426241e8b839153122d44585ac665ba0b393e1094329eda2c42d6283303fe500200fd064e91012ade621b26a48ac7dc8b2c8670ed67092a00fe8c936483e4b02822c3cc655aaffe00542e311df5abdaa645b1da85ca50a6c7b0e7cc7cb2b23d42c84e288bb3b5cfe313e1ebafe19833916df4d1f58dba62e0ac49cac17a31b8b0d57d43eefda546d67e80e311c4b213adec9635c73f75a18ffb26fb71391523bd5ddfcc8be51b36d6b2552394c511ec935d53811a981baca62a2b58cbfe96f1b35e118e5e17456994aea931839925c4578f281f3f129d28026ec80224617a9ca8c615a12fba9c53e774476567f07b01a59d2e6635e39c16dc0a54679f3b54b0482f1cbeac821147d93d7365f4e23fb5794eb5fd4ffdc6456638ea32f641f49ee705e7b0da71cb75753e2f4f80d5af07edb017948f332e34a9c5886b0c86281e0e7228d5a652a9faaf819f7686c099186169aaa377c136fac57b69b7f7b383aaece652f8dcb14e0dfb23e2a65330307a74c31c508cc504450fa208eee14d8bbead1c1f90ccfc183ae1d3345c62424ea3477776204e8fe69efbb6a27b168913d3babaca30aa1c9589d6655b2ad4cd59f67e9b3957ab3270d70afab9bd488a6c5f39ca739ca8947def00cdb8812152731710f5108235775a019d3b4986d6b720b05167b4ee731a10a29fc1e03c42e99d8ff5cf64f45070c2f5ce485ea5fddc281728b6e4d0dea561c9097e3f8a54b055b0c069a9f8207520f6429eb5225c985e3379f2cf6754f56d414fcd00d502e69223b911b915978e0890a9ef128715b828bf3fda3fee6c7b9b2621d971a6f7820f89f4c4c2ab29dec00007c3ec6cead64f7f5802d5e6a4a16a185cfbfced5351fa68380e",
        )
        .unwrap();
        let s2 = TlReader::new(&step2_response).read_boxed().unwrap();
        let enc_ans = s2.as_obj().unwrap().bytes("encrypted_answer").unwrap();
        let (tmp_key, tmp_iv) = dh_tmp_aes_key_iv(&new_nonce, &server_nonce);
        let mut dec_ans = enc_ans.to_vec();
        aes256_ige_decrypt(&mut dec_ans, &tmp_key, &tmp_iv);
        let mut inner_r = TlReader::new(&dec_ans[20..]);
        let dh_inner = inner_r.read_boxed().unwrap();
        let dh_obj = dh_inner.as_obj().unwrap();
        assert_eq!(dh_obj.name, "server_DH_inner_data");

        let g = dh_obj.int("g").unwrap();
        crate::client::check_dh_parameters(
            g,
            dh_obj.bytes("dh_prime").unwrap(),
            dh_obj.bytes("g_a").unwrap(),
        )
        .unwrap();
        let big_p = BigUint::from_bytes_be(dh_obj.bytes("dh_prime").unwrap());
        let big_ga = BigUint::from_bytes_be(dh_obj.bytes("g_a").unwrap());

        let step3_random = hex_decode(
            "8fc3605a4604cbb5461fdeff439c761150083cdd502550558e92c730d46c9caf0b1b2d64d2c264942c50d98694fff604fdd2bd87f2cafb719bc55e65a1f60b08809660a650721c40d56fc9c792df1d463aad1718c6924b7bdffbe395f14633d33fc38ce47c18a1561b83a5c66d29f9e292637127471c3baab0028ae42796b689e53a7f9ab5f0ee6d3fb658d847c1abca509fc4ed0d45edbb1c946488910d8d78fa0767255b57a7c3898da8d26625bde40c5a0e80b581408ecd95a17d396dc7574a8ed3cbc4c085197ffaad29c18e577eb292aa8b98caa92efd6f9536049b5a7defc861e270eca90c55b9585405cb96f3e6ea754850b09e7a59ba5fd92d357982915d39752aaa2ec16b6cbde6a6c33971",
        )
        .unwrap();
        let big_b = BigUint::from_bytes_be(&step3_random[..256]);
        let g_b = BigUint::from_u64(g as u64)
            .modpow(&big_b, &big_p)
            .to_bytes_be();
        let auth_key: [u8; 256] = big_ga
            .modpow(&big_b, &big_p)
            .to_bytes_be_padded(256)
            .try_into()
            .unwrap();
        let expected_auth_key = hex_decode(
            "7582e48ad36cd6eef7944ac9bd7027de9ee3202543b68850ac01e1221350f7174e6c3771c9d86b3075f777539c23d053e9da9a1510d49e8fa0ad76a016ce28bfe3543dde69959bc682dab762b95a36629a8438e65baa53cc79b551c23d555c7675a36f4ece90882ece497d28a903409b780a8a80516cb0f8534fee3a67530beb2b1929626e07c2a052c4870b18b0a626606ca05cb13668a65aee3fa32cbebf1b3a56532138cb22c017cac44a292021902eea9b9f906c6be19c9203c7bb3ebc5f1b2044d0a90cb008f7248c3ae4449e0895b6090abb04c24131c2948bd27d879ecb934e50a46671f987653385ab388e4fa1ddd4c95743111e08bf11fef1f8f739",
        )
        .unwrap();
        assert_eq!(auth_key.as_slice(), expected_auth_key.as_slice());

        // Verify dh_gen_ok new_nonce_hash1
        let step3_response = hex_decode(
            "34f7cb3b4e44b426241e8b839153122d44585ac665ba0b393e1094329eda2c42d628330313b781a0de4ab6bc7ab414cbe13f9f86",
        )
        .unwrap();
        let s3 = TlReader::new(&step3_response).read_boxed().unwrap();
        assert_eq!(s3.as_obj().unwrap().name, "dh_gen_ok");
        assert_eq!(
            s3.as_obj().unwrap().int128("new_nonce_hash1").unwrap(),
            calc_new_nonce_hash(&auth_key, &new_nonce, 1)
        );
        let _ = encode_set_client_dh_params(
            &step1_random,
            &server_nonce,
            &encode_client_dh_inner_data(&step1_random, &server_nonce, 0, &g_b),
        );
        assert_ne!(compute_auth_key_id(&auth_key), 0);

        // Encrypt & verify client->server format (check non-empty & valid auth_key_id)
        let inner = vec![0x42u8; 40];
        let enc = encrypt_mtproto2_message(&auth_key, &inner);
        assert!(enc.len() >= 24 + 48);
        assert!(decrypt_mtproto2_message(&auth_key, &enc).is_err()); // x=0 != x=8
    }

    #[test]
    fn qr_code_generates_valid_telegram_login_matrix() {
        let token = base64url_encode(&[0xab; 32]);
        let url = format!("tg://login?token={token}");
        let qr = encode_qr(url.as_bytes()).expect("encode Telegram login QR");
        assert_eq!(qr.version, 5);
        assert_eq!(qr.size, 37);
        // Check top-left finder pattern outer dark border & center 3x3 dark square
        assert!(qr.get(0, 0));
        assert!(qr.get(6, 0));
        assert!(qr.get(0, 6));
        assert!(!qr.get(1, 1));
        assert!(qr.get(3, 3));
        assert!(!qr.get(7, 7));
    }

    /// Live integration test against real Telegram Production DC2 (`149.154.167.51:443`).
    /// Run explicitly via `cargo test -p ferrogram-mtproto live_telegram_dc2_handshake -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_telegram_dc2_handshake() {
        use std::io::{Read, Write};
        use std::net::TcpStream;
        use std::time::Duration;

        let mut stream =
            TcpStream::connect("149.154.167.51:443").expect("connect to live Telegram DC2");
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        stream.set_write_timeout(Some(Duration::from_secs(10))).unwrap();

        let api_id: i32 = std::env::var("FERROGRAM_API_ID")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut client = MtProtoClient::new(2, api_id, "FerroGram", "Linux", "0.1.0", None);
        for frame in client.drain_outbound() {
            stream.write_all(&frame).unwrap();
        }
        stream.flush().unwrap();

        let mut buf = [0u8; 8192];
        let mut ready = false;
        let mut got_encrypted_rpc_reply = false;

        for _ in 0..20 {
            let n = stream.read(&mut buf).expect("read from Telegram DC2");
            assert!(n > 0, "Telegram DC2 closed connection early");
            let events = client.on_transport_bytes(&buf[..n]);
            for ev in events {
                match ev {
                    MtProtoEvent::Ready {
                        dc_id, server_salt, ..
                    } => {
                        println!("LIVE MTPROTO 2.0 READY ON DC{dc_id}! salt={server_salt}");
                        ready = true;
                        client.invoke_rpc(encode_help_get_config()).unwrap();
                    }
                    MtProtoEvent::RpcResult { req_id, result } => {
                        match &result {
                            Ok(TlValue::Object(obj)) => {
                                println!(
                                    "LIVE RPC RESULT req={req_id}: {} (dc={:?}, dcs={})",
                                    obj.name,
                                    obj.int("this_dc"),
                                    obj.vec("dc_options").len()
                                );
                                got_encrypted_rpc_reply = true;
                            }
                            Err(err) if api_id == 0 && err.message == "CONNECTION_NOT_INITED" => {
                                println!(
                                    "LIVE ENCRYPTED MTPROTO 2.0 REPLY req={req_id}: {} (expected without FERROGRAM_API_ID)",
                                    err.message
                                );
                                got_encrypted_rpc_reply = true;
                            }
                            other => panic!("Unexpected live RPC reply: {other:?}"),
                        }
                    }
                    MtProtoEvent::Error(e) => panic!("Live MTProto error: {e}"),
                    MtProtoEvent::Update(_) | MtProtoEvent::SessionCreated => {}
                }
            }
            for frame in client.drain_outbound() {
                stream.write_all(&frame).unwrap();
            }
            stream.flush().unwrap();
            if got_encrypted_rpc_reply {
                break;
            }
        }
        assert!(ready, "expected live MTProto 2.0 DH Ready");
        assert!(
            got_encrypted_rpc_reply,
            "expected decrypted MTProto 2.0 RPC response from Telegram DC2"
        );
    }
}
