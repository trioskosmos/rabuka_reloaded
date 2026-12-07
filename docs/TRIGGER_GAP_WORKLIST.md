# Trigger-gap worklist (generated)

Covered-but-undriven abilities (the trigger-path ratchet) ranked by
shared-pool mutation risk — see `cards/rank_trigger_gaps.py` for the
method. Regenerate with `python cards/rank_trigger_gaps.py`; this file
is informational and not a staleness gate.

187 gaps. Class weights: reveal 3, heart_mod 3, waitroom 2,
deck_write 2, energy 1, score_mod 1; live-phase trigger +2; risk scaled
by (1 + 0.1 * (prints - 1)).

| rank | idx | risk | classes | trigger | action | prints | sample card |
|---|---|---|---|---|---|---|---|
| 1 | 679 | 7.0 | reveal+waitroom_write+live | ライブ成功時登場 | look at / select from deck | 1 | LL-bp8-001-R＋ |
| 2 | 274 | 6.6 | waitroom_write+deck_write+live | ライブ開始時 | sequential compound effect | 2 | PL!-bp3-007-P |
| 3 | 316 | 6.6 | reveal+score_mod+live | ライブ成功時 | modify live score | 2 | PL!-bp8-023-L |
| 4 | 473 | 6.6 | reveal+score_mod+live | ライブ成功時 | modify live score | 2 | PL!N-bp7-025-L |
| 5 | 475 | 6.6 | reveal+score_mod+live | ライブ成功時 | modify live score | 2 | PL!N-bp7-026-L |
| 6 | 73 | 6.5 | reveal+live | ライブ成功時 | move card between zones | 4 | PL!HS-bp6-005-P |
| 7 | 118 | 6.5 | waitroom_write+energy+live | ライブ成功時 | sequential compound effect | 4 | PL!N-bp8-001-P |
| 8 | 159 | 6.5 | reveal+waitroom_write | 登場 | look at / select from deck | 4 | PL!SP-bp2-007-P |
| 9 | 228 | 6.0 | reveal+waitroom_write | 登場 | look at / select from deck | 3 | PL!N-sd1-001-P |
| 10 | 671 | 6.0 | reveal+score_mod+live | ライブ成功時 | modify live score | 1 | LL-bp5-001-L |
| 11 | 314 | 5.5 | reveal+waitroom_write | 自動 | look at / select from deck | 2 | PL!-bp8-021-L |
| 12 | 315 | 5.5 | reveal+live | ライブ開始時 | grant_blade_heart | 2 | PL!-bp8-023-L |
| 13 | 318 | 5.5 | reveal+waitroom_write | 起動 | sequential compound effect | 2 | PL!-pb1-001-P＋ |
| 14 | 345 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | sequential compound effect | 2 | PL!-pb2-001-PP |
| 15 | 361 | 5.5 | reveal+waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb2-013-P＋ |
| 16 | 387 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-022-L |
| 17 | 505 | 5.5 | reveal+live | ライブ成功時 | move card between zones | 2 | PL!N-pb1-012-P＋ |
| 18 | 509 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-016-P＋ |
| 19 | 514 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-021-P＋ |
| 20 | 517 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-024-P＋ |
| 21 | 535 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-004-P |
| 22 | 539 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-009-P |
| 23 | 598 | 5.5 | reveal+live | ライブ開始時 | set_blade_type | 2 | PL!SP-bp4-023-L |
| 24 | 62 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!HS-bp2-007-P |
| 25 | 90 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!N-bp3-008-P |
| 26 | 99 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!N-bp4-011-P |
| 27 | 104 | 5.2 | waitroom_write+live | ライブ成功時 | sequential compound effect | 4 | PL!N-bp5-007-AR |
| 28 | 730 | 5.0 | reveal+live | ライブ開始時登場 | change active/wait state | 1 | PL!-pb2-029-N |
| 29 | 764 | 5.0 | reveal+waitroom_write | 自動 | look at / select from deck | 1 | PL!HS-bp2-013-N |
| 30 | 771 | 5.0 | heart_mod+live | ライブ開始時 | modify_required_hearts | 1 | PL!HS-bp2-021-L |
| 31 | 827 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!HS-pb1-018-N |
| 32 | 879 | 5.0 | waitroom_write+energy+live | ライブ成功時 | choice | 1 | PL!N-bp4-030-L |
| 33 | 894 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!N-bp7-018-N |
| 34 | 937 | 5.0 | reveal+live | ライブ開始時 | change active/wait state | 1 | PL!N-sd2-019-SD2 |
| 35 | 949 | 5.0 | reveal+waitroom_write | 自動 | sequential compound effect | 1 | PL!S-bp3-020-L |
| 36 | 988 | 5.0 | reveal+live | ライブ成功時 | move card between zones | 1 | PL!S-cl1-002-CL |
| 37 | 995 | 5.0 | reveal+live | ライブ成功時 | move card between zones | 1 | PL!S-cl1-011-CL |
| 38 | 1060 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!SP-pb1-017-N |
| 39 | 230 | 4.8 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 3 | PL!N-sd1-004-P |
| 40 | 342 | 4.4 | waitroom_write+live | ライブ成功時 | move card between zones | 2 | PL!-pb1-030-L |
| 41 | 364 | 4.4 | waitroom_write+live | ライブ開始時 | choice | 2 | PL!-pb2-016-P＋ |
| 42 | 394 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!HS-bp6-003-P |
| 43 | 441 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!N-bp1-005-P |
| 44 | 446 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp3-002-P |
| 45 | 474 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp7-026-L |
| 46 | 491 | 4.4 | deck_write+energy+score_mod | 常時 | modify live score | 2 | PL!N-pb1-002-P＋ |
| 47 | 526 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!S-PR-048-PR |
| 48 | 604 | 4.4 | energy+score_mod+live | ライブ開始時 | modify live score | 2 | PL!SP-bp4-028-L |
| 49 | 794 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-bp6-025-L |
| 50 | 832 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-pb1-025-L |
| 51 | 833 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-025-L |
| 52 | 835 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-027-L |
| 53 | 900 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!N-bp7-028-L |
| 54 | 901 | 4.0 | energy+score_mod+live | ライブ成功時 | conditional_on_result | 1 | PL!N-bp7-029-L |
| 55 | 902 | 4.0 | waitroom_write+live | ライブ成功時 | sequential compound effect | 1 | PL!N-bp7-030-L |
| 56 | 903 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!N-bp7-031-L |
| 57 | 919 | 4.0 | energy+score_mod+live | ライブ開始時 | conditional_alternative | 1 | PL!N-pb1-037-L |
| 58 | 996 | 4.0 | waitroom_write+live | ライブ開始時 | sequential compound effect | 1 | PL!S-cl1-012-CL |
| 59 | 1056 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!SP-bp7-028-L |
| 60 | 96 | 3.9 | energy+live | ライブ成功時 | move card between zones | 4 | PL!N-bp4-007-P |
| 61 | 110 | 3.9 | waitroom_write+energy | 起動 | choice | 4 | PL!N-bp7-006-P |
| 62 | 113 | 3.9 | energy+live | ライブ成功時 | place_energy_under_member | 4 | PL!N-bp7-007-P |
| 63 | 123 | 3.9 | waitroom_write+energy | 起動 | move card between zones | 4 | PL!N-bp8-005-P |
| 64 | 184 | 3.9 | waitroom_write+energy | 登場 | move card between zones | 4 | PL!SP-bp7-006-P |
| 65 | 187 | 3.9 | energy+live | ライブ成功時 | sequential compound effect | 4 | PL!SP-bp7-007-P |
| 66 | 188 | 3.9 | energy+live | ライブ成功時 | change active/wait state | 4 | PL!SP-bp7-007-P |
| 67 | 197 | 3.6 | score_mod+live | ライブ開始時 | modify live score | 3 | PL!-bp4-022-L |
| 68 | 247 | 3.6 | score_mod+live | ライブ成功時 | modify live score | 3 | PL!SP-bp2-024-L |
| 69 | 279 | 3.3 | score_mod+live | ライブ成功時 | modify live score | 2 | PL!-bp3-025-L |
| 70 | 389 | 3.3 | score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-026-L |
| 71 | 467 | 3.3 | waitroom_write+energy | 登場 | sequential compound effect | 2 | PL!N-bp7-008-P |
| 72 | 471 | 3.3 | waitroom_write+energy | 自動 | place_energy_under_member | 2 | PL!N-bp7-019-N |
| 73 | 529 | 3.3 | reveal | 自動 | gain heart/blade/score resource | 2 | PL!S-bp2-003-P |
| 74 | 605 | 3.3 | waitroom_write+energy | 起動 | move card between zones | 2 | PL!SP-bp5-111-P＋ |
| 75 | 606 | 3.3 | energy+live | ライブ開始時 | move card between zones | 2 | PL!SP-bp5-222-P＋ |
| 76 | 718 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!-bp8-019-L |
| 77 | 762 | 3.0 | energy+live | ライブ成功時 | move card between zones | 1 | PL!HS-bp1-023-L |
| 78 | 778 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-018-L |
| 79 | 781 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-021-L |
| 80 | 861 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!N-bp1-029-L |
| 81 | 868 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!N-bp3-031-L |
| 82 | 876 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!N-bp4-027-L |
| 83 | 945 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!S-bp2-022-L |
| 84 | 952 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!S-bp3-025-L |
| 85 | 960 | 3.0 | score_mod+live | ライブ成功時 | sequential compound effect | 1 | PL!S-bp5-020-L |
| 86 | 969 | 3.0 | score_mod+live | ライブ開始時 | choice | 1 | PL!S-bp6-020-L |
| 87 | 1019 | 3.0 | reveal | 自動 | gain heart/blade/score resource | 1 | PL!SP-PR-024-PR |
| 88 | 1039 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-bp5-025-L |
| 89 | 1075 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-pb2-046-L |
| 90 | 19 | 2.8 | waitroom_write | 登場 | sequential compound effect | 5 | PL!N-PR-005-PR |
| 91 | 27 | 2.6 | -+live | ライブ開始時 | gain heart/blade/score resource | 4 | PL!-bp3-008-P |
| 92 | 32 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!-bp4-005-P |
| 93 | 53 | 2.6 | waitroom_write | 起動 | move card between zones | 4 | PL!HS-bp1-003-P |
| 94 | 54 | 2.6 | waitroom_write | 起動 | move card between zones | 4 | PL!HS-bp1-004-P |
| 95 | 57 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!HS-bp2-002-P |
| 96 | 60 | 2.6 | -+live | ライブ開始時 | gain heart/blade/score resource | 4 | PL!HS-bp2-005-P |
| 97 | 61 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!HS-bp2-007-P |
| 98 | 75 | 2.6 | waitroom_write | 常時 | restriction | 4 | PL!HS-bp6-006-P |
| 99 | 76 | 2.6 | -+live | ライブ成功時 | sequential compound effect | 4 | PL!HS-bp6-006-P |
| 100 | 132 | 2.6 | waitroom_write | 登場 | draw | 4 | PL!S-bp3-003-P |
| 101 | 142 | 2.6 | -+live | ライブ開始時 | sequential compound effect | 4 | PL!S-bp6-004-P |
| 102 | 151 | 2.6 | waitroom_write | 登場 | conditional_on_result | 4 | PL!S-bp7-007-P |
| 103 | 170 | 2.6 | -+live | ライブ開始時登場 | choice | 4 | PL!SP-bp5-001-AR |
| 104 | 190 | 2.4 | waitroom_write | 自動 | gain heart/blade/score resource | 3 | PL!-PR-025-PR |
| 105 | 192 | 2.4 | -+live | ライブ開始時 | change active/wait state | 3 | PL!-bp3-001-P |
| 106 | 196 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp4-002-P |
| 107 | 200 | 2.4 | -+live | ライブ開始時 | draw | 3 | PL!-bp5-006-AR |
| 108 | 203 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp5-009-AR |
| 109 | 220 | 2.4 | waitroom_write | 起動 | sequential compound effect | 3 | PL!N-bp5-003-AR |
| 110 | 223 | 2.4 | -+live | ライブ成功時 | change active/wait state | 3 | PL!N-bp5-006-AR |
| 111 | 299 | 2.2 | waitroom_write | 登場 | look at / select from deck | 2 | PL!-bp5-222-P＋ |
| 112 | 309 | 2.2 | waitroom_write | 自動 | conditional_on_optional | 2 | PL!-bp8-002-P |
| 113 | 337 | 2.2 | waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb1-017-P＋ |
| 114 | 347 | 2.2 | -+live | ライブ開始時 | conditional_on_result | 2 | PL!-pb2-003-PP |
| 115 | 427 | 2.2 | -+live | ライブ開始時登場 | change active/wait state | 2 | PL!HS-pb1-010-P＋ |
| 116 | 457 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!N-bp4-003-P |
| 117 | 462 | 2.2 | waitroom_write | 起動 | move card between zones | 2 | PL!N-bp5-014-N |
| 118 | 464 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-002-P |
| 119 | 468 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-009-P |
| 120 | 488 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-pb1-001-P＋ |
| 121 | 492 | 2.2 | waitroom_write | 起動 | sequential compound effect | 2 | PL!N-pb1-003-P＋ |
| 122 | 522 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!N-sd2-025-P |
| 123 | 532 | 2.2 | -+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!S-bp2-023-L |
| 124 | 577 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp1-024-L |
| 125 | 578 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!SP-bp1-024-L |
| 126 | 593 | 2.2 | waitroom_write | 自動 | move card between zones | 2 | PL!SP-bp4-007-P |
| 127 | 597 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp4-023-L |
| 128 | 614 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!SP-bp7-009-P |
| 129 | 660 | 2.2 | waitroom_write | 自動 | gain heart/blade/score resource | 2 | PL!SP-PR-034-PR |
| 130 | 674 | 2.0 | waitroom_write | 登場 | look at / select from deck | 1 | LL-bp6-001-R＋ |
| 131 | 688 | 2.0 | waitroom_write | 起動 | move card between zones | 1 | PL!-bp4-002-SEC |
| 132 | 698 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!-bp5-024-L |
| 133 | 701 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!-bp6-013-N |
| 134 | 711 | 2.0 | waitroom_write | 常時 | conditional_alternative | 1 | PL!-bp6-024-L |
| 135 | 739 | 2.0 | -+live | ライブ開始時 | sequential compound effect | 1 | PL!-pb2-040-L |
| 136 | 754 | 2.0 | -+live | ライブ成功時 | draw | 1 | PL!HS-PR-028-PR |
| 137 | 756 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!HS-PR-035-PR |
| 138 | 766 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp2-015-N |
| 139 | 780 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!HS-bp5-021-L |
| 140 | 787 | 2.0 | -+live | ライブ開始時登場 | change active/wait state | 1 | PL!HS-bp6-013-R |
| 141 | 788 | 2.0 | waitroom_write | 起動 | sequential compound effect | 1 | PL!HS-bp6-014-R |
| 142 | 792 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-018-N |
| 143 | 793 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-019-N |
| 144 | 808 | 2.0 | waitroom_write | 自動 | move card between zones | 1 | PL!HS-bp8-014-N |
| 145 | 857 | 2.0 | waitroom_write | 自動 | draw | 1 | PL!N-PR-033-PR |
| 146 | 895 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!N-bp7-020-N |
| 147 | 929 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!N-sd2-006-SD2 |
| 148 | 932 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!N-sd2-010-SD2 |
| 149 | 939 | 2.0 | waitroom_write | 登場 | choose_target_player | 1 | PL!S-PR-041-PR |
| 150 | 946 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!S-bp2-025-L |
| 151 | 951 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!S-bp3-024-L |
| 152 | 981 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!S-bp7-017-N |
| 153 | 986 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!S-bp7-024-L |
| 154 | 1010 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!S-sd1-006-SD |
| 155 | 12 | 1.5 | energy | 登場 | change active/wait state | 6 | PL!HS-bp1-001-P |
| 156 | 33 | 1.3 | score_mod | 常時 | modify live score | 4 | PL!-bp4-005-P |
| 157 | 164 | 1.3 | energy | 登場 | move card between zones | 4 | PL!SP-bp4-005-P |
| 158 | 165 | 1.3 | energy | 常時 | gain heart/blade/score resource | 4 | PL!SP-bp4-005-P |
| 159 | 321 | 1.1 | energy | 登場 | change active/wait state | 2 | PL!-pb1-003-P＋ |
| 160 | 412 | 1.1 | energy | 自動 | conditional_on_optional | 2 | PL!HS-pb1-001-P＋ |
| 161 | 466 | 1.1 | energy | 登場 | choice | 2 | PL!N-bp7-005-P |
| 162 | 504 | 1.1 | energy | 自動 | move card between zones | 2 | PL!N-pb1-012-P＋ |
| 163 | 596 | 1.1 | energy | 常時 | gain heart/blade/score resource | 2 | PL!SP-bp4-021-N |
| 164 | 1065 | 1.0 | energy | 自動 | change active/wait state | 1 | PL!SP-pb2-028-N |
| 165 | 51 | 0.0 | - | 起動 | move card between zones | 4 | PL!-bp8-009-P |
| 166 | 74 | 0.0 | - | 常時 | modify_cost | 4 | PL!HS-bp6-006-P |
| 167 | 109 | 0.0 | - | 起動 | sequential compound effect | 4 | PL!N-bp7-006-P |
| 168 | 136 | 0.0 | - | 常時 | modify_cost | 4 | PL!S-bp5-001-AR |
| 169 | 216 | 0.0 | - | 常時 | gain heart/blade/score resource | 3 | PL!HS-bp5-007-AR |
| 170 | 333 | 0.0 | - | 常時 | modify_cost | 2 | PL!-pb1-014-P＋ |
| 171 | 493 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-004-P＋ |
| 172 | 495 | 0.0 | - | 自動 | draw | 2 | PL!N-pb1-005-P＋ |
| 173 | 497 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-007-P＋ |
| 174 | 498 | 0.0 | - | 常時 | modify_cost | 2 | PL!N-pb1-008-P＋ |
| 175 | 516 | 0.0 | - | 登場 | move card between zones | 2 | PL!N-pb1-023-P＋ |
| 176 | 533 | 0.0 | - | 常時 | restriction | 2 | PL!S-bp2-024-L |
| 177 | 573 | 0.0 | - | 登場 | sequential compound effect | 2 | PL!SP-bp1-008-P |
| 178 | 700 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!-bp6-012-N |
| 179 | 705 | 0.0 | - | 常時 | modify_cost | 1 | PL!-bp6-019-L |
| 180 | 709 | 0.0 | - | 常時 | modify_required_hearts | 1 | PL!-bp6-022-L |
| 181 | 740 | 0.0 | - | 常時 | count_as_multiple | 1 | PL!-pb2-041-L |
| 182 | 775 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!HS-bp5-014-N |
| 183 | 843 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!HS-sd1-004-SD |
| 184 | 853 | 0.0 | - | 自動 | draw | 1 | PL!N-PR-025-PR |
| 185 | 891 | 0.0 | - | 登場 | draw | 1 | PL!N-bp7-013-N |
| 186 | 966 | 0.0 | - | 登場 | gain heart/blade/score resource | 1 | PL!S-bp6-013-N |
| 187 | 1044 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!SP-bp7-014-N |

