# Trigger-gap worklist (generated)

Covered-but-undriven abilities (the trigger-path ratchet) ranked by
shared-pool mutation risk — see `cards/rank_trigger_gaps.py` for the
method. Regenerate with `python cards/rank_trigger_gaps.py`; this file
is informational and not a staleness gate.

86 gaps. Class weights: reveal 3, heart_mod 3, waitroom 2,
deck_write 2, energy 1, score_mod 1; live-phase trigger +2; risk scaled
by (1 + 0.1 * (prints - 1)).

| rank | idx | risk | classes | trigger | action | prints | sample card |
|---|---|---|---|---|---|---|---|
| 1 | 832 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-pb1-025-L |
| 2 | 833 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-025-L |
| 3 | 903 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!N-bp7-031-L |
| 4 | 996 | 4.0 | waitroom_write+live | ライブ開始時 | sequential compound effect | 1 | PL!S-cl1-012-CL |
| 5 | 1056 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!SP-bp7-028-L |
| 6 | 96 | 3.9 | energy+live | ライブ成功時 | move card between zones | 4 | PL!N-bp4-007-P |
| 7 | 113 | 3.9 | energy+live | ライブ成功時 | place_energy_under_member | 4 | PL!N-bp7-007-P |
| 8 | 123 | 3.9 | waitroom_write+energy | 起動 | move card between zones | 4 | PL!N-bp8-005-P |
| 9 | 184 | 3.9 | waitroom_write+energy | 登場 | move card between zones | 4 | PL!SP-bp7-006-P |
| 10 | 197 | 3.6 | score_mod+live | ライブ開始時 | modify live score | 3 | PL!-bp4-022-L |
| 11 | 247 | 3.6 | score_mod+live | ライブ成功時 | modify live score | 3 | PL!SP-bp2-024-L |
| 12 | 279 | 3.3 | score_mod+live | ライブ成功時 | modify live score | 2 | PL!-bp3-025-L |
| 13 | 467 | 3.3 | waitroom_write+energy | 登場 | sequential compound effect | 2 | PL!N-bp7-008-P |
| 14 | 529 | 3.3 | reveal | 自動 | gain heart/blade/score resource | 2 | PL!S-bp2-003-P |
| 15 | 605 | 3.3 | waitroom_write+energy | 起動 | move card between zones | 2 | PL!SP-bp5-111-P＋ |
| 16 | 606 | 3.3 | energy+live | ライブ開始時 | move card between zones | 2 | PL!SP-bp5-222-P＋ |
| 17 | 718 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!-bp8-019-L |
| 18 | 762 | 3.0 | energy+live | ライブ成功時 | move card between zones | 1 | PL!HS-bp1-023-L |
| 19 | 778 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-018-L |
| 20 | 781 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-021-L |
| 21 | 861 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!N-bp1-029-L |
| 22 | 876 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!N-bp4-027-L |
| 23 | 945 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!S-bp2-022-L |
| 24 | 952 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!S-bp3-025-L |
| 25 | 960 | 3.0 | score_mod+live | ライブ成功時 | sequential compound effect | 1 | PL!S-bp5-020-L |
| 26 | 969 | 3.0 | score_mod+live | ライブ開始時 | choice | 1 | PL!S-bp6-020-L |
| 27 | 1019 | 3.0 | reveal | 自動 | gain heart/blade/score resource | 1 | PL!SP-PR-024-PR |
| 28 | 1039 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-bp5-025-L |
| 29 | 1075 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-pb2-046-L |
| 30 | 75 | 2.6 | waitroom_write | 常時 | restriction | 4 | PL!HS-bp6-006-P |
| 31 | 76 | 2.6 | -+live | ライブ成功時 | sequential compound effect | 4 | PL!HS-bp6-006-P |
| 32 | 132 | 2.6 | waitroom_write | 登場 | draw | 4 | PL!S-bp3-003-P |
| 33 | 142 | 2.6 | -+live | ライブ開始時 | sequential compound effect | 4 | PL!S-bp6-004-P |
| 34 | 151 | 2.6 | waitroom_write | 登場 | conditional_on_result | 4 | PL!S-bp7-007-P |
| 35 | 192 | 2.4 | -+live | ライブ開始時 | change active/wait state | 3 | PL!-bp3-001-P |
| 36 | 203 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp5-009-AR |
| 37 | 220 | 2.4 | waitroom_write | 起動 | sequential compound effect | 3 | PL!N-bp5-003-AR |
| 38 | 309 | 2.2 | waitroom_write | 自動 | conditional_on_optional | 2 | PL!-bp8-002-P |
| 39 | 337 | 2.2 | waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb1-017-P＋ |
| 40 | 347 | 2.2 | -+live | ライブ開始時 | conditional_on_result | 2 | PL!-pb2-003-PP |
| 41 | 462 | 2.2 | waitroom_write | 起動 | move card between zones | 2 | PL!N-bp5-014-N |
| 42 | 464 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-002-P |
| 43 | 468 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-009-P |
| 44 | 488 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-pb1-001-P＋ |
| 45 | 522 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!N-sd2-025-P |
| 46 | 532 | 2.2 | -+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!S-bp2-023-L |
| 47 | 577 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp1-024-L |
| 48 | 593 | 2.2 | waitroom_write | 自動 | move card between zones | 2 | PL!SP-bp4-007-P |
| 49 | 614 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!SP-bp7-009-P |
| 50 | 674 | 2.0 | waitroom_write | 登場 | look at / select from deck | 1 | LL-bp6-001-R＋ |
| 51 | 698 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!-bp5-024-L |
| 52 | 701 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!-bp6-013-N |
| 53 | 739 | 2.0 | -+live | ライブ開始時 | sequential compound effect | 1 | PL!-pb2-040-L |
| 54 | 754 | 2.0 | -+live | ライブ成功時 | draw | 1 | PL!HS-PR-028-PR |
| 55 | 756 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!HS-PR-035-PR |
| 56 | 766 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp2-015-N |
| 57 | 780 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!HS-bp5-021-L |
| 58 | 787 | 2.0 | -+live | ライブ開始時登場 | change active/wait state | 1 | PL!HS-bp6-013-R |
| 59 | 792 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-018-N |
| 60 | 793 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-019-N |
| 61 | 808 | 2.0 | waitroom_write | 自動 | move card between zones | 1 | PL!HS-bp8-014-N |
| 62 | 929 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!N-sd2-006-SD2 |
| 63 | 939 | 2.0 | waitroom_write | 登場 | choose_target_player | 1 | PL!S-PR-041-PR |
| 64 | 946 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!S-bp2-025-L |
| 65 | 951 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!S-bp3-024-L |
| 66 | 981 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!S-bp7-017-N |
| 67 | 986 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!S-bp7-024-L |
| 68 | 1010 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!S-sd1-006-SD |
| 69 | 165 | 1.3 | energy | 常時 | gain heart/blade/score resource | 4 | PL!SP-bp4-005-P |
| 70 | 321 | 1.1 | energy | 登場 | change active/wait state | 2 | PL!-pb1-003-P＋ |
| 71 | 596 | 1.1 | energy | 常時 | gain heart/blade/score resource | 2 | PL!SP-bp4-021-N |
| 72 | 1065 | 1.0 | energy | 自動 | change active/wait state | 1 | PL!SP-pb2-028-N |
| 73 | 74 | 0.0 | - | 常時 | modify_cost | 4 | PL!HS-bp6-006-P |
| 74 | 136 | 0.0 | - | 常時 | modify_cost | 4 | PL!S-bp5-001-AR |
| 75 | 216 | 0.0 | - | 常時 | gain heart/blade/score resource | 3 | PL!HS-bp5-007-AR |
| 76 | 333 | 0.0 | - | 常時 | modify_cost | 2 | PL!-pb1-014-P＋ |
| 77 | 495 | 0.0 | - | 自動 | draw | 2 | PL!N-pb1-005-P＋ |
| 78 | 533 | 0.0 | - | 常時 | restriction | 2 | PL!S-bp2-024-L |
| 79 | 573 | 0.0 | - | 登場 | sequential compound effect | 2 | PL!SP-bp1-008-P |
| 80 | 700 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!-bp6-012-N |
| 81 | 705 | 0.0 | - | 常時 | modify_cost | 1 | PL!-bp6-019-L |
| 82 | 775 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!HS-bp5-014-N |
| 83 | 843 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!HS-sd1-004-SD |
| 84 | 891 | 0.0 | - | 登場 | draw | 1 | PL!N-bp7-013-N |
| 85 | 966 | 0.0 | - | 登場 | gain heart/blade/score resource | 1 | PL!S-bp6-013-N |
| 86 | 1044 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!SP-bp7-014-N |

