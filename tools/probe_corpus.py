"""Print the tail of a v6 PPO trajectory: what the policy actually chose.

Why this exists: "all 60 games are turn-1 draws" is a symptom with two very
different causes - the policy is choosing to end the game, or something OTHER
than the policy is answering that prompt. The corpus can tell them apart: the
Rule 12-1 protocol is a two-option prompt, so if the last recorded step of a
game has exactly two actions and the chosen one ends the game, the policy owns
the decision. If the last step is an ordinary Main-phase action, the loop
answer never became a policy step and no amount of training can change it.

Usage: py -3 tools/probe_corpus.py training/run/sp_c0.bin [--games 3]
"""

from __future__ import annotations

import argparse
import struct
import sys

MAGIC = 0x5242504B

# ActionType byte -> name, only the ones worth seeing in a tail dump. The full
# enum lives in engine/src/game_setup (ActionType); unknown values print raw.
ACTION_NAMES = {
    0: "EndTurn",
    1: "Pass",
    2: "PlayCard",
    3: "ActivateAbility",
    4: "SelectCard",
    5: "SelectTarget",
    6: "ConfirmLiveSet",
    7: "SelectLive",
}


def read_steps(buf: bytes, pos: int, state_dim: int, oracle_dim: int, version: int):
    (n_steps,) = struct.unpack_from("<I", buf, pos)
    pos += 4
    steps = []
    for _ in range(n_steps):
        (sd,) = struct.unpack_from("<I", buf, pos)
        pos += 4
        pos += 4 * sd
        (n_actions,) = struct.unpack_from("<I", buf, pos)
        pos += 4
        types = []
        for _ in range(n_actions):
            # 15 bytes per action, exactly as tools/train_ppo.py parses it:
            # type u8 | target_card_id i16 | zone u8 | position u8 |
            # ability_index u8 | choice_option u16 | flags u8 | final_cost u8 |
            # card_index u8 | card_indices_count u8 | 3 pad
            atype = buf[pos]
            choice_option = struct.unpack_from("<H", buf, pos + 6)[0]
            types.append((atype, choice_option))
            pos += 15
        chosen_idx, logp, value, reward = struct.unpack_from("<Hfff", buf, pos)
        pos += 2 + 12
        done = buf[pos]
        seat = buf[pos + 1]
        pos += 2 + 1  # done, seat, opp_next_type
        # Step tail in the collector's write order (ppo_collect.rs):
        # v7 admissibility mask, then the v6 oracle block, then the v8 search
        # target (has_search_pi, search_value and n_actions probabilities).
        if version >= 7:
            pos += 8
        pos += 4 * oracle_dim
        if version >= 8:
            has_search_pi = buf[pos]
            pos += 1
            if has_search_pi:
                pos += 4 + 4 * n_actions
        steps.append(
            {
                "n_actions": n_actions,
                "types": types,
                "chosen": chosen_idx,
                "logp": logp,
                "value": value,
                "reward": reward,
                "done": done,
                "seat": seat,
            }
        )
    return steps, pos


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("corpus")
    ap.add_argument("--games", type=int, default=3, help="how many games to dump")
    args = ap.parse_args(argv)

    buf = open(args.corpus, "rb").read()
    magic, version, state_dim, action_dim, oracle_dim = struct.unpack_from("<IIIII", buf, 0)
    if magic != MAGIC:
        print(f"{args.corpus}: bad magic {magic:#x}", file=sys.stderr)
        return 2
    if version > 8:
        print(f"{args.corpus}: v{version} is newer than this reader (max v8)", file=sys.stderr)
        return 2
    print(
        f"{args.corpus}: v{version} state_dim={state_dim} action_dim={action_dim} "
        f"oracle_dim={oracle_dim}"
    )

    pos = 20
    game = 0
    while pos < len(buf) and game < args.games:
        steps, pos = read_steps(buf, pos, state_dim, oracle_dim, version)
        print(f"\n=== game {game}: {len(steps)} steps ===")
        for i, s in enumerate(steps[-6:]):
            idx = len(steps) - min(6, len(steps)) + i
            atype, opt = s["types"][s["chosen"]]
            name = ACTION_NAMES.get(atype, f"type{atype}")
            print(
                f"  [{idx:3}] seat={s['seat']} n_act={s['n_actions']:2} "
                f"chosen={s['chosen']:2} ({name} opt={opt}) "
                f"logp={s['logp']:+.3f} v={s['value']:+.3f} "
                f"r={s['reward']:+.2f} done={s['done']}"
            )
            if s["n_actions"] <= 3:
                print(f"        options: {s['types']}")
        game += 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
