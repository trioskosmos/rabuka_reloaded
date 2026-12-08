# Trigger-gap worklist (generated)

Covered-but-undriven abilities (the trigger-path ratchet) ranked by
shared-pool mutation risk — see `cards/rank_trigger_gaps.py` for the
method. Regenerate with `python cards/rank_trigger_gaps.py`; this file
is informational and not a staleness gate.

176 gaps. Class weights: reveal 3, heart_mod 3, waitroom 2,
deck_write 2, energy 1, score_mod 1; live-phase trigger +2; risk scaled
by (1 + 0.1 * (prints - 1)).

| rank | idx | risk | classes | trigger | action | prints | sample card |
|---|---|---|---|---|---|---|---|
| 1 | 159 | 6.5 | reveal+waitroom_write | 登場 | look at / select from deck | 4 | PL!SP-bp2-007-P |
| 2 | 228 | 6.0 | reveal+waitroom_write | 登場 | look at / select from deck | 3 | PL!N-sd1-001-P |
| 3 | 671 | 6.0 | reveal+score_mod+live | ライブ成功時 | modify live score | 1 | LL-bp5-001-L |
| 4 | 314 | 5.5 | reveal+waitroom_write | 自動 | look at / select from deck | 2 | PL!-bp8-021-L |
| 5 | 318 | 5.5 | reveal+waitroom_write | 起動 | sequential compound effect | 2 | PL!-pb1-001-P＋ |
| 6 | 345 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | sequential compound effect | 2 | PL!-pb2-001-PP |
| 7 | 361 | 5.5 | reveal+waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb2-013-P＋ |
| 8 | 387 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-022-L |
| 9 | 509 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-016-P＋ |
| 10 | 514 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-021-P＋ |
| 11 | 517 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-024-P＋ |
| 12 | 535 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-004-P |
| 13 | 539 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-009-P |
| 14 | 598 | 5.5 | reveal+live | ライブ開始時 | set_blade_type | 2 | PL!SP-bp4-023-L |
| 15 | 62 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!HS-bp2-007-P |
| 16 | 90 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!N-bp3-008-P |
| 17 | 99 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!N-bp4-011-P |
| 18 | 104 | 5.2 | waitroom_write+live | ライブ成功時 | sequential compound effect | 4 | PL!N-bp5-007-AR |
| 19 | 730 | 5.0 | reveal+live | ライブ開始時登場 | change active/wait state | 1 | PL!-pb2-029-N |
| 20 | 764 | 5.0 | reveal+waitroom_write | 自動 | look at / select from deck | 1 | PL!HS-bp2-013-N |
| 21 | 771 | 5.0 | heart_mod+live | ライブ開始時 | modify_required_hearts | 1 | PL!HS-bp2-021-L |
| 22 | 827 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!HS-pb1-018-N |
| 23 | 879 | 5.0 | waitroom_write+energy+live | ライブ成功時 | choice | 1 | PL!N-bp4-030-L |
| 24 | 894 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!N-bp7-018-N |
| 25 | 937 | 5.0 | reveal+live | ライブ開始時 | change active/wait state | 1 | PL!N-sd2-019-SD2 |
| 26 | 949 | 5.0 | reveal+waitroom_write | 自動 | sequential compound effect | 1 | PL!S-bp3-020-L |
| 27 | 1060 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!SP-pb1-017-N |
| 28 | 230 | 4.8 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 3 | PL!N-sd1-004-P |
| 29 | 342 | 4.4 | waitroom_write+live | ライブ成功時 | move card between zones | 2 | PL!-pb1-030-L |
| 30 | 364 | 4.4 | waitroom_write+live | ライブ開始時 | choice | 2 | PL!-pb2-016-P＋ |
| 31 | 394 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!HS-bp6-003-P |
| 32 | 441 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!N-bp1-005-P |
| 33 | 446 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp3-002-P |
| 34 | 474 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp7-026-L |
| 35 | 491 | 4.4 | deck_write+energy+score_mod | 常時 | modify live score | 2 | PL!N-pb1-002-P＋ |
| 36 | 526 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!S-PR-048-PR |
| 37 | 604 | 4.4 | energy+score_mod+live | ライブ開始時 | modify live score | 2 | PL!SP-bp4-028-L |
| 38 | 794 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-bp6-025-L |
| 39 | 832 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-pb1-025-L |
| 40 | 833 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-025-L |
| 41 | 835 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-027-L |
| 42 | 900 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!N-bp7-028-L |
| 43 | 901 | 4.0 | energy+score_mod+live | ライブ成功時 | conditional_on_result | 1 | PL!N-bp7-029-L |
| 44 | 902 | 4.0 | waitroom_write+live | ライブ成功時 | sequential compound effect | 1 | PL!N-bp7-030-L |
| 45 | 903 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!N-bp7-031-L |
| 46 | 919 | 4.0 | energy+score_mod+live | ライブ開始時 | conditional_alternative | 1 | PL!N-pb1-037-L |
| 47 | 996 | 4.0 | waitroom_write+live | ライブ開始時 | sequential compound effect | 1 | PL!S-cl1-012-CL |
| 48 | 1056 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!SP-bp7-028-L |
| 49 | 96 | 3.9 | energy+live | ライブ成功時 | move card between zones | 4 | PL!N-bp4-007-P |
| 50 | 110 | 3.9 | waitroom_write+energy | 起動 | choice | 4 | PL!N-bp7-006-P |
| 51 | 113 | 3.9 | energy+live | ライブ成功時 | place_energy_under_member | 4 | PL!N-bp7-007-P |
| 52 | 123 | 3.9 | waitroom_write+energy | 起動 | move card between zones | 4 | PL!N-bp8-005-P |
| 53 | 184 | 3.9 | waitroom_write+energy | 登場 | move card between zones | 4 | PL!SP-bp7-006-P |
| 54 | 187 | 3.9 | energy+live | ライブ成功時 | sequential compound effect | 4 | PL!SP-bp7-007-P |
| 55 | 188 | 3.9 | energy+live | ライブ成功時 | change active/wait state | 4 | PL!SP-bp7-007-P |
| 56 | 197 | 3.6 | score_mod+live | ライブ開始時 | modify live score | 3 | PL!-bp4-022-L |
| 57 | 247 | 3.6 | score_mod+live | ライブ成功時 | modify live score | 3 | PL!SP-bp2-024-L |
| 58 | 279 | 3.3 | score_mod+live | ライブ成功時 | modify live score | 2 | PL!-bp3-025-L |
| 59 | 389 | 3.3 | score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-026-L |
| 60 | 467 | 3.3 | waitroom_write+energy | 登場 | sequential compound effect | 2 | PL!N-bp7-008-P |
| 61 | 471 | 3.3 | waitroom_write+energy | 自動 | place_energy_under_member | 2 | PL!N-bp7-019-N |
| 62 | 529 | 3.3 | reveal | 自動 | gain heart/blade/score resource | 2 | PL!S-bp2-003-P |
| 63 | 605 | 3.3 | waitroom_write+energy | 起動 | move card between zones | 2 | PL!SP-bp5-111-P＋ |
| 64 | 606 | 3.3 | energy+live | ライブ開始時 | move card between zones | 2 | PL!SP-bp5-222-P＋ |
| 65 | 718 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!-bp8-019-L |
| 66 | 762 | 3.0 | energy+live | ライブ成功時 | move card between zones | 1 | PL!HS-bp1-023-L |
| 67 | 778 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-018-L |
| 68 | 781 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-021-L |
| 69 | 861 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!N-bp1-029-L |
| 70 | 868 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!N-bp3-031-L |
| 71 | 876 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!N-bp4-027-L |
| 72 | 945 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!S-bp2-022-L |
| 73 | 952 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!S-bp3-025-L |
| 74 | 960 | 3.0 | score_mod+live | ライブ成功時 | sequential compound effect | 1 | PL!S-bp5-020-L |
| 75 | 969 | 3.0 | score_mod+live | ライブ開始時 | choice | 1 | PL!S-bp6-020-L |
| 76 | 1019 | 3.0 | reveal | 自動 | gain heart/blade/score resource | 1 | PL!SP-PR-024-PR |
| 77 | 1039 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-bp5-025-L |
| 78 | 1075 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-pb2-046-L |
| 79 | 19 | 2.8 | waitroom_write | 登場 | sequential compound effect | 5 | PL!N-PR-005-PR |
| 80 | 27 | 2.6 | -+live | ライブ開始時 | gain heart/blade/score resource | 4 | PL!-bp3-008-P |
| 81 | 32 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!-bp4-005-P |
| 82 | 53 | 2.6 | waitroom_write | 起動 | move card between zones | 4 | PL!HS-bp1-003-P |
| 83 | 54 | 2.6 | waitroom_write | 起動 | move card between zones | 4 | PL!HS-bp1-004-P |
| 84 | 57 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!HS-bp2-002-P |
| 85 | 60 | 2.6 | -+live | ライブ開始時 | gain heart/blade/score resource | 4 | PL!HS-bp2-005-P |
| 86 | 61 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!HS-bp2-007-P |
| 87 | 75 | 2.6 | waitroom_write | 常時 | restriction | 4 | PL!HS-bp6-006-P |
| 88 | 76 | 2.6 | -+live | ライブ成功時 | sequential compound effect | 4 | PL!HS-bp6-006-P |
| 89 | 132 | 2.6 | waitroom_write | 登場 | draw | 4 | PL!S-bp3-003-P |
| 90 | 142 | 2.6 | -+live | ライブ開始時 | sequential compound effect | 4 | PL!S-bp6-004-P |
| 91 | 151 | 2.6 | waitroom_write | 登場 | conditional_on_result | 4 | PL!S-bp7-007-P |
| 92 | 170 | 2.6 | -+live | ライブ開始時登場 | choice | 4 | PL!SP-bp5-001-AR |
| 93 | 190 | 2.4 | waitroom_write | 自動 | gain heart/blade/score resource | 3 | PL!-PR-025-PR |
| 94 | 192 | 2.4 | -+live | ライブ開始時 | change active/wait state | 3 | PL!-bp3-001-P |
| 95 | 196 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp4-002-P |
| 96 | 200 | 2.4 | -+live | ライブ開始時 | draw | 3 | PL!-bp5-006-AR |
| 97 | 203 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp5-009-AR |
| 98 | 220 | 2.4 | waitroom_write | 起動 | sequential compound effect | 3 | PL!N-bp5-003-AR |
| 99 | 223 | 2.4 | -+live | ライブ成功時 | change active/wait state | 3 | PL!N-bp5-006-AR |
| 100 | 299 | 2.2 | waitroom_write | 登場 | look at / select from deck | 2 | PL!-bp5-222-P＋ |
| 101 | 309 | 2.2 | waitroom_write | 自動 | conditional_on_optional | 2 | PL!-bp8-002-P |
| 102 | 337 | 2.2 | waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb1-017-P＋ |
| 103 | 347 | 2.2 | -+live | ライブ開始時 | conditional_on_result | 2 | PL!-pb2-003-PP |
| 104 | 427 | 2.2 | -+live | ライブ開始時登場 | change active/wait state | 2 | PL!HS-pb1-010-P＋ |
| 105 | 457 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!N-bp4-003-P |
| 106 | 462 | 2.2 | waitroom_write | 起動 | move card between zones | 2 | PL!N-bp5-014-N |
| 107 | 464 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-002-P |
| 108 | 468 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-009-P |
| 109 | 488 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-pb1-001-P＋ |
| 110 | 492 | 2.2 | waitroom_write | 起動 | sequential compound effect | 2 | PL!N-pb1-003-P＋ |
| 111 | 522 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!N-sd2-025-P |
| 112 | 532 | 2.2 | -+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!S-bp2-023-L |
| 113 | 577 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp1-024-L |
| 114 | 578 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!SP-bp1-024-L |
| 115 | 593 | 2.2 | waitroom_write | 自動 | move card between zones | 2 | PL!SP-bp4-007-P |
| 116 | 597 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp4-023-L |
| 117 | 614 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!SP-bp7-009-P |
| 118 | 660 | 2.2 | waitroom_write | 自動 | gain heart/blade/score resource | 2 | PL!SP-PR-034-PR |
| 119 | 674 | 2.0 | waitroom_write | 登場 | look at / select from deck | 1 | LL-bp6-001-R＋ |
| 120 | 688 | 2.0 | waitroom_write | 起動 | move card between zones | 1 | PL!-bp4-002-SEC |
| 121 | 698 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!-bp5-024-L |
| 122 | 701 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!-bp6-013-N |
| 123 | 711 | 2.0 | waitroom_write | 常時 | conditional_alternative | 1 | PL!-bp6-024-L |
| 124 | 739 | 2.0 | -+live | ライブ開始時 | sequential compound effect | 1 | PL!-pb2-040-L |
| 125 | 754 | 2.0 | -+live | ライブ成功時 | draw | 1 | PL!HS-PR-028-PR |
| 126 | 756 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!HS-PR-035-PR |
| 127 | 766 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp2-015-N |
| 128 | 780 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!HS-bp5-021-L |
| 129 | 787 | 2.0 | -+live | ライブ開始時登場 | change active/wait state | 1 | PL!HS-bp6-013-R |
| 130 | 788 | 2.0 | waitroom_write | 起動 | sequential compound effect | 1 | PL!HS-bp6-014-R |
| 131 | 792 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-018-N |
| 132 | 793 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-019-N |
| 133 | 808 | 2.0 | waitroom_write | 自動 | move card between zones | 1 | PL!HS-bp8-014-N |
| 134 | 857 | 2.0 | waitroom_write | 自動 | draw | 1 | PL!N-PR-033-PR |
| 135 | 895 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!N-bp7-020-N |
| 136 | 929 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!N-sd2-006-SD2 |
| 137 | 932 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!N-sd2-010-SD2 |
| 138 | 939 | 2.0 | waitroom_write | 登場 | choose_target_player | 1 | PL!S-PR-041-PR |
| 139 | 946 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!S-bp2-025-L |
| 140 | 951 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!S-bp3-024-L |
| 141 | 981 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!S-bp7-017-N |
| 142 | 986 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!S-bp7-024-L |
| 143 | 1010 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!S-sd1-006-SD |
| 144 | 12 | 1.5 | energy | 登場 | change active/wait state | 6 | PL!HS-bp1-001-P |
| 145 | 33 | 1.3 | score_mod | 常時 | modify live score | 4 | PL!-bp4-005-P |
| 146 | 164 | 1.3 | energy | 登場 | move card between zones | 4 | PL!SP-bp4-005-P |
| 147 | 165 | 1.3 | energy | 常時 | gain heart/blade/score resource | 4 | PL!SP-bp4-005-P |
| 148 | 321 | 1.1 | energy | 登場 | change active/wait state | 2 | PL!-pb1-003-P＋ |
| 149 | 412 | 1.1 | energy | 自動 | conditional_on_optional | 2 | PL!HS-pb1-001-P＋ |
| 150 | 466 | 1.1 | energy | 登場 | choice | 2 | PL!N-bp7-005-P |
| 151 | 504 | 1.1 | energy | 自動 | move card between zones | 2 | PL!N-pb1-012-P＋ |
| 152 | 596 | 1.1 | energy | 常時 | gain heart/blade/score resource | 2 | PL!SP-bp4-021-N |
| 153 | 1065 | 1.0 | energy | 自動 | change active/wait state | 1 | PL!SP-pb2-028-N |
| 154 | 51 | 0.0 | - | 起動 | move card between zones | 4 | PL!-bp8-009-P |
| 155 | 74 | 0.0 | - | 常時 | modify_cost | 4 | PL!HS-bp6-006-P |
| 156 | 109 | 0.0 | - | 起動 | sequential compound effect | 4 | PL!N-bp7-006-P |
| 157 | 136 | 0.0 | - | 常時 | modify_cost | 4 | PL!S-bp5-001-AR |
| 158 | 216 | 0.0 | - | 常時 | gain heart/blade/score resource | 3 | PL!HS-bp5-007-AR |
| 159 | 333 | 0.0 | - | 常時 | modify_cost | 2 | PL!-pb1-014-P＋ |
| 160 | 493 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-004-P＋ |
| 161 | 495 | 0.0 | - | 自動 | draw | 2 | PL!N-pb1-005-P＋ |
| 162 | 497 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-007-P＋ |
| 163 | 498 | 0.0 | - | 常時 | modify_cost | 2 | PL!N-pb1-008-P＋ |
| 164 | 516 | 0.0 | - | 登場 | move card between zones | 2 | PL!N-pb1-023-P＋ |
| 165 | 533 | 0.0 | - | 常時 | restriction | 2 | PL!S-bp2-024-L |
| 166 | 573 | 0.0 | - | 登場 | sequential compound effect | 2 | PL!SP-bp1-008-P |
| 167 | 700 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!-bp6-012-N |
| 168 | 705 | 0.0 | - | 常時 | modify_cost | 1 | PL!-bp6-019-L |
| 169 | 709 | 0.0 | - | 常時 | modify_required_hearts | 1 | PL!-bp6-022-L |
| 170 | 740 | 0.0 | - | 常時 | count_as_multiple | 1 | PL!-pb2-041-L |
| 171 | 775 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!HS-bp5-014-N |
| 172 | 843 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!HS-sd1-004-SD |
| 173 | 853 | 0.0 | - | 自動 | draw | 1 | PL!N-PR-025-PR |
| 174 | 891 | 0.0 | - | 登場 | draw | 1 | PL!N-bp7-013-N |
| 175 | 966 | 0.0 | - | 登場 | gain heart/blade/score resource | 1 | PL!S-bp6-013-N |
| 176 | 1044 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!SP-bp7-014-N |

