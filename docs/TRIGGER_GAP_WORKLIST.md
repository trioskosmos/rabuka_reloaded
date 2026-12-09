# Trigger-gap worklist (generated)

Covered-but-undriven abilities (the trigger-path ratchet) ranked by
shared-pool mutation risk — see `cards/rank_trigger_gaps.py` for the
method. Regenerate with `python cards/rank_trigger_gaps.py`; this file
is informational and not a staleness gate.

67 gaps. Class weights: reveal 3, heart_mod 3, waitroom 2,
deck_write 2, energy 1, score_mod 1; live-phase trigger +2; risk scaled
by (1 + 0.1 * (prints - 1)).

| rank | idx | risk | classes | trigger | action | prints | sample card |
|---|---|---|---|---|---|---|---|
| 1 | 606 | 3.3 | energy+live | ライブ開始時 | move card between zones | 2 | PL!SP-bp5-222-P＋ |
| 2 | 718 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!-bp8-019-L |
| 3 | 762 | 3.0 | energy+live | ライブ成功時 | move card between zones | 1 | PL!HS-bp1-023-L |
| 4 | 778 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-018-L |
| 5 | 876 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!N-bp4-027-L |
| 6 | 945 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!S-bp2-022-L |
| 7 | 952 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!S-bp3-025-L |
| 8 | 960 | 3.0 | score_mod+live | ライブ成功時 | sequential compound effect | 1 | PL!S-bp5-020-L |
| 9 | 969 | 3.0 | score_mod+live | ライブ開始時 | choice | 1 | PL!S-bp6-020-L |
| 10 | 1019 | 3.0 | reveal | 自動 | gain heart/blade/score resource | 1 | PL!SP-PR-024-PR |
| 11 | 1039 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-bp5-025-L |
| 12 | 75 | 2.6 | waitroom_write | 常時 | restriction | 4 | PL!HS-bp6-006-P |
| 13 | 76 | 2.6 | -+live | ライブ成功時 | sequential compound effect | 4 | PL!HS-bp6-006-P |
| 14 | 132 | 2.6 | waitroom_write | 登場 | draw | 4 | PL!S-bp3-003-P |
| 15 | 142 | 2.6 | -+live | ライブ開始時 | sequential compound effect | 4 | PL!S-bp6-004-P |
| 16 | 151 | 2.6 | waitroom_write | 登場 | conditional_on_result | 4 | PL!S-bp7-007-P |
| 17 | 192 | 2.4 | -+live | ライブ開始時 | change active/wait state | 3 | PL!-bp3-001-P |
| 18 | 203 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp5-009-AR |
| 19 | 220 | 2.4 | waitroom_write | 起動 | sequential compound effect | 3 | PL!N-bp5-003-AR |
| 20 | 309 | 2.2 | waitroom_write | 自動 | conditional_on_optional | 2 | PL!-bp8-002-P |
| 21 | 337 | 2.2 | waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb1-017-P＋ |
| 22 | 347 | 2.2 | -+live | ライブ開始時 | conditional_on_result | 2 | PL!-pb2-003-PP |
| 23 | 462 | 2.2 | waitroom_write | 起動 | move card between zones | 2 | PL!N-bp5-014-N |
| 24 | 464 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-002-P |
| 25 | 468 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-009-P |
| 26 | 488 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-pb1-001-P＋ |
| 27 | 522 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!N-sd2-025-P |
| 28 | 532 | 2.2 | -+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!S-bp2-023-L |
| 29 | 577 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp1-024-L |
| 30 | 593 | 2.2 | waitroom_write | 自動 | move card between zones | 2 | PL!SP-bp4-007-P |
| 31 | 614 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!SP-bp7-009-P |
| 32 | 674 | 2.0 | waitroom_write | 登場 | look at / select from deck | 1 | LL-bp6-001-R＋ |
| 33 | 698 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!-bp5-024-L |
| 34 | 701 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!-bp6-013-N |
| 35 | 739 | 2.0 | -+live | ライブ開始時 | sequential compound effect | 1 | PL!-pb2-040-L |
| 36 | 754 | 2.0 | -+live | ライブ成功時 | draw | 1 | PL!HS-PR-028-PR |
| 37 | 756 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!HS-PR-035-PR |
| 38 | 766 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp2-015-N |
| 39 | 787 | 2.0 | -+live | ライブ開始時登場 | change active/wait state | 1 | PL!HS-bp6-013-R |
| 40 | 792 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-018-N |
| 41 | 793 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-019-N |
| 42 | 808 | 2.0 | waitroom_write | 自動 | move card between zones | 1 | PL!HS-bp8-014-N |
| 43 | 929 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!N-sd2-006-SD2 |
| 44 | 939 | 2.0 | waitroom_write | 登場 | choose_target_player | 1 | PL!S-PR-041-PR |
| 45 | 946 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!S-bp2-025-L |
| 46 | 951 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!S-bp3-024-L |
| 47 | 981 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!S-bp7-017-N |
| 48 | 986 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!S-bp7-024-L |
| 49 | 1010 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!S-sd1-006-SD |
| 50 | 165 | 1.3 | energy | 常時 | gain heart/blade/score resource | 4 | PL!SP-bp4-005-P |
| 51 | 321 | 1.1 | energy | 登場 | change active/wait state | 2 | PL!-pb1-003-P＋ |
| 52 | 596 | 1.1 | energy | 常時 | gain heart/blade/score resource | 2 | PL!SP-bp4-021-N |
| 53 | 1065 | 1.0 | energy | 自動 | change active/wait state | 1 | PL!SP-pb2-028-N |
| 54 | 74 | 0.0 | - | 常時 | modify_cost | 4 | PL!HS-bp6-006-P |
| 55 | 136 | 0.0 | - | 常時 | modify_cost | 4 | PL!S-bp5-001-AR |
| 56 | 216 | 0.0 | - | 常時 | gain heart/blade/score resource | 3 | PL!HS-bp5-007-AR |
| 57 | 333 | 0.0 | - | 常時 | modify_cost | 2 | PL!-pb1-014-P＋ |
| 58 | 495 | 0.0 | - | 自動 | draw | 2 | PL!N-pb1-005-P＋ |
| 59 | 533 | 0.0 | - | 常時 | restriction | 2 | PL!S-bp2-024-L |
| 60 | 573 | 0.0 | - | 登場 | sequential compound effect | 2 | PL!SP-bp1-008-P |
| 61 | 700 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!-bp6-012-N |
| 62 | 705 | 0.0 | - | 常時 | modify_cost | 1 | PL!-bp6-019-L |
| 63 | 775 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!HS-bp5-014-N |
| 64 | 843 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!HS-sd1-004-SD |
| 65 | 891 | 0.0 | - | 登場 | draw | 1 | PL!N-bp7-013-N |
| 66 | 966 | 0.0 | - | 登場 | gain heart/blade/score resource | 1 | PL!S-bp6-013-N |
| 67 | 1044 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!SP-bp7-014-N |

