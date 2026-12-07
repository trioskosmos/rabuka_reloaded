# Trigger-gap worklist (generated)

Covered-but-undriven abilities (the trigger-path ratchet) ranked by
shared-pool mutation risk — see `cards/rank_trigger_gaps.py` for the
method. Regenerate with `python cards/rank_trigger_gaps.py`; this file
is informational and not a staleness gate.

186 gaps. Class weights: reveal 3, heart_mod 3, waitroom 2,
deck_write 2, energy 1, score_mod 1; live-phase trigger +2; risk scaled
by (1 + 0.1 * (prints - 1)).

| rank | idx | risk | classes | trigger | action | prints | sample card |
|---|---|---|---|---|---|---|---|
| 1 | 274 | 6.6 | waitroom_write+deck_write+live | ライブ開始時 | sequential compound effect | 2 | PL!-bp3-007-P |
| 2 | 316 | 6.6 | reveal+score_mod+live | ライブ成功時 | modify live score | 2 | PL!-bp8-023-L |
| 3 | 473 | 6.6 | reveal+score_mod+live | ライブ成功時 | modify live score | 2 | PL!N-bp7-025-L |
| 4 | 475 | 6.6 | reveal+score_mod+live | ライブ成功時 | modify live score | 2 | PL!N-bp7-026-L |
| 5 | 73 | 6.5 | reveal+live | ライブ成功時 | move card between zones | 4 | PL!HS-bp6-005-P |
| 6 | 118 | 6.5 | waitroom_write+energy+live | ライブ成功時 | sequential compound effect | 4 | PL!N-bp8-001-P |
| 7 | 159 | 6.5 | reveal+waitroom_write | 登場 | look at / select from deck | 4 | PL!SP-bp2-007-P |
| 8 | 228 | 6.0 | reveal+waitroom_write | 登場 | look at / select from deck | 3 | PL!N-sd1-001-P |
| 9 | 671 | 6.0 | reveal+score_mod+live | ライブ成功時 | modify live score | 1 | LL-bp5-001-L |
| 10 | 314 | 5.5 | reveal+waitroom_write | 自動 | look at / select from deck | 2 | PL!-bp8-021-L |
| 11 | 315 | 5.5 | reveal+live | ライブ開始時 | grant_blade_heart | 2 | PL!-bp8-023-L |
| 12 | 318 | 5.5 | reveal+waitroom_write | 起動 | sequential compound effect | 2 | PL!-pb1-001-P＋ |
| 13 | 345 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | sequential compound effect | 2 | PL!-pb2-001-PP |
| 14 | 361 | 5.5 | reveal+waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb2-013-P＋ |
| 15 | 387 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-022-L |
| 16 | 505 | 5.5 | reveal+live | ライブ成功時 | move card between zones | 2 | PL!N-pb1-012-P＋ |
| 17 | 509 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-016-P＋ |
| 18 | 514 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-021-P＋ |
| 19 | 517 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-024-P＋ |
| 20 | 535 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-004-P |
| 21 | 539 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-009-P |
| 22 | 598 | 5.5 | reveal+live | ライブ開始時 | set_blade_type | 2 | PL!SP-bp4-023-L |
| 23 | 62 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!HS-bp2-007-P |
| 24 | 90 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!N-bp3-008-P |
| 25 | 99 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!N-bp4-011-P |
| 26 | 104 | 5.2 | waitroom_write+live | ライブ成功時 | sequential compound effect | 4 | PL!N-bp5-007-AR |
| 27 | 730 | 5.0 | reveal+live | ライブ開始時登場 | change active/wait state | 1 | PL!-pb2-029-N |
| 28 | 764 | 5.0 | reveal+waitroom_write | 自動 | look at / select from deck | 1 | PL!HS-bp2-013-N |
| 29 | 771 | 5.0 | heart_mod+live | ライブ開始時 | modify_required_hearts | 1 | PL!HS-bp2-021-L |
| 30 | 827 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!HS-pb1-018-N |
| 31 | 879 | 5.0 | waitroom_write+energy+live | ライブ成功時 | choice | 1 | PL!N-bp4-030-L |
| 32 | 894 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!N-bp7-018-N |
| 33 | 937 | 5.0 | reveal+live | ライブ開始時 | change active/wait state | 1 | PL!N-sd2-019-SD2 |
| 34 | 949 | 5.0 | reveal+waitroom_write | 自動 | sequential compound effect | 1 | PL!S-bp3-020-L |
| 35 | 988 | 5.0 | reveal+live | ライブ成功時 | move card between zones | 1 | PL!S-cl1-002-CL |
| 36 | 995 | 5.0 | reveal+live | ライブ成功時 | move card between zones | 1 | PL!S-cl1-011-CL |
| 37 | 1060 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!SP-pb1-017-N |
| 38 | 230 | 4.8 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 3 | PL!N-sd1-004-P |
| 39 | 342 | 4.4 | waitroom_write+live | ライブ成功時 | move card between zones | 2 | PL!-pb1-030-L |
| 40 | 364 | 4.4 | waitroom_write+live | ライブ開始時 | choice | 2 | PL!-pb2-016-P＋ |
| 41 | 394 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!HS-bp6-003-P |
| 42 | 441 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!N-bp1-005-P |
| 43 | 446 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp3-002-P |
| 44 | 474 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp7-026-L |
| 45 | 491 | 4.4 | deck_write+energy+score_mod | 常時 | modify live score | 2 | PL!N-pb1-002-P＋ |
| 46 | 526 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!S-PR-048-PR |
| 47 | 604 | 4.4 | energy+score_mod+live | ライブ開始時 | modify live score | 2 | PL!SP-bp4-028-L |
| 48 | 794 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-bp6-025-L |
| 49 | 832 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-pb1-025-L |
| 50 | 833 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-025-L |
| 51 | 835 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-027-L |
| 52 | 900 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!N-bp7-028-L |
| 53 | 901 | 4.0 | energy+score_mod+live | ライブ成功時 | conditional_on_result | 1 | PL!N-bp7-029-L |
| 54 | 902 | 4.0 | waitroom_write+live | ライブ成功時 | sequential compound effect | 1 | PL!N-bp7-030-L |
| 55 | 903 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!N-bp7-031-L |
| 56 | 919 | 4.0 | energy+score_mod+live | ライブ開始時 | conditional_alternative | 1 | PL!N-pb1-037-L |
| 57 | 996 | 4.0 | waitroom_write+live | ライブ開始時 | sequential compound effect | 1 | PL!S-cl1-012-CL |
| 58 | 1056 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!SP-bp7-028-L |
| 59 | 96 | 3.9 | energy+live | ライブ成功時 | move card between zones | 4 | PL!N-bp4-007-P |
| 60 | 110 | 3.9 | waitroom_write+energy | 起動 | choice | 4 | PL!N-bp7-006-P |
| 61 | 113 | 3.9 | energy+live | ライブ成功時 | place_energy_under_member | 4 | PL!N-bp7-007-P |
| 62 | 123 | 3.9 | waitroom_write+energy | 起動 | move card between zones | 4 | PL!N-bp8-005-P |
| 63 | 184 | 3.9 | waitroom_write+energy | 登場 | move card between zones | 4 | PL!SP-bp7-006-P |
| 64 | 187 | 3.9 | energy+live | ライブ成功時 | sequential compound effect | 4 | PL!SP-bp7-007-P |
| 65 | 188 | 3.9 | energy+live | ライブ成功時 | change active/wait state | 4 | PL!SP-bp7-007-P |
| 66 | 197 | 3.6 | score_mod+live | ライブ開始時 | modify live score | 3 | PL!-bp4-022-L |
| 67 | 247 | 3.6 | score_mod+live | ライブ成功時 | modify live score | 3 | PL!SP-bp2-024-L |
| 68 | 279 | 3.3 | score_mod+live | ライブ成功時 | modify live score | 2 | PL!-bp3-025-L |
| 69 | 389 | 3.3 | score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-026-L |
| 70 | 467 | 3.3 | waitroom_write+energy | 登場 | sequential compound effect | 2 | PL!N-bp7-008-P |
| 71 | 471 | 3.3 | waitroom_write+energy | 自動 | place_energy_under_member | 2 | PL!N-bp7-019-N |
| 72 | 529 | 3.3 | reveal | 自動 | gain heart/blade/score resource | 2 | PL!S-bp2-003-P |
| 73 | 605 | 3.3 | waitroom_write+energy | 起動 | move card between zones | 2 | PL!SP-bp5-111-P＋ |
| 74 | 606 | 3.3 | energy+live | ライブ開始時 | move card between zones | 2 | PL!SP-bp5-222-P＋ |
| 75 | 718 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!-bp8-019-L |
| 76 | 762 | 3.0 | energy+live | ライブ成功時 | move card between zones | 1 | PL!HS-bp1-023-L |
| 77 | 778 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-018-L |
| 78 | 781 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-021-L |
| 79 | 861 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!N-bp1-029-L |
| 80 | 868 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!N-bp3-031-L |
| 81 | 876 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!N-bp4-027-L |
| 82 | 945 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!S-bp2-022-L |
| 83 | 952 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!S-bp3-025-L |
| 84 | 960 | 3.0 | score_mod+live | ライブ成功時 | sequential compound effect | 1 | PL!S-bp5-020-L |
| 85 | 969 | 3.0 | score_mod+live | ライブ開始時 | choice | 1 | PL!S-bp6-020-L |
| 86 | 1019 | 3.0 | reveal | 自動 | gain heart/blade/score resource | 1 | PL!SP-PR-024-PR |
| 87 | 1039 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-bp5-025-L |
| 88 | 1075 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-pb2-046-L |
| 89 | 19 | 2.8 | waitroom_write | 登場 | sequential compound effect | 5 | PL!N-PR-005-PR |
| 90 | 27 | 2.6 | -+live | ライブ開始時 | gain heart/blade/score resource | 4 | PL!-bp3-008-P |
| 91 | 32 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!-bp4-005-P |
| 92 | 53 | 2.6 | waitroom_write | 起動 | move card between zones | 4 | PL!HS-bp1-003-P |
| 93 | 54 | 2.6 | waitroom_write | 起動 | move card between zones | 4 | PL!HS-bp1-004-P |
| 94 | 57 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!HS-bp2-002-P |
| 95 | 60 | 2.6 | -+live | ライブ開始時 | gain heart/blade/score resource | 4 | PL!HS-bp2-005-P |
| 96 | 61 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!HS-bp2-007-P |
| 97 | 75 | 2.6 | waitroom_write | 常時 | restriction | 4 | PL!HS-bp6-006-P |
| 98 | 76 | 2.6 | -+live | ライブ成功時 | sequential compound effect | 4 | PL!HS-bp6-006-P |
| 99 | 132 | 2.6 | waitroom_write | 登場 | draw | 4 | PL!S-bp3-003-P |
| 100 | 142 | 2.6 | -+live | ライブ開始時 | sequential compound effect | 4 | PL!S-bp6-004-P |
| 101 | 151 | 2.6 | waitroom_write | 登場 | conditional_on_result | 4 | PL!S-bp7-007-P |
| 102 | 170 | 2.6 | -+live | ライブ開始時登場 | choice | 4 | PL!SP-bp5-001-AR |
| 103 | 190 | 2.4 | waitroom_write | 自動 | gain heart/blade/score resource | 3 | PL!-PR-025-PR |
| 104 | 192 | 2.4 | -+live | ライブ開始時 | change active/wait state | 3 | PL!-bp3-001-P |
| 105 | 196 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp4-002-P |
| 106 | 200 | 2.4 | -+live | ライブ開始時 | draw | 3 | PL!-bp5-006-AR |
| 107 | 203 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp5-009-AR |
| 108 | 220 | 2.4 | waitroom_write | 起動 | sequential compound effect | 3 | PL!N-bp5-003-AR |
| 109 | 223 | 2.4 | -+live | ライブ成功時 | change active/wait state | 3 | PL!N-bp5-006-AR |
| 110 | 299 | 2.2 | waitroom_write | 登場 | look at / select from deck | 2 | PL!-bp5-222-P＋ |
| 111 | 309 | 2.2 | waitroom_write | 自動 | conditional_on_optional | 2 | PL!-bp8-002-P |
| 112 | 337 | 2.2 | waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb1-017-P＋ |
| 113 | 347 | 2.2 | -+live | ライブ開始時 | conditional_on_result | 2 | PL!-pb2-003-PP |
| 114 | 427 | 2.2 | -+live | ライブ開始時登場 | change active/wait state | 2 | PL!HS-pb1-010-P＋ |
| 115 | 457 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!N-bp4-003-P |
| 116 | 462 | 2.2 | waitroom_write | 起動 | move card between zones | 2 | PL!N-bp5-014-N |
| 117 | 464 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-002-P |
| 118 | 468 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-009-P |
| 119 | 488 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-pb1-001-P＋ |
| 120 | 492 | 2.2 | waitroom_write | 起動 | sequential compound effect | 2 | PL!N-pb1-003-P＋ |
| 121 | 522 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!N-sd2-025-P |
| 122 | 532 | 2.2 | -+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!S-bp2-023-L |
| 123 | 577 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp1-024-L |
| 124 | 578 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!SP-bp1-024-L |
| 125 | 593 | 2.2 | waitroom_write | 自動 | move card between zones | 2 | PL!SP-bp4-007-P |
| 126 | 597 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp4-023-L |
| 127 | 614 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!SP-bp7-009-P |
| 128 | 660 | 2.2 | waitroom_write | 自動 | gain heart/blade/score resource | 2 | PL!SP-PR-034-PR |
| 129 | 674 | 2.0 | waitroom_write | 登場 | look at / select from deck | 1 | LL-bp6-001-R＋ |
| 130 | 688 | 2.0 | waitroom_write | 起動 | move card between zones | 1 | PL!-bp4-002-SEC |
| 131 | 698 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!-bp5-024-L |
| 132 | 701 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!-bp6-013-N |
| 133 | 711 | 2.0 | waitroom_write | 常時 | conditional_alternative | 1 | PL!-bp6-024-L |
| 134 | 739 | 2.0 | -+live | ライブ開始時 | sequential compound effect | 1 | PL!-pb2-040-L |
| 135 | 754 | 2.0 | -+live | ライブ成功時 | draw | 1 | PL!HS-PR-028-PR |
| 136 | 756 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!HS-PR-035-PR |
| 137 | 766 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp2-015-N |
| 138 | 780 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!HS-bp5-021-L |
| 139 | 787 | 2.0 | -+live | ライブ開始時登場 | change active/wait state | 1 | PL!HS-bp6-013-R |
| 140 | 788 | 2.0 | waitroom_write | 起動 | sequential compound effect | 1 | PL!HS-bp6-014-R |
| 141 | 792 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-018-N |
| 142 | 793 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-019-N |
| 143 | 808 | 2.0 | waitroom_write | 自動 | move card between zones | 1 | PL!HS-bp8-014-N |
| 144 | 857 | 2.0 | waitroom_write | 自動 | draw | 1 | PL!N-PR-033-PR |
| 145 | 895 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!N-bp7-020-N |
| 146 | 929 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!N-sd2-006-SD2 |
| 147 | 932 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!N-sd2-010-SD2 |
| 148 | 939 | 2.0 | waitroom_write | 登場 | choose_target_player | 1 | PL!S-PR-041-PR |
| 149 | 946 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!S-bp2-025-L |
| 150 | 951 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!S-bp3-024-L |
| 151 | 981 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!S-bp7-017-N |
| 152 | 986 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!S-bp7-024-L |
| 153 | 1010 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!S-sd1-006-SD |
| 154 | 12 | 1.5 | energy | 登場 | change active/wait state | 6 | PL!HS-bp1-001-P |
| 155 | 33 | 1.3 | score_mod | 常時 | modify live score | 4 | PL!-bp4-005-P |
| 156 | 164 | 1.3 | energy | 登場 | move card between zones | 4 | PL!SP-bp4-005-P |
| 157 | 165 | 1.3 | energy | 常時 | gain heart/blade/score resource | 4 | PL!SP-bp4-005-P |
| 158 | 321 | 1.1 | energy | 登場 | change active/wait state | 2 | PL!-pb1-003-P＋ |
| 159 | 412 | 1.1 | energy | 自動 | conditional_on_optional | 2 | PL!HS-pb1-001-P＋ |
| 160 | 466 | 1.1 | energy | 登場 | choice | 2 | PL!N-bp7-005-P |
| 161 | 504 | 1.1 | energy | 自動 | move card between zones | 2 | PL!N-pb1-012-P＋ |
| 162 | 596 | 1.1 | energy | 常時 | gain heart/blade/score resource | 2 | PL!SP-bp4-021-N |
| 163 | 1065 | 1.0 | energy | 自動 | change active/wait state | 1 | PL!SP-pb2-028-N |
| 164 | 51 | 0.0 | - | 起動 | move card between zones | 4 | PL!-bp8-009-P |
| 165 | 74 | 0.0 | - | 常時 | modify_cost | 4 | PL!HS-bp6-006-P |
| 166 | 109 | 0.0 | - | 起動 | sequential compound effect | 4 | PL!N-bp7-006-P |
| 167 | 136 | 0.0 | - | 常時 | modify_cost | 4 | PL!S-bp5-001-AR |
| 168 | 216 | 0.0 | - | 常時 | gain heart/blade/score resource | 3 | PL!HS-bp5-007-AR |
| 169 | 333 | 0.0 | - | 常時 | modify_cost | 2 | PL!-pb1-014-P＋ |
| 170 | 493 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-004-P＋ |
| 171 | 495 | 0.0 | - | 自動 | draw | 2 | PL!N-pb1-005-P＋ |
| 172 | 497 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-007-P＋ |
| 173 | 498 | 0.0 | - | 常時 | modify_cost | 2 | PL!N-pb1-008-P＋ |
| 174 | 516 | 0.0 | - | 登場 | move card between zones | 2 | PL!N-pb1-023-P＋ |
| 175 | 533 | 0.0 | - | 常時 | restriction | 2 | PL!S-bp2-024-L |
| 176 | 573 | 0.0 | - | 登場 | sequential compound effect | 2 | PL!SP-bp1-008-P |
| 177 | 700 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!-bp6-012-N |
| 178 | 705 | 0.0 | - | 常時 | modify_cost | 1 | PL!-bp6-019-L |
| 179 | 709 | 0.0 | - | 常時 | modify_required_hearts | 1 | PL!-bp6-022-L |
| 180 | 740 | 0.0 | - | 常時 | count_as_multiple | 1 | PL!-pb2-041-L |
| 181 | 775 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!HS-bp5-014-N |
| 182 | 843 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!HS-sd1-004-SD |
| 183 | 853 | 0.0 | - | 自動 | draw | 1 | PL!N-PR-025-PR |
| 184 | 891 | 0.0 | - | 登場 | draw | 1 | PL!N-bp7-013-N |
| 185 | 966 | 0.0 | - | 登場 | gain heart/blade/score resource | 1 | PL!S-bp6-013-N |
| 186 | 1044 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!SP-bp7-014-N |

