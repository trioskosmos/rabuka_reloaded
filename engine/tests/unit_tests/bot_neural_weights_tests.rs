//! Policy weight persistence: a checkpoint this project writes must load back.
//!
//! This exists because it did not. `PolicyNet::new()` allocated an EMPTY
//! residual block while schema v6 writes and reads one unconditionally, so
//! every `save_weights` file was 65,792 f32 shorter than `load_weights`
//! expected. Nothing caught it because nothing loaded a file it had just
//! saved: the loader walked on into the following arrays at the wrong offsets
//! and only panicked at the very last field, which reads like a one-value
//! truncation rather than a missing layer.

use rabuka_engine::bot::encoding::ACTION_ENC_DIM;
use rabuka_engine::bot::neural::PolicyNet;

fn temp_path(tag: &str) -> String {
    let p = std::env::temp_dir().join(format!(
        "rabuka_policy_{tag}_{}.bin",
        std::process::id()
    ));
    p.to_str().expect("temp path").to_string()
}

/// The whole point: what one process saves, the next one loads.
#[test]
fn a_saved_policy_loads_back_exactly() {
    let mut net = PolicyNet::new();
    net.init_random(0xC0FFEE);
    let path = temp_path("roundtrip");
    net.save_weights(&path).expect("save weights");

    let mut back = PolicyNet::new();
    back.load_weights(&path).expect("load weights");
    std::fs::remove_file(&path).ok();

    assert_eq!(net.card_embed, back.card_embed, "card embeddings");
    assert_eq!(net.zone_embed, back.zone_embed, "zone embeddings");
    assert_eq!(
        net.action_type_embed, back.action_type_embed,
        "action-type embeddings"
    );
    assert_eq!(net.w1_state, back.w1_state, "trunk");
    assert_eq!(net.b1, back.b1, "trunk bias");
    assert_eq!(net.w2_state, back.w2_state, "residual block");
    assert_eq!(net.b2, back.b2, "residual bias");
    assert_eq!(net.w1_action, back.w1_action, "action projection");
    assert_eq!(net.w_policy, back.w_policy, "policy head");
    assert_eq!(net.b_policy, back.b_policy, "policy bias");
    assert_eq!(net.w_value, back.w_value, "value head");
    assert_eq!(net.b_value, back.b_value, "value bias");
    // Schema v7: the pointer head must round-trip too, or a trained query would
    // be silently dropped on reload and the net would score actions as if the
    // card were irrelevant.
    assert_eq!(net.card_key, back.card_key, "pointer card keys");
    assert_eq!(net.q_proj, back.q_proj, "pointer query projection");
    assert_eq!(net.u_type, back.u_type, "pointer action-type bias");
    assert_eq!(net.v_zone, back.v_zone, "pointer zone bias");
    assert_eq!(net.v_pos, back.v_pos, "pointer position bias");
    assert_eq!(net.w2_out, back.w2_out, "resblock 1 out");
    assert_eq!(net.b2_out, back.b2_out, "resblock 1 out bias");
    assert_eq!(net.w3_state, back.w3_state, "resblock 2");
    assert_eq!(net.b3, back.b3, "resblock 2 bias");
    assert_eq!(net.w3_out, back.w3_out, "resblock 2 out");
    assert_eq!(net.b3_out, back.b3_out, "resblock 2 out bias");
    assert_eq!(net.ln1_w, back.ln1_w, "ln1_w");
    assert_eq!(net.ln1_b, back.ln1_b, "ln1_b");
    assert_eq!(net.ln2_w, back.ln2_w, "ln2_w");
    assert_eq!(net.ln2_b, back.ln2_b, "ln2_b");
    assert_eq!(net.ln3_w, back.ln3_w, "ln3_w");
    assert_eq!(net.ln3_b, back.ln3_b, "ln3_b");
    assert_eq!(net.card_attrs, back.card_attrs, "schema v10 card attrs");
}

