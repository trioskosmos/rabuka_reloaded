use std::path::{Path, PathBuf};

/// Minimal std-only SHA-256 (FIPS 180-4) for verifying generation-manifest
/// digests without adding a build-dependency. Returns the full 64-char hex
/// digest; callers truncate to the 16-hex-char form the Python generators
/// store (`hashlib.sha256(...).hexdigest()[:16]`, cards/build_lib.py:128).
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bitlen = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// Regenerate the `tests/test_modules` module tree into `OUT_DIR` from the
/// actual directory listing, so test files can be added/renamed/moved without
/// hand-editing declarations — and without build.rs writing ~132 tracked
/// files into the source tree (P6). `run_all.rs` pulls the generated root in
/// via `#[path = concat!(env!("OUT_DIR"), "/test_modules/mod.rs")]`; every
/// generated declaration carries an explicit `#[path]` (leaves point at the
/// real source files, subdirs at their generated mirror `mod.rs`), because a
/// bare `pub mod foo;` under OUT_DIR would resolve into OUT_DIR, not the
/// source tree.
///
/// EXCLUDED_MODULES are present on disk but deliberately not compiled (broken
/// or dormant experiments); the generator skips them instead of registering
/// them.
const EXCLUDED_MODULES: &[&str] = &["pvp_room_test"];

fn path_attr(p: &Path) -> String {
    // Forward slashes: rustc accepts them on Windows, and a literal
    // backslash would need doubling inside the attribute string.
    p.display().to_string().replace('\\', "/")
}

fn generate_test_module_declarations(src_root: &Path, mirror_root: &Path, skip_top: &[&str]) {
    fn visit(src_dir: &Path, mirror_dir: &Path, is_root: bool, skip_top: &[&str]) -> Option<String> {
        // A read_dir failure is not "empty directory": it hides every test
        // under it from the suite. Surface it and treat this subtree as
        // absent for the parent's module list (same as before), but loudly.
        let entries = match std::fs::read_dir(src_dir) {
            Ok(e) => e,
            Err(e) => {
                println!(
                    "cargo:warning=build.rs cannot list test dir {}: {e}",
                    src_dir.display()
                );
                return None;
            }
        };
        // (name, is_dir)
        let mut mods: Vec<(String, bool)> = Vec::new();
        let mut has_rs = false;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            if path.is_dir() {
                // X11 category roots: top-level categories extracted to
                // their own test crates are skipped here (their own
                // mirror tree is generated separately in main()).
                if is_root && skip_top.contains(&name.as_str()) {
                    continue;
                }
                if visit(&path, &mirror_dir.join(&name), false, skip_top).is_some() {
                    mods.push((name, true));
                }
            } else if name.ends_with(".rs") && name != "mod.rs" {
                let stem = name.trim_end_matches(".rs").to_string();
                if EXCLUDED_MODULES.iter().any(|x| *x == stem) {
                    continue;
                }
                has_rs = true;
                mods.push((stem, false));
            }
        }
        if !has_rs && mods.is_empty() {
            return None;
        }
        mods.sort();
        mods.dedup();
        let mut out = String::from(
            "// Auto-generated by build.rs into OUT_DIR — DO NOT EDIT.\n// Regenerated from the directory listing at compile time.\n",
        );
        for (m, is_dir) in &mods {
            // The bytecode oracle modules only compile with their feature on;
            // preserve the cfg gate the generator cannot infer.
            let cfg_attr = if m.contains("bytecode_deep_compare_test")
                || m.contains("bytecode_validation_test")
            {
                "#[cfg(feature = \"bytecode_abilities\")]\n"
            } else {
                ""
            };
            let target = if *is_dir {
                mirror_dir.join(m).join("mod.rs")
            } else {
                src_dir.join(format!("{m}.rs"))
            };
            out.push_str(&format!(
                "{cfg_attr}#[path = \"{}\"]\npub mod {m};\n",
                path_attr(&target)
            ));
        }
        // Write only when content differs (unchanged trees keep mtimes, so
        // downstream rustc does not needlessly rebuild the test crate).
        if let Err(e) = std::fs::create_dir_all(mirror_dir) {
            println!(
                "cargo:warning=build.rs cannot create mirror dir {}: {e}",
                mirror_dir.display()
            );
            return None;
        }
        let mod_rs = mirror_dir.join("mod.rs");
        let needs_write = match std::fs::read_to_string(&mod_rs) {
            Ok(existing) => existing != out,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(e) => {
                println!(
                    "cargo:warning=build.rs cannot read {}: {e}; test-module regeneration skipped for this directory",
                    mod_rs.display()
                );
                return None;
            }
        };
        if needs_write {
            if let Err(e) = std::fs::write(&mod_rs, &out) {
                // Loud: a failed write silently keeps stale module
                // declarations, which hides new/renamed tests from the suite.
                println!(
                    "cargo:warning=build.rs failed to write {}: {e}",
                    mod_rs.display()
                );
                return None;
            }
        }
        Some(out)
    }

    // run_all.rs pulls in the generated root once via #[path]; the mirror
    // tree under OUT_DIR/test_modules reproduces the source hierarchy.
    visit(src_root, mirror_root, true, skip_top);
}

fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();

    // Expose `alloc_tracker` to the TEST crate as well as the library.
    //
    // `#[cfg(feature = "alloc_tracker")]` inside `src/` resolves against the
    // library's own features, but a `tests/*.rs` integration test is its own
    // crate and has no such feature — so a test that wants to read
    // `alloc_counter` needs a build-script cfg instead. build.rs sees every
    // enabled feature in CARGO_FEATURE_*.
    //
    // `check-cfg` is declared because `engine_alloc_tracker` is not a Cargo
    // feature and would otherwise trip the unexpected-cfg lint.
    println!("cargo:rustc-check-cfg=cfg(engine_alloc_tracker)");
    if std::env::var_os("CARGO_FEATURE_ALLOC_TRACKER").is_some() {
        println!("cargo:rustc-cfg=engine_alloc_tracker");
    }
    let cards_json = Path::new(&manifest_dir).join("../cards/cards.json");
    let abilities_json = Path::new(&manifest_dir).join("../cards/abilities.json");
    let abilities_gen = Path::new(&manifest_dir).join("src/ability/abilities_gen.rs");

    println!("cargo:rerun-if-changed={}", cards_json.display());
    println!("cargo:rerun-if-changed={}", abilities_json.display());
    println!("cargo:rerun-if-changed={}", abilities_gen.display());
    let build_bin_z = Path::new(&manifest_dir).join("../cards/build/abilities.bin.z");
    println!("cargo:rerun-if-changed={}", build_bin_z.display());
    let manifest_path = Path::new(&manifest_dir).join("../cards/build/generation_manifest.json");
    println!("cargo:rerun-if-changed={}", manifest_path.display());

    // The whole test suite is one file (tests/run_all.rs). Cargo tracks it as
    // the integration target's own source, but the tests also read cards/
    // fixtures and write baseline files, so name the suite explicitly to keep
    // an edit to it from being swallowed by an unrelated clean.
    println!("cargo:rerun-if-changed=tests/run_all.rs");
    println!("cargo:rerun-if-changed=tests/data");

    // Binary blobs embedded via include_bytes! in the *_gen.rs modules.
    // include_bytes! itself does track these files for change detection, but
    // declaring them here makes the data -> rebuild contract explicit and
    // covers the case where a generator rewrites a gen file with identical
    // bytes but different bin content ordering.
    println!(
        "cargo:rerun-if-changed={}",
        Path::new(&manifest_dir).join("../cards/build/cards.bin").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        Path::new(&manifest_dir)
            .join("../cards/build/abilities_strings.bin")
            .display()
    );
    // Per-deck card indices replace the old `baked/decks/` blob directory
    // (598 MB, removed). Every deck now resolves into this one shared table.
    println!(
        "cargo:rerun-if-changed={}",
        Path::new(&manifest_dir)
            .join("baked/deck_indices.bin")
            .display()
    );

    // C3: digest mismatches are hard errors (below) — a stale blob paired
    // with fresh code fails far from cause. Mtime-only staleness stays a
    // warning: mtimes lie after a fresh checkout (see the digest note).
    // The old `cargo:warning` hid the problem until a gameplay test tripped.
    // Known-answer vector (FIPS 180-4): every build self-checks the SHA-256
    // implementation this guard depends on; a wrong digest fails loudly here
    // instead of silently flip-flopping the freshness verdicts below.
    debug_assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let mut stale = false;
    if let (Ok(cards_meta), Ok(abilities_meta)) = (std::fs::metadata(&cards_json), std::fs::metadata(&abilities_json)) {
        if let (Ok(cards_time), Ok(abilities_time)) = (cards_meta.modified(), abilities_meta.modified()) {
            if abilities_time < cards_time {
                println!("cargo:warning=abilities.json is older than cards.json – run `python cards/ability_extraction/extract_card_abilities.py` from cards/ to regenerate");
                stale = true;
            }
        }
    }
    // Input-digest witness: the manifest records the SHA-256 of the
    // abilities.json compile_abilities.py last consumed. When it matches
    // the current file, the generated outputs beside it (abilities_gen.rs,
    // abilities.bin.z) are products of that same run — their mtimes may
    // legitimately be older (write-if-changed regeneration preserves them
    // on byte-identical output, and fresh checkouts scramble mtimes), so
    // the mtime warnings below are gated on digest mismatch, mirroring
    // the manifest check further down.
    let manifest_path = Path::new(&manifest_dir).join("../cards/build/generation_manifest.json");
    let input_hash = std::fs::read(&abilities_json)
        .ok()
        .map(|b| sha256_hex(&b)[..16].to_string());
    let input_digest_ok = match &input_hash {
        Some(h) => std::fs::read_to_string(&manifest_path)
            .map(|t| t.contains(&format!("\"sha256\": \"{h}\"")))
            .unwrap_or(false),
        None => false,
    };
    if let (Ok(abilities_meta), Ok(gen_meta)) = (std::fs::metadata(&abilities_json), std::fs::metadata(&abilities_gen)) {
        if let (Ok(abilities_time), Ok(gen_time)) = (abilities_meta.modified(), gen_meta.modified()) {
            if gen_time < abilities_time && !input_digest_ok {
                println!("cargo:warning=abilities_gen.rs is older than abilities.json – run `python cards/compile_abilities.py`");
                stale = true;
            }
        }
    }
    // Also check generation_manifest.json freshness — its input.sha256 is a
    // 16-hex-char truncation of the abilities.json SHA-256 (cards/build_lib.py
    // write_generation_manifest), verified by digest here.
    let mut digest_stale = false;
    if let Ok(_manifest_text) = std::fs::read_to_string(&manifest_path) {
        // Digest check first: mtime lies after a fresh checkout (git sets
        // checkout time on every file), but content hashes do not.
        let digest_ok = input_digest_ok;
        if !digest_ok && input_hash.is_some() {
            let input_hash_disp = input_hash.as_deref().unwrap_or("?");
            println!("cargo:warning=generation_manifest.json input hash does not match abilities.json ({input_hash_disp}) – re-run `python cards/compile_abilities.py` from cards/");
            stale = true;
            digest_stale = true;
        }
        if let (Ok(abilities_meta), Ok(manifest_meta)) = (std::fs::metadata(&abilities_json), std::fs::metadata(&manifest_path)) {
            if let (Ok(abilities_time), Ok(manifest_time)) = (abilities_meta.modified(), manifest_meta.modified()) {
                if manifest_time < abilities_time && !digest_ok {
                    println!("cargo:warning=generation_manifest.json is older than abilities.json – re-run `python cards/compile_abilities.py` or `python ability_extraction/extract_card_abilities.py`");
                    stale = true;
                }
            }
        }
    }
    // Also check compressed bytecode staleness vs abilities.json — the
    // manifest's output.sha256 is a headerless-payload digest (compile_abilities.py:610),
    // so a whole-file comparison here would be wrong. The input-digest
    // witness above stands in for it: when the manifest hash matches the
    // current abilities.json, the blob beside it came from that same run
    // regardless of mtimes.
    let build_bin_z = Path::new(&manifest_dir).join("../cards/build/abilities.bin.z");
    if let (Ok(abilities_meta), Ok(bin_meta)) = (std::fs::metadata(&abilities_json), std::fs::metadata(&build_bin_z)) {
        if let (Ok(abilities_time), Ok(bin_time)) = (abilities_meta.modified(), bin_meta.modified()) {
            if bin_time < abilities_time && !input_digest_ok {
                println!("cargo:warning=abilities.bin.z is older than abilities.json – run `python cards/compile_abilities.py` to regenerate bytecode blob (C3 magic+version pending)");
                stale = true;
            }
        }
    }
    // Digest mismatch is a hard error everywhere (P7): unlike mtimes —
    // which lie after a fresh checkout — the manifest SHA-256 either
    // matches the abilities.json bytes or the generated blob is stale,
    // and building on stale card data tests the wrong game. Mtime-only
    // staleness remains a warning (CI deny-warnings gates it).
    if digest_stale {
        panic!(
            "generation_manifest.json input hash does not match abilities.json - \
             re-run `python cards/compile_abilities.py` from cards/"
        );
    }
    let _ = stale;

    // Report current bytecode size (the authoritative metric, not abilities.json)
    // Prefer the compressed size (what actually ships on host) if available
    let build_bin_z = Path::new(&manifest_dir).join("../cards/build/abilities.bin.z");
    let build_bin = Path::new(&manifest_dir).join("../cards/build/abilities.bin");
    if let Ok(meta) = std::fs::metadata(&build_bin_z) {
        println!("cargo:warning=bytecode size: {} bytes (compressed, from {})", meta.len(), build_bin_z.display());
        if let Ok(meta2) = std::fs::metadata(&build_bin) {
            println!("cargo:warning=bytecode uncompressed: {} bytes", meta2.len());
        }
    } else if let Ok(meta) = std::fs::metadata(&build_bin) {
        println!("cargo:warning=bytecode size: {} bytes (from {})", meta.len(), build_bin.display());
    } else if let Ok(src) = std::fs::read_to_string(&abilities_gen) {
        // Fallback: count 0x.. entries in BYTECODE array when the bin was cleaned
        let count = src.matches("0x").count();
        // Each 0x.. is one byte in the hex dump; rough estimate
        println!("cargo:warning=bytecode size: ~{} bytes (estimated from abilities_gen.rs)", count);
    }
