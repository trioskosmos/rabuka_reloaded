# pc_relay

Relay server for 3DS cross-play: it receives `RBKP` UDP packets from the 3DS,
keeps the authoritative `GameState` locally, and mirrors actions to browser
clients over WebSocket.

```
3DS (UDP :7341) ──► pc_relay (deterministic engine) ──► WebSocket clients (:7342)
```

## Run

From this directory (the default `--cards-path` is `../cards/cards.json`):

```bash
cargo run --release
```

Options:

| Flag | Default | Meaning |
|---|---|---|
| `--udp-addr` | `0.0.0.0:7341` | UDP listener for the 3DS |
| `--ws-addr` | `0.0.0.0:7342` | WebSocket listener for browsers |
| `--cards-path` | `../cards/cards.json` | Card database |

The first UDP packet from a 3DS is a `DeckSync` (seed + main/energy template
ids per seat); it creates a session. Later packets are `ActionSync` and are
executed on the local engine before being broadcast.

## Wire format

Every UDP packet is `u32 big-endian magic "RBKP"` followed by JSON. The JSON
types are `DeckSync` and `ActionSync` in `src/main.rs`; WebSocket clients speak
the `WsMessage` enum (`Join`, `Action`, `Heartbeat`, ...).
