# ============================================================
# Stage 1: Build the Rust engine
# ============================================================
FROM rust:slim-bookworm AS rust-builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    libssl-dev \
    python3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Copy entire repo
COPY . .

WORKDIR /build/engine

# Generate cards_gen.rs and abilities build artifacts (from engine dir, using ../cards)
RUN python3 ../cards/compile_cards.py && python3 ../cards/compile_abilities.py

# Generate per-deck card blobs (required by include_bytes! in decks_cards_gen.rs)
RUN python3 ../tools/bake_deck_cards.py

# Build the actual binary
RUN cargo build --release --features server --bin rabuka_engine

# ============================================================
# Stage 2: Minimal runtime image
# ============================================================
FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=rust-builder /build/engine/target/release/rabuka_engine  /app/engine/rabuka_engine
COPY web_ui/                                                          /app/web_ui/
COPY cards/cards.json                                                 /app/cards/cards.json
COPY cards/abilities.json                                             /app/cards/abilities.json
COPY web_ui/decks/                                                    /app/game/decks/
# Baked deck blobs are embedded at compile time (include_bytes!/include_str! in
# decks_cards_gen.rs and deck_parser.rs), so the runtime image does not need them.

ENV PORT=8080
ENV RUST_LOG=info

EXPOSE 8080

WORKDIR /app/engine
CMD ["./rabuka_engine", "web-server"]