/// The pointer term must be SMALL but ALIVE on a fresh net.
///
/// Zero-initialising the query made the term exactly 0 - and dead: the first
/// update moved `q_proj` to ~8e-7, which made `card_key`'s update (~1e-13)
/// invisible in f32, and 0 of 153,600 keys changed over two training
/// iterations. The term therefore has to start at a small non-zero scale: big
/// enough to learn, small enough to leave the policy alone.
#[test]
fn a_fresh_pointer_head_is_small_but_alive() {
    let mut net = PolicyNet::new();
    net.init_random(0xC0FFEE);
    let h = vec![0.5f32; 512];
    let q = net.pointer_query(&h);
    assert!(
        q.iter().any(|v| *v != 0.0),
        "a fresh net's pointer query must be non-zero or the head can never learn"
    );
    let mag = q.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(
        mag < 1.0,
        "the pointer term must start small enough to leave the policy intact, got {mag}"
    );
    assert!(
        net.card_key.iter().any(|v| *v != 0.0),
        "card keys must be seeded, or the bilinear term can never leave zero"
    );
}

/// Schema v8 changed the trunk shape (HIDDEN 256->512, state_dim 2248->2398),
/// so old-era checkpoints are now REFUSED, not loaded one-version-back: a v7
/// file read at v8 strides would overrun the buffer long before the pointer
/// head, and the graceful fallback was only ever safe when dims were
/// unchanged. The fresh lineage starts at policy seed, not at a conversion.
#[test]
fn a_pre_v8_checkpoint_is_refused_cleanly() {
    let mut net = PolicyNet::new();
    net.init_random(0xC0FFEE);
    // Emulate the v7 layout byte-for-byte (schema f32 7.0 + the v7-era arrays;
    // the v7 dims are smaller than v8's, which is exactly the trap).
    let mut buf: Vec<u8> = Vec::new();
    let mut push = |v: f32| buf.extend_from_slice(&v.to_le_bytes());
    push(7.0);
    for v in &net.card_embed {
        push(*v);
    }
    for v in &net.zone_embed {
        push(*v);
    }
    for v in &net.action_type_embed {
        push(*v);
    }
    // v7-era trunk: HIDDEN=256 x state_dim=2248 = 574,720 f32.
    for _ in 0..256 * 2248 {
        push(0.0);
    }
    for _ in 0..256 {
        push(0.0); // b1
    }
    for _ in 0..256 * 256 {
        push(0.0); // w2_state
    }
    for _ in 0..256 {
        push(0.0); // b2
    }
    for _ in 0..256 * ACTION_ENC_DIM {
        push(0.0); // w1_action
    }
    for _ in 0..256 {
        push(0.0); // w_policy
    }
    push(0.0); // b_policy
    for _ in 0..256 {
        push(0.0); // w_value
    }
    push(0.0); // b_value
    for _ in 0..2400 * 64 {
        push(0.0); // card_key
    }
    for _ in 0..256 * 64 {
        push(0.0); // q_proj
    }
    for _ in 0..25 {
        push(0.0); // u_type
    }
    for _ in 0..15 {
        push(0.0); // v_zone
    }
    for _ in 0..4 {
        push(0.0); // v_pos
    }
    let path = temp_path("v7refused");
    std::fs::write(&path, &buf).expect("write v7 file");

    let err = net.load_weights(&path).expect_err(
        "a v7 file must be refused by a schema-v8 build, not read at wrong strides",
    );
    std::fs::remove_file(&path).ok();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

/// The residual block is part of the v6 schema, so a fresh net must carry it.
/// When it did not, the saved file was short by exactly the block's size and
/// the loader read every later array at the wrong offset.
#[test]
fn a_fresh_policy_carries_the_residual_block_the_schema_requires() {
    let net = PolicyNet::new();
    assert!(
        !net.w2_state.is_empty() && !net.b2.is_empty(),
        "schema v6 writes w2_state/b2 unconditionally; a net without them saves \
         a file that cannot be loaded (w2={}, b2={})",
        net.w2_state.len(),
        net.b2.len()
    );
    assert_eq!(
        net.w2_state.len(),
        net.b2.len() * net.b2.len(),
        "w2_state must be a square [HIDDEN, HIDDEN] block"
    );
}