let test_modules = PathBuf::from(&manifest_dir).join("tests/test_modules");
    if test_modules.is_dir() {
        let tests_dir = PathBuf::from(&manifest_dir).join("tests");
        println!(
            "cargo:rerun-if-changed={}",
            tests_dir.join("test_modules").display()
        );
        let out_dir = std::env::var("OUT_DIR").unwrap_or_default();
        let mirror_root = PathBuf::from(&out_dir).join("test_modules");
        // X11 category roots: categories listed here live in their own
        // test crates (tests/<cat>_tests.rs, helpers via #[path]) with
        // a separate mirror tree; run_all's tree skips them.
        const EXTRACTED_CATEGORIES: &[&str] = &[
            "integration",
            "effects",
            "rules",
            "jidou",
            "characterization",
            "abilities",
            "perf",
        ];
        generate_test_module_declarations(&test_modules, &mirror_root, EXTRACTED_CATEGORIES);
        for cat in EXTRACTED_CATEGORIES {
            let cat_src = test_modules.join(cat);
            if cat_src.is_dir() {
                let cat_mirror = PathBuf::from(&out_dir).join(format!("test_modules_{cat}"));
                generate_test_module_declarations(&cat_src, &cat_mirror, &[]);
            }
        }
        // Shared support mirror: extracted category crates that import
        // `crate::test_modules::support::…` (effects today) include it
        // beside their own tree so paths match the run_all layout.
        let support_src = test_modules.join("support");
        if support_src.is_dir() {
            let support_mirror = PathBuf::from(&out_dir).join("test_modules_support");
            generate_test_module_declarations(&support_src, &support_mirror, &[]);
        }
    }

}
