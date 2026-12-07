# Trigger-gap worklist (generated)

Covered-but-undriven abilities (the trigger-path ratchet) ranked by
shared-pool mutation risk — see `cards/rank_trigger_gaps.py` for the
method. Regenerate with `python cards/rank_trigger_gaps.py`; this file
is informational and not a staleness gate.

182 gaps. Class weights: reveal 3, heart_mod 3, waitroom 2,
deck_write 2, energy 1, score_mod 1; live-phase trigger +2; risk scaled
by (1 + 0.1 * (prints - 1)).

| rank | idx | risk | classes | trigger | action | prints | sample card |
|---|---|---|---|---|---|---|---|
| 1 | 274 | 6.6 | waitroom_write+deck_write+live | ライブ開始時 | sequential compound effect | 2 | PL!-bp3-007-P |
| 2 | 73 | 6.5 | reveal+live | ライブ成功時 | move card between zones | 4 | PL!HS-bp6-005-P |
| 3 | 118 | 6.5 | waitroom_write+energy+live | ライブ成功時 | sequential compound effect | 4 | PL!N-bp8-001-P |
| 4 | 159 | 6.5 | reveal+waitroom_write | 登場 | look at / select from deck | 4 | PL!SP-bp2-007-P |
| 5 | 228 | 6.0 | reveal+waitroom_write | 登場 | look at / select from deck | 3 | PL!N-sd1-001-P |
| 6 | 671 | 6.0 | reveal+score_mod+live | ライブ成功時 | modify live score | 1 | LL-bp5-001-L |
| 7 | 314 | 5.5 | reveal+waitroom_write | 自動 | look at / select from deck | 2 | PL!-bp8-021-L |
| 8 | 318 | 5.5 | reveal+waitroom_write | 起動 | sequential compound effect | 2 | PL!-pb1-001-P＋ |
| 9 | 345 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | sequential compound effect | 2 | PL!-pb2-001-PP |
| 10 | 361 | 5.5 | reveal+waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb2-013-P＋ |
| 11 | 387 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-022-L |
| 12 | 505 | 5.5 | reveal+live | ライブ成功時 | move card between zones | 2 | PL!N-pb1-012-P＋ |
| 13 | 509 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-016-P＋ |
| 14 | 514 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-021-P＋ |
| 15 | 517 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-024-P＋ |
| 16 | 535 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-004-P |
| 17 | 539 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-009-P |
| 18 | 598 | 5.5 | reveal+live | ライブ開始時 | set_blade_type | 2 | PL!SP-bp4-023-L |
| 19 | 62 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!HS-bp2-007-P |
| 20 | 90 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!N-bp3-008-P |
| 21 | 99 | 5.2 | waitroom_write+live | ライブ開始時 | sequential compound effect | 4 | PL!N-bp4-011-P |
| 22 | 104 | 5.2 | waitroom_write+live | ライブ成功時 | sequential compound effect | 4 | PL!N-bp5-007-AR |
| 23 | 730 | 5.0 | reveal+live | ライブ開始時登場 | change active/wait state | 1 | PL!-pb2-029-N |
| 24 | 764 | 5.0 | reveal+waitroom_write | 自動 | look at / select from deck | 1 | PL!HS-bp2-013-N |
| 25 | 771 | 5.0 | heart_mod+live | ライブ開始時 | modify_required_hearts | 1 | PL!HS-bp2-021-L |
| 26 | 827 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!HS-pb1-018-N |
| 27 | 879 | 5.0 | waitroom_write+energy+live | ライブ成功時 | choice | 1 | PL!N-bp4-030-L |
| 28 | 894 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!N-bp7-018-N |
| 29 | 937 | 5.0 | reveal+live | ライブ開始時 | change active/wait state | 1 | PL!N-sd2-019-SD2 |
| 30 | 949 | 5.0 | reveal+waitroom_write | 自動 | sequential compound effect | 1 | PL!S-bp3-020-L |
| 31 | 988 | 5.0 | reveal+live | ライブ成功時 | move card between zones | 1 | PL!S-cl1-002-CL |
| 32 | 995 | 5.0 | reveal+live | ライブ成功時 | move card between zones | 1 | PL!S-cl1-011-CL |
| 33 | 1060 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!SP-pb1-017-N |
| 34 | 230 | 4.8 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 3 | PL!N-sd1-004-P |
| 35 | 342 | 4.4 | waitroom_write+live | ライブ成功時 | move card between zones | 2 | PL!-pb1-030-L |
| 36 | 364 | 4.4 | waitroom_write+live | ライブ開始時 | choice | 2 | PL!-pb2-016-P＋ |
| 37 | 394 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!HS-bp6-003-P |
| 38 | 441 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!N-bp1-005-P |
| 39 | 446 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp3-002-P |
| 40 | 474 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp7-026-L |
| 41 | 491 | 4.4 | deck_write+energy+score_mod | 常時 | modify live score | 2 | PL!N-pb1-002-P＋ |
| 42 | 526 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!S-PR-048-PR |
| 43 | 604 | 4.4 | energy+score_mod+live | ライブ開始時 | modify live score | 2 | PL!SP-bp4-028-L |
| 44 | 794 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-bp6-025-L |
| 45 | 832 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-pb1-025-L |
| 46 | 833 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-025-L |
| 47 | 835 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-027-L |
| 48 | 900 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!N-bp7-028-L |
| 49 | 901 | 4.0 | energy+score_mod+live | ライブ成功時 | conditional_on_result | 1 | PL!N-bp7-029-L |
| 50 | 902 | 4.0 | waitroom_write+live | ライブ成功時 | sequential compound effect | 1 | PL!N-bp7-030-L |
| 51 | 903 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!N-bp7-031-L |
| 52 | 919 | 4.0 | energy+score_mod+live | ライブ開始時 | conditional_alternative | 1 | PL!N-pb1-037-L |
| 53 | 996 | 4.0 | waitroom_write+live | ライブ開始時 | sequential compound effect | 1 | PL!S-cl1-012-CL |
| 54 | 1056 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!SP-bp7-028-L |
| 55 | 96 | 3.9 | energy+live | ライブ成功時 | move card between zones | 4 | PL!N-bp4-007-P |
| 56 | 110 | 3.9 | waitroom_write+energy | 起動 | choice | 4 | PL!N-bp7-006-P |
| 57 | 113 | 3.9 | energy+live | ライブ成功時 | place_energy_under_member | 4 | PL!N-bp7-007-P |
| 58 | 123 | 3.9 | waitroom_write+energy | 起動 | move card between zones | 4 | PL!N-bp8-005-P |
| 59 | 184 | 3.9 | waitroom_write+energy | 登場 | move card between zones | 4 | PL!SP-bp7-006-P |
| 60 | 187 | 3.9 | energy+live | ライブ成功時 | sequential compound effect | 4 | PL!SP-bp7-007-P |
| 61 | 188 | 3.9 | energy+live | ライブ成功時 | change active/wait state | 4 | PL!SP-bp7-007-P |
| 62 | 197 | 3.6 | score_mod+live | ライブ開始時 | modify live score | 3 | PL!-bp4-022-L |
| 63 | 247 | 3.6 | score_mod+live | ライブ成功時 | modify live score | 3 | PL!SP-bp2-024-L |
| 64 | 279 | 3.3 | score_mod+live | ライブ成功時 | modify live score | 2 | PL!-bp3-025-L |
| 65 | 389 | 3.3 | score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-026-L |
| 66 | 467 | 3.3 | waitroom_write+energy | 登場 | sequential compound effect | 2 | PL!N-bp7-008-P |
| 67 | 471 | 3.3 | waitroom_write+energy | 自動 | place_energy_under_member | 2 | PL!N-bp7-019-N |
| 68 | 529 | 3.3 | reveal | 自動 | gain heart/blade/score resource | 2 | PL!S-bp2-003-P |
| 69 | 605 | 3.3 | waitroom_write+energy | 起動 | move card between zones | 2 | PL!SP-bp5-111-P＋ |
| 70 | 606 | 3.3 | energy+live | ライブ開始時 | move card between zones | 2 | PL!SP-bp5-222-P＋ |
| 71 | 718 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!-bp8-019-L |
| 72 | 762 | 3.0 | energy+live | ライブ成功時 | move card between zones | 1 | PL!HS-bp1-023-L |
| 73 | 778 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-018-L |
| 74 | 781 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-021-L |
| 75 | 861 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!N-bp1-029-L |
| 76 | 868 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!N-bp3-031-L |
| 77 | 876 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!N-bp4-027-L |
| 78 | 945 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!S-bp2-022-L |
| 79 | 952 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!S-bp3-025-L |
| 80 | 960 | 3.0 | score_mod+live | ライブ成功時 | sequential compound effect | 1 | PL!S-bp5-020-L |
| 81 | 969 | 3.0 | score_mod+live | ライブ開始時 | choice | 1 | PL!S-bp6-020-L |
| 82 | 1019 | 3.0 | reveal | 自動 | gain heart/blade/score resource | 1 | PL!SP-PR-024-PR |
| 83 | 1039 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-bp5-025-L |
| 84 | 1075 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-pb2-046-L |
| 85 | 19 | 2.8 | waitroom_write | 登場 | sequential compound effect | 5 | PL!N-PR-005-PR |
| 86 | 27 | 2.6 | -+live | ライブ開始時 | gain heart/blade/score resource | 4 | PL!-bp3-008-P |
| 87 | 32 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!-bp4-005-P |
| 88 | 53 | 2.6 | waitroom_write | 起動 | move card between zones | 4 | PL!HS-bp1-003-P |
| 89 | 54 | 2.6 | waitroom_write | 起動 | move card between zones | 4 | PL!HS-bp1-004-P |
| 90 | 57 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!HS-bp2-002-P |
| 91 | 60 | 2.6 | -+live | ライブ開始時 | gain heart/blade/score resource | 4 | PL!HS-bp2-005-P |
| 92 | 61 | 2.6 | waitroom_write | 登場 | move card between zones | 4 | PL!HS-bp2-007-P |
| 93 | 75 | 2.6 | waitroom_write | 常時 | restriction | 4 | PL!HS-bp6-006-P |
| 94 | 76 | 2.6 | -+live | ライブ成功時 | sequential compound effect | 4 | PL!HS-bp6-006-P |
| 95 | 132 | 2.6 | waitroom_write | 登場 | draw | 4 | PL!S-bp3-003-P |
| 96 | 142 | 2.6 | -+live | ライブ開始時 | sequential compound effect | 4 | PL!S-bp6-004-P |
| 97 | 151 | 2.6 | waitroom_write | 登場 | conditional_on_result | 4 | PL!S-bp7-007-P |
| 98 | 170 | 2.6 | -+live | ライブ開始時登場 | choice | 4 | PL!SP-bp5-001-AR |
| 99 | 190 | 2.4 | waitroom_write | 自動 | gain heart/blade/score resource | 3 | PL!-PR-025-PR |
| 100 | 192 | 2.4 | -+live | ライブ開始時 | change active/wait state | 3 | PL!-bp3-001-P |
| 101 | 196 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp4-002-P |
| 102 | 200 | 2.4 | -+live | ライブ開始時 | draw | 3 | PL!-bp5-006-AR |
| 103 | 203 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp5-009-AR |
| 104 | 220 | 2.4 | waitroom_write | 起動 | sequential compound effect | 3 | PL!N-bp5-003-AR |
| 105 | 223 | 2.4 | -+live | ライブ成功時 | change active/wait state | 3 | PL!N-bp5-006-AR |
| 106 | 299 | 2.2 | waitroom_write | 登場 | look at / select from deck | 2 | PL!-bp5-222-P＋ |
| 107 | 309 | 2.2 | waitroom_write | 自動 | conditional_on_optional | 2 | PL!-bp8-002-P |
| 108 | 337 | 2.2 | waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb1-017-P＋ |
| 109 | 347 | 2.2 | -+live | ライブ開始時 | conditional_on_result | 2 | PL!-pb2-003-PP |
| 110 | 427 | 2.2 | -+live | ライブ開始時登場 | change active/wait state | 2 | PL!HS-pb1-010-P＋ |
| 111 | 457 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!N-bp4-003-P |
| 112 | 462 | 2.2 | waitroom_write | 起動 | move card between zones | 2 | PL!N-bp5-014-N |
| 113 | 464 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-002-P |
| 114 | 468 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-009-P |
| 115 | 488 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-pb1-001-P＋ |
| 116 | 492 | 2.2 | waitroom_write | 起動 | sequential compound effect | 2 | PL!N-pb1-003-P＋ |
| 117 | 522 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!N-sd2-025-P |
| 118 | 532 | 2.2 | -+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!S-bp2-023-L |
| 119 | 577 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp1-024-L |
| 120 | 578 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!SP-bp1-024-L |
| 121 | 593 | 2.2 | waitroom_write | 自動 | move card between zones | 2 | PL!SP-bp4-007-P |
| 122 | 597 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp4-023-L |
| 123 | 614 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!SP-bp7-009-P |
| 124 | 660 | 2.2 | waitroom_write | 自動 | gain heart/blade/score resource | 2 | PL!SP-PR-034-PR |
| 125 | 674 | 2.0 | waitroom_write | 登場 | look at / select from deck | 1 | LL-bp6-001-R＋ |
| 126 | 688 | 2.0 | waitroom_write | 起動 | move card between zones | 1 | PL!-bp4-002-SEC |
| 127 | 698 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!-bp5-024-L |
| 128 | 701 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!-bp6-013-N |
| 129 | 711 | 2.0 | waitroom_write | 常時 | conditional_alternative | 1 | PL!-bp6-024-L |
| 130 | 739 | 2.0 | -+live | ライブ開始時 | sequential compound effect | 1 | PL!-pb2-040-L |
| 131 | 754 | 2.0 | -+live | ライブ成功時 | draw | 1 | PL!HS-PR-028-PR |
| 132 | 756 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!HS-PR-035-PR |
| 133 | 766 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp2-015-N |
| 134 | 780 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!HS-bp5-021-L |
| 135 | 787 | 2.0 | -+live | ライブ開始時登場 | change active/wait state | 1 | PL!HS-bp6-013-R |
| 136 | 788 | 2.0 | waitroom_write | 起動 | sequential compound effect | 1 | PL!HS-bp6-014-R |
| 137 | 792 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-018-N |
| 138 | 793 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-019-N |
| 139 | 808 | 2.0 | waitroom_write | 自動 | move card between zones | 1 | PL!HS-bp8-014-N |
| 140 | 857 | 2.0 | waitroom_write | 自動 | draw | 1 | PL!N-PR-033-PR |
| 141 | 895 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!N-bp7-020-N |
| 142 | 929 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!N-sd2-006-SD2 |
| 143 | 932 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!N-sd2-010-SD2 |
| 144 | 939 | 2.0 | waitroom_write | 登場 | choose_target_player | 1 | PL!S-PR-041-PR |
| 145 | 946 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!S-bp2-025-L |
| 146 | 951 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!S-bp3-024-L |
| 147 | 981 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!S-bp7-017-N |
| 148 | 986 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!S-bp7-024-L |
| 149 | 1010 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!S-sd1-006-SD |
| 150 | 12 | 1.5 | energy | 登場 | change active/wait state | 6 | PL!HS-bp1-001-P |
| 151 | 33 | 1.3 | score_mod | 常時 | modify live score | 4 | PL!-bp4-005-P |
| 152 | 164 | 1.3 | energy | 登場 | move card between zones | 4 | PL!SP-bp4-005-P |
| 153 | 165 | 1.3 | energy | 常時 | gain heart/blade/score resource | 4 | PL!SP-bp4-005-P |
| 154 | 321 | 1.1 | energy | 登場 | change active/wait state | 2 | PL!-pb1-003-P＋ |
| 155 | 412 | 1.1 | energy | 自動 | conditional_on_optional | 2 | PL!HS-pb1-001-P＋ |
| 156 | 466 | 1.1 | energy | 登場 | choice | 2 | PL!N-bp7-005-P |
| 157 | 504 | 1.1 | energy | 自動 | move card between zones | 2 | PL!N-pb1-012-P＋ |
| 158 | 596 | 1.1 | energy | 常時 | gain heart/blade/score resource | 2 | PL!SP-bp4-021-N |
| 159 | 1065 | 1.0 | energy | 自動 | change active/wait state | 1 | PL!SP-pb2-028-N |
| 160 | 51 | 0.0 | - | 起動 | move card between zones | 4 | PL!-bp8-009-P |
| 161 | 74 | 0.0 | - | 常時 | modify_cost | 4 | PL!HS-bp6-006-P |
| 162 | 109 | 0.0 | - | 起動 | sequential compound effect | 4 | PL!N-bp7-006-P |
| 163 | 136 | 0.0 | - | 常時 | modify_cost | 4 | PL!S-bp5-001-AR |
| 164 | 216 | 0.0 | - | 常時 | gain heart/blade/score resource | 3 | PL!HS-bp5-007-AR |
| 165 | 333 | 0.0 | - | 常時 | modify_cost | 2 | PL!-pb1-014-P＋ |
| 166 | 493 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-004-P＋ |
| 167 | 495 | 0.0 | - | 自動 | draw | 2 | PL!N-pb1-005-P＋ |
| 168 | 497 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-007-P＋ |
| 169 | 498 | 0.0 | - | 常時 | modify_cost | 2 | PL!N-pb1-008-P＋ |
| 170 | 516 | 0.0 | - | 登場 | move card between zones | 2 | PL!N-pb1-023-P＋ |
| 171 | 533 | 0.0 | - | 常時 | restriction | 2 | PL!S-bp2-024-L |
| 172 | 573 | 0.0 | - | 登場 | sequential compound effect | 2 | PL!SP-bp1-008-P |
| 173 | 700 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!-bp6-012-N |
| 174 | 705 | 0.0 | - | 常時 | modify_cost | 1 | PL!-bp6-019-L |
| 175 | 709 | 0.0 | - | 常時 | modify_required_hearts | 1 | PL!-bp6-022-L |
| 176 | 740 | 0.0 | - | 常時 | count_as_multiple | 1 | PL!-pb2-041-L |
| 177 | 775 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!HS-bp5-014-N |
| 178 | 843 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!HS-sd1-004-SD |
| 179 | 853 | 0.0 | - | 自動 | draw | 1 | PL!N-PR-025-PR |
| 180 | 891 | 0.0 | - | 登場 | draw | 1 | PL!N-bp7-013-N |
| 181 | 966 | 0.0 | - | 登場 | gain heart/blade/score resource | 1 | PL!S-bp6-013-N |
| 182 | 1044 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!SP-bp7-014-N |

