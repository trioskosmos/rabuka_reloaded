# Trigger-gap worklist (generated)

Covered-but-undriven abilities (the trigger-path ratchet) ranked by
shared-pool mutation risk — see `cards/rank_trigger_gaps.py` for the
method. Regenerate with `python cards/rank_trigger_gaps.py`; this file
is informational and not a staleness gate.

155 gaps. Class weights: reveal 3, heart_mod 3, waitroom 2,
deck_write 2, energy 1, score_mod 1; live-phase trigger +2; risk scaled
by (1 + 0.1 * (prints - 1)).

| rank | idx | risk | classes | trigger | action | prints | sample card |
|---|---|---|---|---|---|---|---|
| 1 | 345 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | sequential compound effect | 2 | PL!-pb2-001-PP |
| 2 | 361 | 5.5 | reveal+waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb2-013-P＋ |
| 3 | 387 | 5.5 | waitroom_write+score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-022-L |
| 4 | 509 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-016-P＋ |
| 5 | 514 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-021-P＋ |
| 6 | 517 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!N-pb1-024-P＋ |
| 7 | 535 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-004-P |
| 8 | 539 | 5.5 | reveal+waitroom_write | 登場 | look at / select from deck | 2 | PL!S-bp3-009-P |
| 9 | 598 | 5.5 | reveal+live | ライブ開始時 | set_blade_type | 2 | PL!SP-bp4-023-L |
| 10 | 104 | 5.2 | waitroom_write+live | ライブ成功時 | sequential compound effect | 4 | PL!N-bp5-007-AR |
| 11 | 730 | 5.0 | reveal+live | ライブ開始時登場 | change active/wait state | 1 | PL!-pb2-029-N |
| 12 | 764 | 5.0 | reveal+waitroom_write | 自動 | look at / select from deck | 1 | PL!HS-bp2-013-N |
| 13 | 771 | 5.0 | heart_mod+live | ライブ開始時 | modify_required_hearts | 1 | PL!HS-bp2-021-L |
| 14 | 827 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!HS-pb1-018-N |
| 15 | 879 | 5.0 | waitroom_write+energy+live | ライブ成功時 | choice | 1 | PL!N-bp4-030-L |
| 16 | 894 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!N-bp7-018-N |
| 17 | 937 | 5.0 | reveal+live | ライブ開始時 | change active/wait state | 1 | PL!N-sd2-019-SD2 |
| 18 | 949 | 5.0 | reveal+waitroom_write | 自動 | sequential compound effect | 1 | PL!S-bp3-020-L |
| 19 | 1060 | 5.0 | reveal+waitroom_write | 登場 | look at / select from deck | 1 | PL!SP-pb1-017-N |
| 20 | 230 | 4.8 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 3 | PL!N-sd1-004-P |
| 21 | 342 | 4.4 | waitroom_write+live | ライブ成功時 | move card between zones | 2 | PL!-pb1-030-L |
| 22 | 364 | 4.4 | waitroom_write+live | ライブ開始時 | choice | 2 | PL!-pb2-016-P＋ |
| 23 | 394 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!HS-bp6-003-P |
| 24 | 441 | 4.4 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!N-bp1-005-P |
| 25 | 446 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp3-002-P |
| 26 | 474 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!N-bp7-026-L |
| 27 | 491 | 4.4 | deck_write+energy+score_mod | 常時 | modify live score | 2 | PL!N-pb1-002-P＋ |
| 28 | 526 | 4.4 | waitroom_write+live | ライブ開始時 | sequential compound effect | 2 | PL!S-PR-048-PR |
| 29 | 604 | 4.4 | energy+score_mod+live | ライブ開始時 | modify live score | 2 | PL!SP-bp4-028-L |
| 30 | 794 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-bp6-025-L |
| 31 | 832 | 4.0 | waitroom_write+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!HS-pb1-025-L |
| 32 | 833 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-025-L |
| 33 | 835 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!HS-pb1-027-L |
| 34 | 900 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!N-bp7-028-L |
| 35 | 901 | 4.0 | energy+score_mod+live | ライブ成功時 | conditional_on_result | 1 | PL!N-bp7-029-L |
| 36 | 902 | 4.0 | waitroom_write+live | ライブ成功時 | sequential compound effect | 1 | PL!N-bp7-030-L |
| 37 | 903 | 4.0 | waitroom_write+live | ライブ成功時 | move card between zones | 1 | PL!N-bp7-031-L |
| 38 | 919 | 4.0 | energy+score_mod+live | ライブ開始時 | conditional_alternative | 1 | PL!N-pb1-037-L |
| 39 | 996 | 4.0 | waitroom_write+live | ライブ開始時 | sequential compound effect | 1 | PL!S-cl1-012-CL |
| 40 | 1056 | 4.0 | waitroom_write+live | ライブ開始時 | conditional_on_optional | 1 | PL!SP-bp7-028-L |
| 41 | 96 | 3.9 | energy+live | ライブ成功時 | move card between zones | 4 | PL!N-bp4-007-P |
| 42 | 110 | 3.9 | waitroom_write+energy | 起動 | choice | 4 | PL!N-bp7-006-P |
| 43 | 113 | 3.9 | energy+live | ライブ成功時 | place_energy_under_member | 4 | PL!N-bp7-007-P |
| 44 | 123 | 3.9 | waitroom_write+energy | 起動 | move card between zones | 4 | PL!N-bp8-005-P |
| 45 | 184 | 3.9 | waitroom_write+energy | 登場 | move card between zones | 4 | PL!SP-bp7-006-P |
| 46 | 187 | 3.9 | energy+live | ライブ成功時 | sequential compound effect | 4 | PL!SP-bp7-007-P |
| 47 | 188 | 3.9 | energy+live | ライブ成功時 | change active/wait state | 4 | PL!SP-bp7-007-P |
| 48 | 197 | 3.6 | score_mod+live | ライブ開始時 | modify live score | 3 | PL!-bp4-022-L |
| 49 | 247 | 3.6 | score_mod+live | ライブ成功時 | modify live score | 3 | PL!SP-bp2-024-L |
| 50 | 279 | 3.3 | score_mod+live | ライブ成功時 | modify live score | 2 | PL!-bp3-025-L |
| 51 | 389 | 3.3 | score_mod+live | ライブ開始時 | modify live score | 2 | PL!HS-bp2-026-L |
| 52 | 467 | 3.3 | waitroom_write+energy | 登場 | sequential compound effect | 2 | PL!N-bp7-008-P |
| 53 | 471 | 3.3 | waitroom_write+energy | 自動 | place_energy_under_member | 2 | PL!N-bp7-019-N |
| 54 | 529 | 3.3 | reveal | 自動 | gain heart/blade/score resource | 2 | PL!S-bp2-003-P |
| 55 | 605 | 3.3 | waitroom_write+energy | 起動 | move card between zones | 2 | PL!SP-bp5-111-P＋ |
| 56 | 606 | 3.3 | energy+live | ライブ開始時 | move card between zones | 2 | PL!SP-bp5-222-P＋ |
| 57 | 718 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!-bp8-019-L |
| 58 | 762 | 3.0 | energy+live | ライブ成功時 | move card between zones | 1 | PL!HS-bp1-023-L |
| 59 | 778 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-018-L |
| 60 | 781 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!HS-bp5-021-L |
| 61 | 861 | 3.0 | score_mod+live | ライブ開始時 | modify live score | 1 | PL!N-bp1-029-L |
| 62 | 868 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!N-bp3-031-L |
| 63 | 876 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!N-bp4-027-L |
| 64 | 945 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!S-bp2-022-L |
| 65 | 952 | 3.0 | score_mod+live | ライブ開始時 | sequential compound effect | 1 | PL!S-bp3-025-L |
| 66 | 960 | 3.0 | score_mod+live | ライブ成功時 | sequential compound effect | 1 | PL!S-bp5-020-L |
| 67 | 969 | 3.0 | score_mod+live | ライブ開始時 | choice | 1 | PL!S-bp6-020-L |
| 68 | 1019 | 3.0 | reveal | 自動 | gain heart/blade/score resource | 1 | PL!SP-PR-024-PR |
| 69 | 1039 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-bp5-025-L |
| 70 | 1075 | 3.0 | score_mod+live | ライブ成功時 | modify live score | 1 | PL!SP-pb2-046-L |
| 71 | 75 | 2.6 | waitroom_write | 常時 | restriction | 4 | PL!HS-bp6-006-P |
| 72 | 76 | 2.6 | -+live | ライブ成功時 | sequential compound effect | 4 | PL!HS-bp6-006-P |
| 73 | 132 | 2.6 | waitroom_write | 登場 | draw | 4 | PL!S-bp3-003-P |
| 74 | 142 | 2.6 | -+live | ライブ開始時 | sequential compound effect | 4 | PL!S-bp6-004-P |
| 75 | 151 | 2.6 | waitroom_write | 登場 | conditional_on_result | 4 | PL!S-bp7-007-P |
| 76 | 170 | 2.6 | -+live | ライブ開始時登場 | choice | 4 | PL!SP-bp5-001-AR |
| 77 | 190 | 2.4 | waitroom_write | 自動 | gain heart/blade/score resource | 3 | PL!-PR-025-PR |
| 78 | 192 | 2.4 | -+live | ライブ開始時 | change active/wait state | 3 | PL!-bp3-001-P |
| 79 | 196 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp4-002-P |
| 80 | 200 | 2.4 | -+live | ライブ開始時 | draw | 3 | PL!-bp5-006-AR |
| 81 | 203 | 2.4 | waitroom_write | 起動 | move card between zones | 3 | PL!-bp5-009-AR |
| 82 | 220 | 2.4 | waitroom_write | 起動 | sequential compound effect | 3 | PL!N-bp5-003-AR |
| 83 | 223 | 2.4 | -+live | ライブ成功時 | change active/wait state | 3 | PL!N-bp5-006-AR |
| 84 | 299 | 2.2 | waitroom_write | 登場 | look at / select from deck | 2 | PL!-bp5-222-P＋ |
| 85 | 309 | 2.2 | waitroom_write | 自動 | conditional_on_optional | 2 | PL!-bp8-002-P |
| 86 | 337 | 2.2 | waitroom_write | 登場 | sequential compound effect | 2 | PL!-pb1-017-P＋ |
| 87 | 347 | 2.2 | -+live | ライブ開始時 | conditional_on_result | 2 | PL!-pb2-003-PP |
| 88 | 427 | 2.2 | -+live | ライブ開始時登場 | change active/wait state | 2 | PL!HS-pb1-010-P＋ |
| 89 | 457 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!N-bp4-003-P |
| 90 | 462 | 2.2 | waitroom_write | 起動 | move card between zones | 2 | PL!N-bp5-014-N |
| 91 | 464 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-002-P |
| 92 | 468 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-bp7-009-P |
| 93 | 488 | 2.2 | waitroom_write | 登場 | move card between zones | 2 | PL!N-pb1-001-P＋ |
| 94 | 492 | 2.2 | waitroom_write | 起動 | sequential compound effect | 2 | PL!N-pb1-003-P＋ |
| 95 | 522 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!N-sd2-025-P |
| 96 | 532 | 2.2 | -+live | ライブ開始時 | gain heart/blade/score resource | 2 | PL!S-bp2-023-L |
| 97 | 577 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp1-024-L |
| 98 | 578 | 2.2 | -+live | ライブ成功時 | draw | 2 | PL!SP-bp1-024-L |
| 99 | 593 | 2.2 | waitroom_write | 自動 | move card between zones | 2 | PL!SP-bp4-007-P |
| 100 | 597 | 2.2 | -+live | ライブ開始時 | sequential compound effect | 2 | PL!SP-bp4-023-L |
| 101 | 614 | 2.2 | -+live | ライブ開始時 | change active/wait state | 2 | PL!SP-bp7-009-P |
| 102 | 660 | 2.2 | waitroom_write | 自動 | gain heart/blade/score resource | 2 | PL!SP-PR-034-PR |
| 103 | 674 | 2.0 | waitroom_write | 登場 | look at / select from deck | 1 | LL-bp6-001-R＋ |
| 104 | 688 | 2.0 | waitroom_write | 起動 | move card between zones | 1 | PL!-bp4-002-SEC |
| 105 | 698 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!-bp5-024-L |
| 106 | 701 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!-bp6-013-N |
| 107 | 711 | 2.0 | waitroom_write | 常時 | conditional_alternative | 1 | PL!-bp6-024-L |
| 108 | 739 | 2.0 | -+live | ライブ開始時 | sequential compound effect | 1 | PL!-pb2-040-L |
| 109 | 754 | 2.0 | -+live | ライブ成功時 | draw | 1 | PL!HS-PR-028-PR |
| 110 | 756 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!HS-PR-035-PR |
| 111 | 766 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp2-015-N |
| 112 | 780 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!HS-bp5-021-L |
| 113 | 787 | 2.0 | -+live | ライブ開始時登場 | change active/wait state | 1 | PL!HS-bp6-013-R |
| 114 | 788 | 2.0 | waitroom_write | 起動 | sequential compound effect | 1 | PL!HS-bp6-014-R |
| 115 | 792 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-018-N |
| 116 | 793 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!HS-bp6-019-N |
| 117 | 808 | 2.0 | waitroom_write | 自動 | move card between zones | 1 | PL!HS-bp8-014-N |
| 118 | 857 | 2.0 | waitroom_write | 自動 | draw | 1 | PL!N-PR-033-PR |
| 119 | 895 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!N-bp7-020-N |
| 120 | 929 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!N-sd2-006-SD2 |
| 121 | 932 | 2.0 | waitroom_write | 自動 | sequential compound effect | 1 | PL!N-sd2-010-SD2 |
| 122 | 939 | 2.0 | waitroom_write | 登場 | choose_target_player | 1 | PL!S-PR-041-PR |
| 123 | 946 | 2.0 | -+live | ライブ開始時 | gain heart/blade/score resource | 1 | PL!S-bp2-025-L |
| 124 | 951 | 2.0 | -+live | ライブ開始時 | choice | 1 | PL!S-bp3-024-L |
| 125 | 981 | 2.0 | waitroom_write | 登場 | sequential compound effect | 1 | PL!S-bp7-017-N |
| 126 | 986 | 2.0 | -+live | ライブ開始時 | set_heart_type | 1 | PL!S-bp7-024-L |
| 127 | 1010 | 2.0 | waitroom_write | 登場 | move card between zones | 1 | PL!S-sd1-006-SD |
| 128 | 165 | 1.3 | energy | 常時 | gain heart/blade/score resource | 4 | PL!SP-bp4-005-P |
| 129 | 321 | 1.1 | energy | 登場 | change active/wait state | 2 | PL!-pb1-003-P＋ |
| 130 | 412 | 1.1 | energy | 自動 | conditional_on_optional | 2 | PL!HS-pb1-001-P＋ |
| 131 | 466 | 1.1 | energy | 登場 | choice | 2 | PL!N-bp7-005-P |
| 132 | 504 | 1.1 | energy | 自動 | move card between zones | 2 | PL!N-pb1-012-P＋ |
| 133 | 596 | 1.1 | energy | 常時 | gain heart/blade/score resource | 2 | PL!SP-bp4-021-N |
| 134 | 1065 | 1.0 | energy | 自動 | change active/wait state | 1 | PL!SP-pb2-028-N |
| 135 | 74 | 0.0 | - | 常時 | modify_cost | 4 | PL!HS-bp6-006-P |
| 136 | 109 | 0.0 | - | 起動 | sequential compound effect | 4 | PL!N-bp7-006-P |
| 137 | 136 | 0.0 | - | 常時 | modify_cost | 4 | PL!S-bp5-001-AR |
| 138 | 216 | 0.0 | - | 常時 | gain heart/blade/score resource | 3 | PL!HS-bp5-007-AR |
| 139 | 333 | 0.0 | - | 常時 | modify_cost | 2 | PL!-pb1-014-P＋ |
| 140 | 493 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-004-P＋ |
| 141 | 495 | 0.0 | - | 自動 | draw | 2 | PL!N-pb1-005-P＋ |
| 142 | 497 | 0.0 | - | 常時 | gain heart/blade/score resource | 2 | PL!N-pb1-007-P＋ |
| 143 | 498 | 0.0 | - | 常時 | modify_cost | 2 | PL!N-pb1-008-P＋ |
| 144 | 533 | 0.0 | - | 常時 | restriction | 2 | PL!S-bp2-024-L |
| 145 | 573 | 0.0 | - | 登場 | sequential compound effect | 2 | PL!SP-bp1-008-P |
| 146 | 700 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!-bp6-012-N |
| 147 | 705 | 0.0 | - | 常時 | modify_cost | 1 | PL!-bp6-019-L |
| 148 | 709 | 0.0 | - | 常時 | modify_required_hearts | 1 | PL!-bp6-022-L |
| 149 | 740 | 0.0 | - | 常時 | count_as_multiple | 1 | PL!-pb2-041-L |
| 150 | 775 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!HS-bp5-014-N |
| 151 | 843 | 0.0 | - | 常時 | gain heart/blade/score resource | 1 | PL!HS-sd1-004-SD |
| 152 | 853 | 0.0 | - | 自動 | draw | 1 | PL!N-PR-025-PR |
| 153 | 891 | 0.0 | - | 登場 | draw | 1 | PL!N-bp7-013-N |
| 154 | 966 | 0.0 | - | 登場 | gain heart/blade/score resource | 1 | PL!S-bp6-013-N |
| 155 | 1044 | 0.0 | - | 自動 | gain heart/blade/score resource | 1 | PL!SP-bp7-014-N |

