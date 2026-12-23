# Every ability sweep - weirdest to least

Full ranking of all 1,143 unique abilities in `cards/abilities.json` by structural
oddity: any-number chains, per-unit payoffs, dynamic counts, under-member moves,
choices, deferred/conditional gates, repeats, baton-touch, distinct, state filters,
looks, select_number, gained abilities, restrictions, tree depth and action variety.

Status: `DONE(prior)` = closed in the first 20-card sweep (`docs/WEIRDEST_CARDS_SWEEP.md`);
`DONE` = verified in this sweep; `FAULT` = defect found and fixed; `OPEN` = not yet swept.
Test column: Y = a test FILE is named after the card (dedicated); W = only the set_number tail appears in file names; N = none.

Generated from `cards/abilities.json` (1143 abilities).

| Rank | Score | Ability (first card) | Cards | Features | Test | Status |
|---|---|---|---|---|---|---|
| 1 | 33 | PL!-bp6-006-P | 4 | any_number,choice,conditional d4 | Y | DONE |
| 2 | 33 | PL!-pb1-007-P＋ | 2 | per_unit,dynamic_count,exclude_self,conditional d3 | Y | DONE |
| 3 | 31 | PL!SP-pb2-000-DUO | 2 | per_unit,dynamic_count,conditional,baton_touch d3 | Y | DONE |
| 4 | 31 | PL!S-bp6-021-L | 1 | per_unit,dynamic_count,conditional,optional d3 | N | DONE |
| 5 | 28 | PL!N-bp3-025-L | 1 | per_unit,under_member,conditional,optional d2 | Y | DONE(prior) |
| 6 | 27 | PL!HS-pb1-005-P＋ | 2 | dynamic_count,conditional,select_number d4 | Y | DONE |
| 7 | 27 | PL!N-bp3-028-L | 2 | per_unit,conditional,look d4 | N | DONE |
| 8 | 27 | PL!S-pb2-017-P＋ | 2 | exclude_self,choice,conditional,gain_ability d4 | W | FAULT - GAINED-AUTO-DEAD fixed |
| 9 | 26 | PL!-bp6-003-P | 4 | under_member,choice,conditional,optional d3 | Y | DONE(prior) |
| 10 | 24 | PL!S-bp2-008-P | 4 | dynamic_count,conditional,distinct,gain_ability d4 | N | DONE |
| 11 | 24 | PL!-pb2-016-P＋ | 2 | per_unit,choice d3 | Y | DONE |
| 12 | 24 | PL!N-pb1-004-P＋ | 2 | dynamic_count,exclude_self,conditional d3 | W | DONE |
| 13 | 24 | PL!S-bp6-020-L | 1 | choice,conditional,baton_touch,gain_ability d3 | N | FAULT - BATON-FILTER-UNREAD fixed |
| 14 | 24 | PL!S-pb2-041-L | 1 | per_unit,conditional,optional d3 | W | DONE |
| 15 | 23 | PL!-pb2-017-P＋ | 2 | per_unit,under_member,optional d2 | Y | DONE(prior) |
| 16 | 23 | PL!N-bp7-005-P | 2 | under_member,choice,conditional,distinct d2 | Y | DONE(prior) |
| 17 | 23 | PL!S-bp2-004-P | 2 | dynamic_count,conditional,optional d3 | N | DONE |
| 18 | 23 | PL!S-sd1-020-SD | 2 | per_unit,dynamic_count d3 | W | DONE |
| 19 | 22 | PL!N-bp5-003-AR | 3 | dynamic_count,conditional,optional d3 | W | DONE |
| 20 | 22 | PL!-pb2-018-P＋ | 2 | per_unit,conditional,optional d2 | Y | DONE |
| 21 | 22 | LL-bp2-001-R＋ | 1 | per_unit,exclude_self,conditional d2 | N | DONE(prior) |
| 22 | 22 | PL!S-bp3-020-L | 1 | dynamic_count,conditional,optional d3 | W | DONE |
| 23 | 22 | PL!S-bp3-020-SRL | 1 | dynamic_count,conditional,optional d3 | W | DONE |
| 24 | 22 | PL!SP-pb2-048-L | 1 | per_unit,conditional,distinct d3 | N | DONE |
| 25 | 21 | PL!-bp8-009-P | 4 | per_unit,under_member d3 | W | DONE |
| 26 | 21 | PL!N-bp5-012-AR | 4 | dynamic_count,under_member,conditional d2 | Y | DONE(prior) |
| 27 | 21 | PL!SP-bp5-009-AR | 3 | conditional,optional,repeat d4 | W | DONE |
| 28 | 21 | PL!S-pb2-015-P＋ | 2 | per_unit,exclude_self,look d2 | W | DONE |
| 29 | 21 | PL!HS-bp6-027-L | 1 | dynamic_count,conditional,optional d3 | N | DONE |
| 30 | 20 | PL!HS-bp1-006-P | 4 | exclude_self,choice,conditional d2 | W | DONE - 4 new tests |
| 31 | 20 | PL!N-bp3-001-P | 4 | under_member,conditional,optional d3 | W | DONE |
| 32 | 20 | PL!N-PR-003-PR | 3 | exclude_self,conditional,optional,look d3 | N | DONE - 3 new tests |
| 33 | 20 | PL!-pb1-029-L | 2 | any_number,conditional d3 | Y | DONE - 3 new tests |
| 34 | 20 | PL!HS-PR-036-PR | 2 | dynamic_count,conditional,optional d3 | Y | DONE |
| 35 | 20 | PL!HS-pb1-002-P＋ | 2 | per_unit,under_member d2 | W | DONE |
| 36 | 20 | PL!S-bp2-001-P | 2 | any_number,conditional d3 | N | DONE - 3 new tests |
| 37 | 20 | PL!S-pb1-002-P＋ | 2 | conditional,optional,gain_ability d4 | W | DONE |
| 38 | 20 | PL!S-pb2-001-PP | 2 | per_unit,under_member d2 | W | DONE(prior) |
| 39 | 20 | PL!N-bp5-029-L | 1 | dynamic_count,conditional d3 | N | DONE |
| 40 | 20 | PL!N-bp8-028-L | 1 | per_unit,conditional d3 | N | DONE |
| 41 | 20 | PL!S-PR-044-PR | 1 | dynamic_count,conditional,optional d3 | N | DONE |
| 42 | 19 | PL!N-bp7-003-P | 4 | per_unit,under_member,distinct | W | DONE |
| 43 | 19 | PL!S-pb2-010-P＋ | 2 | per_unit,exclude_self d2 | W | DONE |
| 44 | 19 | PL!SP-pb2-005-PP | 2 | under_member,conditional,baton_touch d3 | Y | DONE |
| 45 | 19 | PL!HS-bp2-019-L | 1 | choice,conditional,optional d3 | N | DONE - 4 new tests |
| 46 | 19 | PL!N-bp7-029-L | 1 | under_member,conditional,optional d3 | Y | DONE |
| 47 | 18 | PL!N-bp8-001-P | 4 | under_member,conditional,optional d2 | W | DONE |
| 48 | 18 | PL!S-bp7-003-P | 4 | exclude_self,choice,restriction d2 | Y | DONE |
| 49 | 18 | PL!HS-pb1-006-P＋ | 2 | exclude_self,conditional,optional d3 | W | DONE (same card as 30) |
| 50 | 18 | PL!S-bp3-002-P | 2 | dynamic_count,conditional,optional d2 | W | DONE - 3 new tests |
| 51 | 18 | PL!S-pb2-004-PP | 2 | dynamic_count,look d4 | W | DONE |
| 52 | 18 | PL!SP-pb2-001-PP | 2 | choice,optional,look d3 | W | DONE |
| 53 | 18 | PL!HS-sd1-002-SD | 1 | conditional,optional,look d3 | W | DONE - 3 new tests |
| 54 | 18 | PL!N-bp3-013-N | 1 | under_member,conditional,optional d2 | N | DONE |
| 55 | 17 | PL!HS-bp6-006-P | 4 | per_unit,conditional d2 | W | DONE |
| 56 | 17 | PL!N-bp7-007-P | 4 | per_unit,under_member | W | DONE |
| 57 | 17 | PL!N-bp8-005-P | 4 | per_unit,conditional d2 | W | DONE |
| 58 | 17 | PL!SP-bp7-003-P | 4 | per_unit,under_member | W | DONE |
| 59 | 17 | PL!N-bp5-011-AR | 3 | choice,conditional,distinct d3 | W | DONE |
| 60 | 17 | PL!-bp5-020-L | 2 | per_unit,conditional d2 | N | DONE |
| 61 | 17 | PL!-pb2-000-DUO | 2 | conditional,baton_touch,gain_ability d3 | Y | DONE |
| 62 | 17 | PL!-pb2-004-PP | 2 | per_unit,conditional d2 | Y | DONE |
| 63 | 17 | PL!-pb2-011-P＋ | 2 | per_unit,under_member | Y | DONE |
| 64 | 17 | PL!HS-bp8-006-P | 2 | choice,look d3 | N | DONE |
| 65 | 17 | PL!N-bp7-008-P | 2 | per_unit,optional d2 | Y | DONE |
| 66 | 17 | PL!N-bp7-019-N | 2 | under_member,conditional,baton_touch d3 | W | DONE |
| 67 | 17 | PL!N-pb1-011-P＋ | 2 | per_unit,under_member | N | DONE |
| 68 | 17 | PL!S-pb2-001-PP | 2 | under_member,conditional,optional d3 | W | DONE(prior) |
| 69 | 17 | PL!SP-bp2-025-L | 2 | dynamic_count,conditional,distinct d2 | Y | FAULT - COND-DISTINCT-CHARACTERS fixed, 4 tests |
| 70 | 17 | PL!SP-bp4-006-P | 2 | dynamic_count,conditional,distinct d2 | N | DONE |
| 71 | 17 | PL!SP-bp7-001-P | 2 | under_member,conditional,baton_touch d3 | N | DONE |
| 72 | 17 | PL!SP-pb1-008-P＋ | 2 | exclude_self,conditional d4 | N | DONE |
| 73 | 17 | PL!SP-pb2-006-PP | 2 | per_unit,under_member | Y | DONE |
| 74 | 17 | PL!SP-pb2-011-PP | 2 | choice,conditional d3 | W | FAULT - POSITION_FALLBACK_IGNORES_DIRECTION fixed, 3 tests |
| 75 | 17 | PL!-bp5-024-L | 1 | choice,conditional d3 | N | DONE |
| 76 | 17 | PL!N-PR-025-PR | 1 | exclude_self,conditional,baton_touch d4 | Y | DONE |
| 77 | 17 | PL!N-bp8-019-N | 1 | choice,conditional d4 | W | DONE |
| 78 | 17 | PL!S-cl1-010-CL | 1 | per_unit d4 | W | DONE |
| 79 | 17 | PL!S-sd1-001-SD | 1 | per_unit,conditional d2 | Y | DONE |
| 80 | 16 | PL!N-bp7-006-P | 4 | choice,conditional d3 | W | DONE |
| 81 | 16 | PL!-bp3-022-L | 3 | per_unit d3 | N | DONE - all sub-defects fixed (REVEAL-BOTH-SCOPE incl.), 3 tests |
| 82 | 16 | PL!-bp5-111-P＋ | 2 | per_unit,exclude_self | W | DONE |
| 83 | 16 | PL!-bp8-024-L | 2 | per_unit,distinct d2 | N | DONE |
| 84 | 16 | PL!HS-bp2-006-P | 2 | per_unit,exclude_self | N | DONE |
| 85 | 16 | PL!N-bp3-011-P | 2 | exclude_self,conditional d4 | N | DONE |
| 86 | 16 | PL!-bp8-025-L | 1 | exclude_self,conditional d4 | N | DONE |
| 87 | 16 | PL!-pb2-037-L | 1 | dynamic_count,conditional d3 | Y | DONE |
| 88 | 16 | PL!HS-bp5-019-L | 1 | per_unit,exclude_self | W | DONE |
| 89 | 16 | PL!N-bp8-022-N | 1 | per_unit,exclude_self | N | DONE |
| 90 | 16 | PL!N-bp8-027-L | 1 | under_member,choice d2 | Y | DONE(prior) |
| 91 | 16 | PL!S-bp7-025-L | 1 | choice,restriction d3 | Y | DONE |
| 92 | 16 | PL!S-cl1-013-CL | 1 | per_unit d3 | W | DONE |
| 93 | 16 | PL!SP-bp5-013-N | 1 | choice,optional,look d3 | W | DONE |
| 94 | 15 | PL!-bp5-001-AR | 4 | dynamic_count,look d3 | W | DONE |
| 95 | 15 | PL!HS-bp1-003-P | 4 | conditional,distinct,gain_ability d4 | W | DONE |
| 96 | 15 | PL!HS-bp6-001-P | 4 | dynamic_count,look d3 | W | DONE |
| 97 | 15 | PL!N-bp3-009-P | 4 | conditional,gain_ability d3 | N | DONE |
| 98 | 15 | PL!N-bp7-003-P | 4 | under_member,conditional d2 | W | DONE |
| 99 | 15 | PL!N-bp7-007-P | 4 | dynamic_count,conditional d2 | W | DONE |
| 100 | 15 | PL!S-bp6-009-P | 4 | dynamic_count,conditional d2 | Y | DONE |
| 101 | 15 | PL!SP-bp2-001-P | 4 | conditional,optional,restriction d2 | N | DONE |
| 102 | 15 | PL!SP-bp5-003-AR | 4 | any_number d2 | W | DONE |
| 103 | 15 | PL!-bp5-007-AR | 3 | conditional,baton_touch d5 | W | DONE |
| 104 | 15 | PL!S-bp3-024-L | 3 | choice,conditional d2 | N | DONE |
| 105 | 15 | PL!S-bp5-004-AR | 3 | exclude_self,choice d2 | Y | DONE |
| 106 | 15 | PL!-PR-015-PR | 2 | conditional,optional,baton_touch d4 | W | DONE |
| 107 | 15 | PL!-bp5-021-L | 2 | conditional,distinct d4 | W | DONE |
| 108 | 15 | PL!-pb2-001-PP | 2 | conditional,gain_ability d3 | Y | DONE |
| 109 | 15 | PL!-pb2-011-P＋ | 2 | under_member,conditional d4 | Y | DONE |
| 110 | 15 | PL!-pb2-015-P＋ | 2 | choice,conditional d3 | Y | DONE |
| 111 | 15 | PL!HS-PR-039-PR | 2 | dynamic_count,look d3 | Y | DONE |
| 112 | 15 | PL!HS-bp8-003-P | 2 | dynamic_count,conditional d2 | Y | DONE |
| 113 | 15 | PL!HS-pb1-001-P＋ | 2 | exclude_self,conditional d3 | W | DONE |
| 114 | 15 | PL!N-bp1-026-L | 2 | dynamic_count,conditional d2 | N | DONE |
| 115 | 15 | PL!N-bp3-002-P | 2 | exclude_self,choice d2 | W | DONE |
| 116 | 15 | PL!S-bp5-019-L | 2 | dynamic_count,conditional d2 | Y | DONE |
| 117 | 15 | PL!S-pb1-006-P＋ | 2 | conditional,optional d3 | W | DONE |
| 118 | 15 | PL!S-pb2-003-PP | 2 | conditional,distinct d4 | W | DONE |
| 119 | 15 | PL!S-pb2-011-P＋ | 2 | dynamic_count,conditional d2 | W | DONE |
| 120 | 15 | PL!SP-bp1-001-P | 2 | exclude_self,conditional,restriction d2 | W | DONE |
| 121 | 15 | PL!SP-bp2-008-P | 2 | exclude_self,conditional d3 | N | DONE |
| 122 | 15 | PL!SP-pb2-002-PP | 2 | exclude_self,choice d2 | W | DONE |
| 123 | 15 | PL!SP-pb2-006-PP | 2 | under_member,conditional d4 | Y | DONE |
| 124 | 15 | LL-bp8-001-R＋ | 1 | under_member,optional,look d2 | Y | DONE |
| 125 | 15 | PL!HS-bp2-012-N | 1 | conditional,optional,look d3 | N | DONE |
| 126 | 15 | PL!HS-bp2-013-N | 1 | conditional,optional,look d3 | N | DONE |
| 127 | 15 | PL!HS-bp5-022-L | 1 | choice,conditional d2 | N | DONE |
| 128 | 15 | PL!HS-cl1-011-CL | 1 | choice,conditional d3 | W | DONE |
| 129 | 15 | PL!HS-cl1-012-CL | 1 | dynamic_count,conditional d2 | Y | DONE |
| 130 | 15 | PL!N-bp7-027-L | 1 | exclude_self,conditional d3 | W | DONE |
| 131 | 15 | PL!S-cl1-011-CL | 1 | dynamic_count,conditional d2 | W | DONE |
| 132 | 14 | PL!-bp3-011-N | 5 | per_unit d2 | N | DONE |
| 133 | 14 | PL!-bp3-004-P | 4 | per_unit d2 | W | DONE |
| 134 | 14 | PL!-bp5-003-AR | 4 | conditional,look d3 | W | DONE |
| 135 | 14 | PL!N-bp3-008-P | 4 | exclude_self,conditional d2 | W | DONE |
| 136 | 14 | PL!N-bp5-001-AR | 4 | conditional,gain_ability d3 | W | DONE |
| 137 | 14 | PL!S-bp3-006-P | 4 | exclude_self,conditional d3 | W | DONE |
| 138 | 14 | PL!S-bp7-007-P | 4 | per_unit d2 | Y | DONE |
| 139 | 14 | PL!SP-bp5-002-AR | 4 | conditional d4 | W | DONE |
| 140 | 14 | PL!SP-bp7-005-P | 4 | conditional,restriction d4 | W | DONE |
| 141 | 14 | PL!-bp4-006-P | 2 | conditional,optional,look d2 | N | DONE |
| 142 | 14 | PL!-bp5-022-L | 2 | per_unit d2 | N | DONE |
| 143 | 14 | PL!-bp8-021-L | 2 | conditional,optional,look d2 | N | DONE |
| 144 | 14 | PL!-pb1-013-P＋ | 2 | conditional,gain_ability d3 | W | DONE |
| 145 | 14 | PL!-pb1-017-P＋ | 2 | conditional,baton_touch d4 | W | DONE |
| 146 | 14 | PL!-pb2-007-PP | 2 | per_unit d2 | Y | DONE |
| 147 | 14 | PL!HS-bp8-021-L | 2 | conditional,restriction d3 | N | DONE |
| 148 | 14 | PL!N-bp7-001-P | 2 | under_member,conditional d3 | N | DONE |
| 149 | 14 | PL!N-bp8-007-P | 2 | per_unit d2 | N | DONE |
| 150 | 14 | PL!-bp5-011-N | 1 | per_unit d2 | W | DONE |
| 151 | 14 | PL!HS-bp8-023-L | 1 | per_unit d2 | N | DONE |
| 152 | 14 | PL!N-PR-036-PR | 1 | exclude_self,conditional d3 | Y | DONE |
| 153 | 14 | PL!N-bp4-026-L | 1 | conditional,optional d4 | N | DONE |
| 154 | 14 | PL!N-bp4-027-L | 1 | per_unit d2 | Y | DONE |
| 155 | 14 | PL!N-bp8-029-L | 1 | per_unit d2 | N | DONE |
| 156 | 14 | PL!S-bp7-023-L | 1 | conditional,optional d3 | Y | DONE |
| 157 | 14 | PL!S-cl1-012-CL | 1 | per_unit d2 | W | DONE |
| 158 | 14 | PL!SP-bp7-012-N | 1 | conditional,optional d3 | N | DONE |
| 159 | 13 | PL!HS-bp6-001-P | 4 | dynamic_count,optional d2 | W | DONE |
| 160 | 13 | PL!HS-bp8-004-P | 4 | conditional,baton_touch d4 | N | DONE |
| 161 | 13 | PL!HS-bp8-008-P | 4 | exclude_self,conditional d2 | N | DONE |
| 162 | 13 | PL!N-bp4-004-P | 4 | dynamic_count d3 | Y | DONE(prior) |
| 163 | 13 | PL!N-bp5-005-AR | 4 | conditional,baton_touch d3 | W | DONE |
| 164 | 13 | PL!S-bp6-004-P | 4 | conditional,optional d2 | Y | DONE |
| 165 | 13 | PL!SP-bp4-004-P | 4 | conditional,baton_touch d3 | W | DONE |
| 166 | 13 | PL!SP-bp7-003-P | 4 | under_member,conditional d2 | W | DONE - 3 new tests |
| 167 | 13 | PL!-PR-005-PR | 3 | choice d3 | W | DONE |
| 168 | 13 | PL!-pb1-004-P＋ | 2 | conditional,gain_ability d3 | W | DONE |
| 169 | 13 | PL!HS-pb1-003-P＋ | 2 | dynamic_count d3 | W | DONE(prior) |
| 170 | 13 | PL!N-bp7-026-L | 2 | dynamic_count d3 | Y | DONE(prior) |
| 171 | 13 | PL!N-pb1-002-P＋ | 2 | under_member,conditional d2 | W | DONE |
| 172 | 13 | PL!N-pb1-012-P＋ | 2 | exclude_self,conditional d3 | W | DONE |
| 173 | 13 | PL!N-pb1-014-P＋ | 2 | conditional,baton_touch d3 | N | DONE |
| 174 | 13 | PL!N-pb1-019-P＋ | 2 | conditional,baton_touch d3 | N | DONE |
| 175 | 13 | PL!N-pb1-020-P＋ | 2 | conditional,baton_touch d3 | W | DONE |
| 176 | 13 | PL!N-pb1-022-P＋ | 2 | conditional,baton_touch d3 | N | DONE |
| 177 | 13 | PL!S-bp6-003-P | 2 | exclude_self,conditional d2 | W | DONE - 3 new tests |
| 178 | 13 | PL!S-bp7-004-P | 2 | conditional,baton_touch d3 | N | DONE |
| 179 | 13 | PL!SP-bp7-001-P | 2 | under_member,conditional d2 | N | DONE |
| 180 | 13 | PL!SP-bp7-023-L | 2 | dynamic_count,optional d2 | Y | DONE |
| 181 | 13 | PL!-pb2-039-L | 1 | per_unit,distinct | Y | DONE |
| 182 | 13 | PL!HS-PR-035-PR | 1 | conditional,optional d2 | N | DONE |
| 183 | 13 | PL!HS-bp2-020-L | 1 | per_unit,distinct | N | DONE |
| 184 | 13 | PL!HS-bp6-018-N | 1 | conditional,optional d3 | N | DONE |
| 185 | 13 | PL!HS-bp6-029-L | 1 | conditional,look d3 | N | DONE |
| 186 | 13 | PL!HS-bp6-031-L | 1 | conditional,optional d3 | N | FAULT - OPTIONAL-ALL-MOVE fixed, 3 tests |
| 187 | 13 | PL!S-PR-045-PR | 1 | conditional,baton_touch d3 | Y | DONE |
| 188 | 13 | PL!S-bp7-012-N | 1 | conditional,optional d3 | N | DONE |
| 189 | 13 | PL!SP-PR-033-PR | 1 | dynamic_count,optional d2 | W | DONE |
| 190 | 13 | PL!SP-bp5-014-N | 1 | exclude_self,conditional d3 | N | DONE |
| 191 | 13 | PL!SP-sd2-020-SD2 | 1 | exclude_self,conditional d2 | N | DONE |
| 192 | 12 | PL!-bp4-005-P | 4 | exclude_self,conditional d2 | W | DONE |
| 193 | 12 | PL!HS-bp2-005-P | 4 | exclude_self,conditional d2 | W | DONE |
| 194 | 12 | PL!HS-bp2-007-P | 4 | conditional,baton_touch d4 | N | DONE |
| 195 | 12 | PL!HS-bp8-004-P | 4 | conditional,gain_ability d2 | N | DONE |
| 196 | 12 | PL!N-bp3-005-P | 4 | conditional,gain_ability d3 | N | DONE |
| 197 | 12 | PL!N-bp8-004-P | 4 | choice d3 | N | DONE |
| 198 | 12 | PL!SP-bp2-010-P | 4 | exclude_self,conditional d2 | N | DONE |
| 199 | 12 | PL!SP-bp4-005-P | 4 | conditional,baton_touch d4 | W | DONE |
| 200 | 12 | PL!HS-bp5-005-AR | 3 | conditional d3 | W | DONE |
| 201 | 12 | PL!HS-bp5-007-AR | 3 | exclude_self,conditional d2 | W | DONE |
| 202 | 12 | PL!N-bp5-002-AR | 3 | exclude_self,conditional d2 | W | DONE |
| 203 | 12 | PL!N-bp5-006-AR | 3 | exclude_self,conditional d2 | W | DONE |
| 204 | 12 | PL!-bp4-007-P | 2 | conditional,gain_ability d3 | W | DONE |
| 205 | 12 | PL!-pb2-003-PP | 2 | conditional,restriction d2 | Y | DONE |
| 206 | 12 | PL!HS-bp2-008-P | 2 | conditional,baton_touch d4 | N | DONE |
| 207 | 12 | PL!HS-bp2-009-P | 2 | conditional,baton_touch d4 | N | DONE |
| 208 | 12 | PL!HS-bp6-002-P | 2 | exclude_self,conditional d2 | N | DONE |
| 209 | 12 | PL!HS-bp6-003-P | 2 | conditional,optional d2 | W | DONE |
| 210 | 12 | PL!HS-bp8-005-P | 2 | exclude_self,conditional d2 | W | DONE |
| 211 | 12 | PL!HS-pb1-015-P＋ | 2 | exclude_self,conditional d2 | W | DONE |
| 212 | 12 | PL!N-bp1-004-P | 2 | exclude_self,conditional d2 | W | DONE - 3 new tests |
| 213 | 12 | PL!N-pb1-001-P＋ | 2 | exclude_self,conditional d2 | W | DONE |
| 214 | 12 | PL!N-sd2-007-P | 2 | conditional d5 | Y | DONE |
| 215 | 12 | PL!S-bp2-002-P | 2 | conditional,optional d3 | W | DONE - 3 new tests |
| 216 | 12 | PL!S-bp3-021-L | 2 | conditional,optional d2 | Y | DONE |
| 217 | 12 | PL!S-bp6-007-P | 2 | conditional,gain_ability d3 | Y | DONE |
| 218 | 12 | PL!S-bp7-008-P | 2 | conditional,optional d3 | W | DONE |
| 219 | 12 | PL!S-pb2-014-P＋ | 2 | exclude_self,conditional d2 | W | DONE |
| 220 | 12 | PL!SP-bp2-011-P | 2 | conditional,distinct d3 | N | DONE |
| 221 | 12 | PL!SP-bp7-004-P | 2 | conditional,optional d2 | N | DONE - 3 new tests |
| 222 | 12 | PL!SP-pb1-009-P＋ | 2 | exclude_self,conditional d2 | W | DONE |
| 223 | 12 | PL!SP-pb1-023-L | 2 | conditional,distinct d3 | N | DONE |
| 224 | 12 | PL!SP-pb2-020-P＋ | 2 | conditional,optional d2 | W | DONE |
| 225 | 12 | PL!-PR-022-PR | 1 | conditional d4 | Y | DONE |
| 226 | 12 | PL!-bp4-014-N | 1 | exclude_self,conditional d2 | Y | DONE |
| 227 | 12 | PL!-bp6-020-L | 1 | exclude_self,conditional d2 | N | DONE |
| 228 | 12 | PL!-bp8-017-N | 1 | optional,look d3 | N | DONE |
| 229 | 12 | PL!HS-bp6-012-R | 1 | exclude_self,conditional d2 | N | DONE |
| 230 | 12 | PL!HS-bp6-017-N | 1 | conditional,optional d3 | N | DONE |
| 231 | 12 | PL!HS-bp8-011-N | 1 | conditional,baton_touch d4 | N | DONE |
| 232 | 12 | PL!HS-bp8-014-N | 1 | exclude_self,conditional d2 | N | DONE |
| 233 | 12 | PL!HS-pb1-020-N | 1 | conditional,optional d3 | W | DONE |
| 234 | 12 | PL!N-bp7-022-N | 1 | conditional d4 | N | DONE |
| 235 | 12 | PL!N-sd2-010-SD2 | 1 | conditional d3 | N | DONE |
| 236 | 12 | PL!S-bp6-016-N | 1 | conditional,look d3 | W | DONE |
| 237 | 12 | PL!S-pb2-039-L | 1 | conditional,distinct d3 | W | DONE |
| 238 | 12 | PL!S-sd1-004-SD | 1 | conditional,optional d2 | W | DONE |
| 239 | 12 | PL!SP-bp5-027-L | 1 | conditional,optional d2 | Y | DONE |
| 240 | 11 | PL!-bp3-004-P | 4 | conditional,optional d2 | W | DONE |
| 241 | 11 | PL!-bp8-005-P | 4 | conditional d4 | W | DONE |
| 242 | 11 | PL!HS-bp1-004-P | 4 | per_unit | W | DONE |
| 243 | 11 | PL!HS-bp5-003-AR | 4 | conditional,optional d3 | W | DONE |
| 244 | 11 | PL!N-bp4-010-P | 4 | conditional,optional d2 | Y | DONE |
| 245 | 11 | PL!N-bp4-011-P | 4 | conditional,distinct d3 | N | DONE |
| 246 | 11 | PL!S-bp3-003-P | 4 | per_unit | Y | DONE(prior) |
| 247 | 11 | PL!S-bp5-001-AR | 4 | conditional,baton_touch d3 | W | DONE |
| 248 | 11 | PL!S-bp6-002-P | 4 | conditional,optional d3 | N | DONE |
| 249 | 11 | PL!S-bp7-007-P | 4 | conditional,optional d2 | Y | DONE |
| 250 | 11 | PL!SP-bp1-003-P | 4 | conditional,gain_ability d2 | W | DONE |
| 251 | 11 | PL!SP-bp2-006-P | 4 | conditional,baton_touch d3 | N | DONE |
| 252 | 11 | PL!SP-bp2-009-P | 4 | per_unit | N | DONE |
| 253 | 11 | PL!SP-bp5-005-AR | 4 | per_unit | W | DONE |
| 254 | 11 | PL!SP-bp5-005-AR | 4 | conditional d4 | W | DONE |
| 255 | 11 | PL!-PR-025-PR | 3 | conditional,baton_touch d3 | Y | DONE |
| 256 | 11 | PL!HS-bp5-004-AR | 3 | per_unit | W | DONE |
| 257 | 11 | PL!N-bp3-007-P | 3 | under_member d3 | W | DONE |
| 258 | 11 | PL!N-bp5-006-AR | 3 | conditional,restriction d3 | W | DONE |
| 259 | 11 | PL!S-bp5-023-L | 3 | conditional,optional d3 | W | DONE |
| 260 | 11 | PL!SP-pb1-025-L | 3 | per_unit | W | DONE |
| 261 | 11 | PL!-PR-001-PR | 2 | conditional,optional d3 | N | DONE |
| 262 | 11 | PL!-PR-020-PR | 2 | conditional,gain_ability d2 | Y | DONE |
| 263 | 11 | PL!-bp3-002-P | 2 | per_unit | W | DONE |
| 264 | 11 | PL!-bp3-006-P | 2 | per_unit | W | DONE |
| 265 | 11 | PL!-bp5-023-L | 2 | per_unit | W | DONE |
| 266 | 11 | PL!-bp8-002-P | 2 | conditional d3 | N | DONE |
| 267 | 11 | PL!-pb1-002-P＋ | 2 | per_unit | W | DONE |
| 268 | 11 | PL!-pb1-003-P＋ | 2 | per_unit | Y | DONE |
| 269 | 11 | PL!-pb1-008-P＋ | 2 | per_unit | N | DONE(prior) |
| 270 | 11 | PL!-pb2-004-PP | 2 | per_unit | Y | DONE |
| 271 | 11 | PL!-pb2-005-PP | 2 | conditional,gain_ability d2 | Y | DONE |
| 272 | 11 | PL!-pb2-009-PP | 2 | conditional,baton_touch d3 | Y | DONE |
| 273 | 11 | PL!-pb2-010-P＋ | 2 | per_unit | Y | DONE |
| 274 | 11 | PL!-sd1-022-SD | 2 | per_unit | N | DONE - 3 tests |
| 275 | 11 | PL!HS-bp8-002-P | 2 | per_unit | N | DONE |
| 276 | 11 | PL!HS-bp8-002-P | 2 | conditional d3 | N | DONE |
| 277 | 11 | PL!HS-bp8-017-L | 2 | conditional d3 | N | DONE |
| 278 | 11 | PL!HS-pb1-008-P＋ | 2 | conditional,restriction d3 | N | DONE |
| 279 | 11 | PL!HS-pb1-012-P＋ | 2 | conditional d3 | W | DONE |
| 280 | 11 | PL!N-PR-038-PR | 2 | conditional,baton_touch d3 | W | DONE |
| 281 | 11 | PL!N-bp4-002-P | 2 | optional,look d3 | Y | DONE |
| 282 | 11 | PL!N-bp8-025-L | 2 | per_unit | N | DONE |
| 283 | 11 | PL!N-bp8-026-L | 2 | conditional d3 | N | DONE |
| 284 | 11 | PL!N-bp8-031-L | 2 | exclude_self,gain_ability d2 | N | DONE |
| 285 | 11 | PL!N-sd2-027-P | 2 | per_unit | Y | DONE(prior) |
| 286 | 11 | PL!S-bp3-007-P | 2 | conditional d3 | W | DONE |
| 287 | 11 | PL!S-bp6-006-P | 2 | conditional d4 | Y | DONE |
| 288 | 11 | PL!S-pb2-000-DUO | 2 | conditional,baton_touch d3 | W | DONE |
| 289 | 11 | PL!S-pb2-002-PP | 2 | per_unit | Y | DONE(prior) |
| 290 | 11 | PL!SP-pb2-008-PP | 2 | per_unit | W | DONE |
| 291 | 11 | PL!SP-pb2-018-P＋ | 2 | per_unit | W | DONE |
| 292 | 11 | LL-PR-004-PR | 1 | choice d2 | W | DONE |
| 293 | 11 | LL-bp2-001-R＋ | 1 | per_unit | N | DONE(prior) |
| 294 | 11 | LL-bp6-001-R＋ | 1 | per_unit | W | DONE(prior) |
| 295 | 11 | PL!-bp6-024-L | 1 | conditional,optional d2 | N | DONE |
| 296 | 11 | PL!-pb2-025-N | 1 | per_unit | Y | DONE |
| 297 | 11 | PL!-pb2-030-N | 1 | per_unit | Y | DONE |
| 298 | 11 | PL!-sd1-001-SD | 1 | per_unit | W | DONE - 2 new tests |
| 299 | 11 | PL!-sd1-009-SD | 1 | conditional,gain_ability d2 | W | DONE - 3 new tests |
| 300 | 11 | PL!HS-bp6-028-L | 1 | conditional,look d2 | N | DONE |
| 301 | 11 | PL!HS-bp8-020-L | 1 | conditional d3 | N | DONE |
| 302 | 11 | PL!HS-bp8-022-L | 1 | conditional d3 | N | DONE |
| 303 | 11 | PL!HS-sd1-001-SD | 1 | conditional,baton_touch d3 | W | DONE - 2 new tests |
| 304 | 11 | PL!HS-sd1-005-SD | 1 | conditional,baton_touch d3 | N | DONE - 3 new tests |
| 305 | 11 | PL!HS-sd1-020-SD | 1 | per_unit | Y | DONE(prior) |
| 306 | 11 | PL!N-bp1-027-L | 1 | per_unit | N | DONE - 1 new test |
| 307 | 11 | PL!N-bp3-031-L | 1 | per_unit | N | DONE |
| 308 | 11 | PL!N-bp4-018-N | 1 | conditional d4 | W | DONE |
| 309 | 11 | PL!N-bp7-028-L | 1 | conditional d3 | Y | DONE |
| 310 | 11 | PL!N-bp7-031-L | 1 | conditional d3 | N | DONE |
| 311 | 11 | PL!S-PR-041-PR | 1 | conditional d3 | N | DONE |
| 312 | 11 | PL!S-bp3-016-N | 1 | per_unit | N | DONE |
| 313 | 11 | PL!S-bp6-019-L | 1 | conditional d3 | N | DONE |
| 314 | 11 | PL!S-bp7-011-N | 1 | conditional d3 | Y | DONE |
| 315 | 11 | PL!S-bp7-021-L | 1 | conditional d3 | Y | DONE |
| 316 | 11 | PL!S-pb2-020-N | 1 | conditional d3 | W | DONE |
| 317 | 11 | PL!SP-bp4-022-N | 1 | per_unit | W | DONE - cap + payoff fixed, 3 tests |
| 318 | 11 | PL!SP-bp5-025-L | 1 | per_unit | Y | DONE(prior) |
| 319 | 11 | PL!SP-bp7-028-L | 1 | conditional d3 | W | DONE |
| 320 | 11 | PL!SP-pb2-045-L | 1 | per_unit | N | DONE |
| 321 | 11 | PL!SP-sd1-001-SD | 1 | per_unit | W | DONE |
| 322 | 11 | PL!SP-sd1-009-SD | 1 | conditional,look d2 | W | DONE |
| 323 | 10 | PL!N-bp1-003-P | 5 | choice d2 | W | DONE |
| 324 | 10 | PL!-bp6-003-P | 4 | under_member,optional | Y | DONE(prior) |
| 325 | 10 | PL!-bp6-007-P | 4 | conditional d3 | W | DONE |
| 326 | 10 | PL!HS-bp5-001-AR | 4 | conditional d3 | W | DONE |
| 327 | 10 | PL!HS-bp5-002-AR | 4 | conditional,distinct d2 | W | DONE |
| 328 | 10 | PL!HS-bp6-005-P | 4 | conditional d3 | W | DONE |
| 329 | 10 | PL!HS-bp6-005-P | 4 | dynamic_count d2 | W | DONE |
| 330 | 10 | PL!HS-bp8-007-P | 4 | conditional,restriction d2 | N | DONE |
| 331 | 10 | PL!HS-bp8-008-P | 4 | conditional,restriction d2 | N | DONE |
| 332 | 10 | PL!N-bp4-010-P | 4 | conditional d3 | Y | DONE |
| 333 | 10 | PL!N-bp4-011-P | 4 | choice d2 | N | DONE |
| 334 | 10 | PL!N-bp7-011-P | 4 | conditional d3 | Y | DONE |
| 335 | 10 | PL!N-bp8-001-P | 4 | under_member,optional | W | DONE |
| 336 | 10 | PL!SP-bp5-001-AR | 4 | choice d2 | W | DONE |
| 337 | 10 | PL!SP-bp5-004-AR | 4 | conditional d3 | W | DONE |
| 338 | 10 | PL!SP-bp7-003-P | 4 | under_member d2 | W | DONE |
| 339 | 10 | PL!-pb1-031-L | 3 | dynamic_count d2 | N | DONE |
| 340 | 10 | PL!HS-PR-027-PR | 3 | dynamic_count d2 | W | DONE |
| 341 | 10 | PL!HS-bp1-005-P | 3 | dynamic_count d2 | N | DONE(prior) |
| 342 | 10 | PL!S-bp5-003-AR | 3 | dynamic_count d2 | W | DONE(prior) |
| 343 | 10 | PL!S-pb1-019-L | 3 | conditional,restriction d2 | N | DONE |
| 344 | 10 | PL!S-pb1-022-L | 3 | conditional,restriction d2 | N | DONE |
| 345 | 10 | PL!-bp4-020-L | 2 | conditional,optional d2 | W | DONE |
| 346 | 10 | PL!-bp4-021-L | 2 | conditional d3 | Y | DONE |
| 347 | 10 | PL!-bp6-002-P | 2 | optional,look d3 | N | DONE |
| 348 | 10 | PL!-bp8-007-P | 2 | conditional d3 | N | DONE |
| 349 | 10 | PL!-bp8-008-P | 2 | dynamic_count d2 | N | DONE |
| 350 | 10 | PL!-pb1-001-P＋ | 2 | exclude_self d2 | W | DONE |
| 351 | 10 | PL!-pb1-006-P＋ | 2 | conditional d3 | W | DONE |
| 352 | 10 | PL!-pb1-028-L | 2 | conditional d3 | N | DONE |
| 353 | 10 | PL!-pb2-013-P＋ | 2 | conditional d3 | W | DONE |
| 354 | 10 | PL!HS-PR-019-PR | 2 | conditional d3 | N | DONE - 1 test |
| 355 | 10 | PL!HS-PR-021-PR | 2 | conditional d3 | W | DONE - 2 tests |
| 356 | 10 | PL!HS-bp1-008-P | 2 | conditional d3 | N | DONE |
| 357 | 10 | PL!HS-bp8-001-P | 2 | conditional d3 | W | DONE |
| 358 | 10 | PL!HS-bp8-005-P | 2 | conditional,restriction d2 | W | DONE |
| 359 | 10 | PL!N-bp4-006-P | 2 | conditional d3 | N | DONE |
| 360 | 10 | PL!N-bp7-012-P | 2 | choice d2 | N | DONE |
| 361 | 10 | PL!N-bp8-008-P | 2 | conditional d3 | N | DONE |
| 362 | 10 | PL!N-pb1-002-P＋ | 2 | under_member,optional | W | DONE |
| 363 | 10 | PL!N-pb1-009-P＋ | 2 | conditional d3 | W | DONE - 3 tests |
| 364 | 10 | PL!N-pb1-010-P＋ | 2 | choice d2 | Y | DONE |
| 365 | 10 | PL!N-pb1-012-P＋ | 2 | dynamic_count d2 | W | DONE |
| 366 | 10 | PL!S-bp2-021-L | 2 | dynamic_count d2 | W | DONE |
| 367 | 10 | PL!S-bp3-008-P | 2 | conditional d3 | W | DONE |
| 368 | 10 | PL!S-bp3-025-L | 2 | conditional d3 | W | DONE |
| 369 | 10 | PL!S-bp7-006-P | 2 | conditional d3 | W | DONE |
| 370 | 10 | PL!S-bp7-020-L | 2 | conditional d3 | Y | DONE |
| 371 | 10 | PL!S-pb1-003-P＋ | 2 | dynamic_count d2 | W | DONE - 2 tests |
| 372 | 10 | PL!S-pb2-007-PP | 2 | conditional,optional d2 | W | DONE |
| 373 | 10 | PL!S-sd1-019-SD | 2 | dynamic_count d2 | N | DONE - 1 test |
| 374 | 10 | PL!SP-bp4-027-L | 2 | conditional,optional d2 | W | DONE |
| 375 | 10 | PL!SP-pb2-010-PP | 2 | choice d2 | W | DONE |
| 376 | 10 | PL!SP-pb2-014-P＋ | 2 | conditional,optional d2 | W | DONE |
| 377 | 10 | LL-bp4-001-R＋ | 1 | optional,look d2 | N | DONE |
| 378 | 10 | PL!-PR-017-PR | 1 | conditional d3 | Y | DONE |
| 379 | 10 | PL!-pb2-021-N | 1 | conditional d3 | Y | DONE |
| 380 | 10 | PL!-sd1-007-SD | 1 | conditional d3 | W | DONE |
| 381 | 10 | PL!HS-bp1-021-L | 1 | dynamic_count d2 | N | DONE - 1 test |
| 382 | 10 | PL!HS-bp2-015-N | 1 | conditional d3 | N | DONE |
| 383 | 10 | PL!HS-bp2-018-N | 1 | conditional d3 | W | DONE |
| 384 | 10 | PL!HS-bp2-021-L | 1 | conditional,baton_touch d2 | W | DONE |
| 385 | 10 | PL!HS-bp2-023-L | 1 | conditional,baton_touch d2 | N | DONE |
| 386 | 10 | PL!HS-bp2-025-L | 1 | conditional,baton_touch d2 | W | DONE |
| 387 | 10 | PL!HS-bp5-013-N | 1 | conditional d3 | Y | DONE |
| 388 | 10 | PL!HS-bp5-017-L | 1 | conditional,distinct d3 | N | DONE - 4 new tests |
| 389 | 10 | PL!HS-bp5-018-L | 1 | conditional,distinct d3 | N | DONE |
| 390 | 10 | PL!HS-bp6-009-R | 1 | conditional d3 | W | DONE |
| 391 | 10 | PL!HS-bp6-015-R | 1 | conditional d3 | Y | DONE |
| 392 | 10 | PL!HS-bp6-019-N | 1 | conditional d3 | N | DONE |
| 393 | 10 | PL!HS-bp6-032-L | 1 | dynamic_count d2 | N | DONE |
| 394 | 10 | PL!HS-cl1-004-CL | 1 | choice d2 | Y | DONE |
| 395 | 10 | PL!HS-cl1-009-CL | 1 | dynamic_count d2 | N | DONE |
| 396 | 10 | PL!HS-pb1-027-L | 1 | conditional,optional d2 | N | DONE |
| 397 | 10 | PL!HS-pb1-029-L | 1 | conditional d3 | Y | DONE |
| 398 | 10 | PL!HS-sd1-013-SD | 1 | conditional d3 | N | DONE - 2 new tests |
| 399 | 10 | PL!N-PR-022-PR | 1 | choice d2 | Y | DONE |
| 400 | 10 | PL!N-bp4-028-L | 1 | conditional,distinct d2 | Y | DONE |
| 401 | 10 | PL!N-bp4-029-L | 1 | conditional d3 | N | DONE |
| 402 | 10 | PL!N-bp4-031-L | 1 | conditional d3 | Y | DONE |
| 403 | 10 | PL!N-bp5-027-L | 1 | conditional,distinct d3 | W | DONE |
| 404 | 10 | PL!N-bp7-017-N | 1 | under_member,optional | W | DONE |
| 405 | 10 | PL!N-bp7-020-N | 1 | conditional d3 | Y | DONE |
| 406 | 10 | PL!N-bp8-030-L | 1 | conditional d3 | N | DONE |
| 407 | 10 | PL!N-sd2-005-SD2 | 1 | choice d2 | N | DONE |
| 408 | 10 | PL!S-bp6-011-N | 1 | conditional d3 | Y | DONE |
| 409 | 10 | PL!S-bp6-024-L | 1 | conditional d3 | N | DONE |
| 410 | 10 | PL!S-bp7-010-N | 1 | optional,look d3 | N | DONE |
| 411 | 10 | PL!S-bp7-015-N | 1 | conditional d3 | W | DONE |
| 412 | 10 | PL!S-bp7-017-N | 1 | conditional d3 | W | DONE |
| 413 | 10 | PL!S-cl1-002-CL | 1 | dynamic_count d2 | W | DONE |
| 414 | 10 | PL!S-pb2-038-L | 1 | conditional d3 | W | DONE |
| 415 | 10 | PL!S-pb2-040-L | 1 | conditional d3 | W | DONE |
| 416 | 10 | PL!SP-pb2-050-L | 1 | conditional,optional d2 | N | DONE |
| 417 | 10 | PL!SP-sd2-003-SD2 | 1 | conditional d4 | Y | DONE |
| 418 | 9 | PL!SP-bp4-013-N | 5 | exclude_self,optional | W | DONE - 2 new tests |
| 419 | 9 | PL!-bp3-010-N | 4 | optional,look d2 | W | DONE |
| 420 | 9 | PL!-bp5-003-AR | 4 | conditional,distinct d2 | W | DONE |
| 421 | 9 | PL!-bp6-001-P | 4 | conditional d2 | W | DONE |
| 422 | 9 | PL!HS-bp5-008-AR | 4 | optional,look d2 | W | DONE |
| 423 | 9 | PL!HS-bp8-007-P | 4 | optional,look d2 | N | DONE |
| 424 | 9 | PL!N-bp1-012-P | 4 | conditional d3 | N | FAULT - CONST-SEQ-ALL-HEART-DROPPED fixed, 3 tests |
| 425 | 9 | PL!N-bp5-007-AR | 4 | conditional d2 | W | DONE |
| 426 | 9 | PL!N-bp8-009-P | 4 | conditional d3 | W | DONE |
| 427 | 9 | PL!S-bp2-005-P | 4 | optional,look d2 | W | DONE |
| 428 | 9 | PL!S-bp7-003-P | 4 | optional,look d2 | Y | DONE |
| 429 | 9 | PL!S-bp7-005-P | 4 | exclude_self d2 | W | DONE |
| 430 | 9 | PL!SP-bp2-007-P | 4 | optional,look d2 | W | DONE |
| 431 | 9 | PL!SP-bp4-008-P | 4 | exclude_self,optional | Y | DONE |
| 432 | 9 | PL!SP-bp4-011-P | 4 | conditional d4 | N | DONE |
| 433 | 9 | PL!-bp5-002-AR | 3 | optional,look d2 | W | DONE |
| 434 | 9 | PL!-sd1-015-SD | 3 | optional,look d2 | N | DONE - 2 tests |
| 435 | 9 | PL!N-bp5-009-AR | 3 | optional,look d2 | W | DONE |
| 436 | 9 | PL!N-bp5-010-AR | 3 | conditional d3 | Y | DONE |
| 437 | 9 | PL!N-sd1-001-P | 3 | optional,look d2 | W | DONE - 1 test |
| 438 | 9 | PL!S-bp5-006-AR | 3 | optional,look d2 | W | DONE |
| 439 | 9 | PL!S-bp5-007-AR | 3 | optional,look d2 | W | DONE |
| 440 | 9 | PL!S-bp5-009-AR | 3 | conditional d2 | W | DONE - 3 tests |
| 441 | 9 | PL!SP-PR-009-PR | 3 | conditional d2 | Y | DONE |
| 442 | 9 | PL!SP-bp1-026-L | 3 | conditional,distinct d2 | N | DONE - 2 tests |
| 443 | 9 | PL!SP-bp5-007-AR | 3 | optional,look d2 | W | DONE |
| 444 | 9 | PL!SP-bp5-008-AR | 3 | optional,look d2 | W | DONE |
| 445 | 9 | PL!SP-pb1-001-PR | 3 | conditional d2 | W | DONE - 2 tests |
| 446 | 9 | PL!-bp3-024-L | 2 | conditional d2 | N | DONE - 3 tests |
| 447 | 9 | PL!-bp5-111-P＋ | 2 | conditional d2 | W | DONE - 2 tests |
| 448 | 9 | PL!-bp6-004-P | 2 | optional,look d2 | W | DONE - 2 tests |
| 449 | 9 | PL!-pb1-011-P＋ | 2 | conditional,distinct d2 | N | DONE - 3 tests |
| 450 | 9 | PL!-pb1-016-P＋ | 2 | optional,look d2 | W | DONE |
| 451 | 9 | PL!-pb1-030-L | 2 | conditional,distinct d2 | Y | DONE |
| 452 | 9 | PL!-pb2-008-PP | 2 | optional,look d2 | Y | DONE |
| 453 | 9 | PL!-pb2-012-P＋ | 2 | conditional,distinct d2 | Y | DONE |
| 454 | 9 | PL!-pb2-014-P＋ | 2 | conditional d3 | Y | DONE |
| 455 | 9 | PL!HS-bp1-009-P | 2 | optional,look d2 | W | DONE |
| 456 | 9 | PL!HS-bp2-024-L | 2 | conditional d4 | N | DONE |
| 457 | 9 | PL!HS-pb1-009-P＋ | 2 | conditional d2 | W | DONE |
| 458 | 9 | PL!N-bp1-011-P | 2 | exclude_self d2 | N | DONE |
| 459 | 9 | PL!N-bp3-012-P | 2 | optional,look d2 | N | DONE |
| 460 | 9 | PL!N-bp4-008-P | 2 | choice d2 | W | DONE |
| 461 | 9 | PL!N-bp4-009-P | 2 | conditional d2 | N | DONE |
| 462 | 9 | PL!N-bp8-003-P | 2 | optional,look d2 | W | DONE |
| 463 | 9 | PL!N-bp8-006-P | 2 | optional,look d2 | N | DONE |
| 464 | 9 | PL!N-bp8-011-P | 2 | conditional d2 | N | DONE |
| 465 | 9 | PL!N-pb1-008-P＋ | 2 | choice d2 | N | DONE |
| 466 | 9 | PL!N-pb1-016-P＋ | 2 | optional,look d2 | W | DONE |
| 467 | 9 | PL!N-pb1-018-P＋ | 2 | optional,look d2 | N | DONE |
| 468 | 9 | PL!N-pb1-021-P＋ | 2 | optional,look d2 | N | DONE |
| 469 | 9 | PL!N-pb1-024-P＋ | 2 | optional,look d2 | N | DONE |
| 470 | 9 | PL!N-sd2-012-SD2 | 2 | optional,look d2 | N | DONE |
| 471 | 9 | PL!S-PR-048-PR | 2 | conditional d2 | Y | DONE |
| 472 | 9 | PL!S-bp3-004-P | 2 | optional,look d2 | W | DONE |
| 473 | 9 | PL!S-bp3-009-P | 2 | optional,look d2 | N | DONE |
| 474 | 9 | PL!S-bp5-020-L | 2 | conditional d2 | N | DONE |
| 475 | 9 | PL!S-bp6-005-P | 2 | optional,look d2 | W | DONE |
| 476 | 9 | PL!S-bp7-001-P | 2 | conditional d2 | N | DONE |
| 477 | 9 | PL!S-pb1-021-L | 2 | conditional d4 | N | DONE |
| 478 | 9 | PL!S-pb2-012-P＋ | 2 | conditional,distinct d2 | W | DONE |
| 479 | 9 | PL!SP-bp1-005-P | 2 | optional,look d2 | N | DONE |
| 480 | 9 | PL!SP-bp1-008-P | 2 | conditional d3 | N | DONE |
| 481 | 9 | PL!SP-bp1-010-P | 2 | optional,look d2 | N | DONE |
| 482 | 9 | PL!SP-bp2-002-P | 2 | optional,look d2 | W | DONE |
| 483 | 9 | PL!SP-bp2-005-P | 2 | optional,look d2 | W | DONE |
| 484 | 9 | PL!SP-bp4-002-P | 2 | optional,look d2 | W | DONE |
| 485 | 9 | PL!SP-bp4-026-L | 2 | conditional,distinct d2 | N | DONE |
| 486 | 9 | PL!SP-bp4-026-L | 2 | conditional d2 | N | DONE - 3 new tests |
| 487 | 9 | PL!SP-pb1-006-P＋ | 2 | conditional d4 | W | DONE |
| 488 | 9 | PL!SP-pb1-024-L | 2 | conditional,distinct d2 | N | DONE |
| 489 | 9 | PL!SP-pb2-011-PP | 2 | exclude_self,optional | W | DONE |
| 490 | 9 | PL!SP-pb2-013-P＋ | 2 | conditional d2 | W | DONE |
| 491 | 9 | PL!SP-sd2-023-P | 2 | conditional d2 | N | DONE |
| 492 | 9 | LL-bp5-001-L | 1 | conditional d4 | Y | DONE |
| 493 | 9 | LL-bp5-002-L | 1 | conditional,distinct d2 | Y | DONE |
| 494 | 9 | PL!-PR-014-PR | 1 | conditional d2 | N | DONE |
| 495 | 9 | PL!-bp5-014-N | 1 | optional,look d2 | N | DONE |
| 496 | 9 | PL!-bp6-020-L | 1 | conditional d4 | N | DONE |
| 497 | 9 | PL!-bp6-023-L | 1 | conditional d3 | Y | DONE |
| 498 | 9 | PL!-bp8-020-L | 1 | conditional d3 | N | DONE |
| 499 | 9 | PL!-pb2-026-N | 1 | optional,look d2 | Y | DONE |
| 500 | 9 | PL!-pb2-032-N | 1 | optional,look d2 | Y | DONE |
| 501 | 9 | PL!-pb2-040-L | 1 | conditional d3 | Y | DONE |
| 502 | 9 | PL!-pb2-042-L | 1 | conditional d4 | Y | DONE |
| 503 | 9 | PL!-sd1-004-SD | 1 | optional,look d2 | W | DONE |
| 504 | 9 | PL!HS-bp8-012-N | 1 | conditional d2 | N | DONE |
| 505 | 9 | PL!HS-cl1-001-CL | 1 | optional,look d2 | N | DONE |
| 506 | 9 | PL!HS-pb1-018-N | 1 | optional,look d2 | N | DONE |
| 507 | 9 | PL!HS-pb1-026-L | 1 | conditional,distinct d2 | N | DONE |
| 508 | 9 | PL!HS-sd1-006-SD | 1 | conditional d2 | W | DONE |
| 509 | 9 | PL!HS-sd1-008-SD | 1 | exclude_self d2 | Y | DONE |
| 510 | 9 | PL!HS-sd1-017-SD | 1 | conditional d2 | Y | DONE |
| 511 | 9 | PL!N-bp4-030-L | 1 | choice d2 | Y | DONE |
| 512 | 9 | PL!N-bp5-028-L | 1 | conditional d2 | Y | DONE |
| 513 | 9 | PL!N-bp7-018-N | 1 | optional,look d2 | N | DONE |
| 514 | 9 | PL!N-bp8-021-N | 1 | conditional d2 | N | DONE |
| 515 | 9 | PL!N-pb1-037-L | 1 | conditional d3 | N | DONE |
| 516 | 9 | PL!N-sd2-009-SD2 | 1 | optional,look d2 | N | DONE |
| 517 | 9 | PL!S-cl1-005-CL | 1 | optional,look d2 | W | DONE |
| 518 | 9 | PL!S-pb1-013-N | 1 | optional,look d2 | Y | DONE |
| 519 | 9 | PL!S-pb1-014-N | 1 | optional,look d2 | N | DONE |
| 520 | 9 | PL!S-pb1-015-N | 1 | optional,look d2 | W | DONE |
| 521 | 9 | PL!S-pb2-024-N | 1 | optional,look d2 | W | DONE |
| 522 | 9 | PL!S-pb2-025-N | 1 | optional,look d2 | W | DONE |
| 523 | 9 | PL!S-pb2-027-N | 1 | optional,look d2 | N | DONE |
| 524 | 9 | PL!S-pb2-031-N | 1 | optional,look d2 | W | DONE |
| 525 | 9 | PL!S-pb2-032-N | 1 | optional,look d2 | W | DONE |
| 526 | 9 | PL!S-pb2-042-L | 1 | optional d3 | W | DONE |
| 527 | 9 | PL!S-sd1-003-SD | 1 | optional,look d2 | N | DONE - 3 new tests |
| 528 | 9 | PL!SP-bp7-026-L | 1 | conditional d2 | Y | DONE |
| 529 | 9 | PL!SP-pb1-015-N | 1 | optional,look d2 | W | DONE |
| 530 | 9 | PL!SP-pb1-016-N | 1 | optional,look d2 | W | DONE |
| 531 | 9 | PL!SP-pb1-017-N | 1 | optional,look d2 | W | DONE |
| 532 | 9 | PL!SP-pb2-023-N | 1 | conditional d3 | W | DONE |
| 533 | 9 | PL!SP-pb2-027-N | 1 | conditional d3 | N | DONE |
| 534 | 9 | PL!SP-pb2-028-N | 1 | conditional d4 | W | DONE |
| 535 | 9 | PL!SP-pb2-032-N | 1 | conditional d3 | W | DONE |
| 536 | 8 | PL!HS-bp2-005-P | 4 | conditional d3 | W | DONE |
| 537 | 8 | PL!HS-bp2-007-P | 4 | conditional d2 | N | DONE |
| 538 | 8 | PL!N-bp1-006-P | 4 | conditional d3 | W | DONE |
| 539 | 8 | PL!N-bp3-005-P | 4 | conditional d3 | N | DONE |
| 540 | 8 | PL!S-bp2-007-P | 4 | conditional d3 | N | DONE |
| 541 | 8 | PL!S-bp6-002-P | 4 | conditional d3 | N | DONE |
| 542 | 8 | PL!SP-bp1-002-P | 4 | conditional d3 | W | DONE |
| 543 | 8 | PL!SP-bp7-005-P | 4 | conditional d3 | W | DONE |
| 544 | 8 | PL!SP-bp7-006-P | 4 | conditional d3 | W | DONE |
| 545 | 8 | PL!SP-sd2-002-P | 3 | conditional d3 | N | DONE |
| 546 | 8 | PL!-bp3-025-L | 2 | conditional d3 | W | DONE |
| 547 | 8 | PL!-bp4-019-L | 2 | conditional d3 | N | DONE |
| 548 | 8 | PL!-pb1-015-P＋ | 2 | conditional d3 | W | DONE |
| 549 | 8 | PL!HS-bp2-026-L | 2 | conditional d3 | N | DONE |
| 550 | 8 | PL!HS-bp6-004-P | 2 | conditional d2 | W | DONE |
| 551 | 8 | PL!HS-bp6-007-P | 2 | conditional d3 | W | DONE |
| 552 | 8 | PL!HS-bp8-018-L | 2 | conditional d3 | N | DONE |
| 553 | 8 | PL!HS-pb1-003-P＋ | 2 | conditional d2 | W | DONE(prior) |
| 554 | 8 | PL!HS-pb1-007-P＋ | 2 | conditional d3 | W | DONE |
| 555 | 8 | PL!HS-pb1-009-P＋ | 2 | conditional d3 | W | DONE |
| 556 | 8 | PL!HS-sd1-018-SD | 2 | conditional d3 | N | DONE |
| 557 | 8 | PL!N-PR-020-PR | 2 | conditional d2 | W | DONE |
| 558 | 8 | PL!N-pb1-004-P＋ | 2 | conditional d3 | W | DONE |
| 559 | 8 | PL!N-pb1-005-P＋ | 2 | conditional d3 | W | DONE |
| 560 | 8 | PL!S-bp3-019-L | 2 | conditional d3 | N | DONE |
| 561 | 8 | PL!S-bp5-111-P＋ | 2 | conditional d3 | W | DONE |
| 562 | 8 | PL!S-bp5-222-P＋ | 2 | conditional d3 | W | DONE |
| 563 | 8 | PL!S-bp6-001-P | 2 | conditional d3 | Y | FAULT - POSITION-OVERLAY-TARGET-FILTER fixed, 5 tests |
| 564 | 8 | PL!S-pb1-008-P＋ | 2 | look d3 | N | DONE |
| 565 | 8 | PL!S-pb2-008-PP | 2 | conditional d3 | W | DONE |
| 566 | 8 | PL!SP-bp1-024-L | 2 | conditional d3 | N | DONE - 4 new tests |
| 567 | 8 | PL!SP-bp2-003-P | 2 | conditional d3 | N | DONE |
| 568 | 8 | PL!SP-bp4-001-P | 2 | conditional d3 | N | DONE |
| 569 | 8 | PL!SP-bp4-007-P | 2 | conditional d3 | W | DONE |
| 570 | 8 | PL!SP-bp4-025-L | 2 | conditional d3 | N | DONE |
| 571 | 8 | PL!SP-bp7-002-P | 2 | conditional d3 | W | DONE |
| 572 | 8 | PL!SP-bp7-008-P | 2 | conditional d3 | W | DONE |
| 573 | 8 | PL!SP-pb2-004-PP | 2 | conditional d3 | Y | DONE |
| 574 | 8 | PL!SP-pb2-010-PP | 2 | conditional d2 | W | DONE |
| 575 | 8 | PL!SP-pb2-022-P＋ | 2 | conditional d3 | N | DONE - 4 new tests |
| 576 | 8 | PL!-PR-023-PR | 1 | conditional d3 | W | DONE |
| 577 | 8 | PL!-pb2-038-L | 1 | conditional d3 | Y | DONE |
| 578 | 8 | PL!HS-PR-038-PR | 1 | conditional d3 | Y | DONE |
| 579 | 8 | PL!HS-bp1-023-L | 1 | conditional d3 | N | DONE |
| 580 | 8 | PL!HS-bp5-014-N | 1 | conditional d3 | N | DONE |
| 581 | 8 | PL!HS-bp8-014-N | 1 | conditional d3 | N | DONE |
| 582 | 8 | PL!HS-bp8-019-L | 1 | conditional d3 | W | DONE |
| 583 | 8 | PL!HS-pb1-025-L | 1 | conditional d3 | W | DONE |
| 584 | 8 | PL!HS-sd1-003-SD | 1 | exclude_self d2 | N | DONE - 3 new tests |
| 585 | 8 | PL!N-PR-033-PR | 1 | conditional d3 | Y | DONE |
| 586 | 8 | PL!N-bp3-026-L | 1 | conditional d2 | N | DONE |
| 587 | 8 | PL!N-bp3-027-L | 1 | conditional d3 | W | DONE |
| 588 | 8 | PL!N-bp5-030-L | 1 | conditional d3 | N | DONE |
| 589 | 8 | PL!N-bp7-014-N | 1 | conditional d3 | N | DONE |
| 590 | 8 | PL!N-bp8-030-L | 1 | conditional d3 | N | DONE |
| 591 | 8 | PL!SP-bp4-016-N | 1 | conditional d3 | N | DONE |
| 592 | 8 | PL!SP-bp4-017-N | 1 | conditional d3 | Y | DONE |
| 593 | 8 | PL!SP-bp4-020-N | 1 | conditional d3 | Y | DONE |
| 594 | 8 | PL!SP-bp5-017-N | 1 | conditional d3 | N | DONE |
| 595 | 8 | PL!SP-bp5-023-L | 1 | conditional d3 | Y | DONE |
| 596 | 8 | PL!SP-bp7-013-N | 1 | conditional d2 | Y | DONE |
| 597 | 8 | PL!SP-bp7-014-N | 1 | conditional d3 | N | DONE |
| 598 | 8 | PL!SP-bp7-016-N | 1 | conditional d3 | N | DONE |
| 599 | 8 | PL!SP-pb1-020-N | 1 | conditional d3 | W | DONE |
| 600 | 8 | PL!SP-sd2-011-SD2 | 1 | conditional d3 | N | DONE |
| 601 | 8 | PL!SP-sd2-012-SD2 | 1 | conditional d3 | N | DONE |
| 602 | 8 | PL!SP-sd2-022-SD2 | 1 | conditional d3 | N | DONE |
| 603 | 7 | PL!-bp3-009-P | 4 | conditional d2 | N | DONE - 4 new tests |
| 604 | 7 | PL!-bp4-002-P | 4 | conditional d2 | W | DONE - 5 new tests |
| 605 | 7 | PL!-bp5-004-AR | 4 | conditional d2 | W | DONE |
| 606 | 7 | PL!-bp6-001-P | 4 | conditional d2 | W | DONE - 3 new tests |
| 607 | 7 | PL!-bp8-009-P | 4 | under_member | W | DONE |
| 608 | 7 | PL!HS-bp2-002-P | 4 | conditional d2 | Y | DONE - 5 new tests |
| 609 | 7 | PL!HS-bp6-006-P | 4 | restriction d2 | W | DONE |
| 610 | 7 | PL!N-bp4-007-P | 4 | conditional d2 | W | DONE |
| 611 | 7 | PL!N-bp5-007-AR | 4 | conditional d2 | W | DONE |
| 612 | 7 | PL!N-bp7-007-P | 4 | under_member | W | DONE |
| 613 | 7 | PL!N-bp7-011-P | 4 | conditional d2 | Y | DONE |
| 614 | 7 | PL!S-bp3-001-P | 4 | gain_ability d3 | W | DONE |
| 615 | 7 | PL!S-bp5-002-AR | 4 | conditional d2 | W | DONE |
| 616 | 7 | PL!S-bp6-009-P | 4 | conditional d2 | Y | DONE |
| 617 | 7 | PL!S-bp7-005-P | 4 | under_member | W | DONE |
| 618 | 7 | PL!SP-bp1-007-P | 4 | conditional d2 | N | DONE |
| 619 | 7 | PL!SP-bp4-005-P | 4 | conditional d2 | W | DONE |
| 620 | 7 | PL!SP-bp5-111-P＋ | 4 | conditional d2 | W | DONE |
| 621 | 7 | PL!SP-bp7-007-P | 4 | restriction d2 | Y | DONE |
| 622 | 7 | PL!SP-bp7-007-P | 4 | conditional d2 | Y | DONE |
| 623 | 7 | PL!-bp3-026-L | 3 | conditional d2 | N | DONE - 3 new tests |
| 624 | 7 | PL!-bp4-022-L | 3 | conditional d2 | W | DONE - 4 new tests |
| 625 | 7 | PL!-bp5-005-AR | 3 | conditional d2 | W | DONE |
| 626 | 7 | PL!-bp5-006-AR | 3 | conditional d2 | W | DONE |
| 627 | 7 | PL!-bp5-008-AR | 3 | conditional d2 | W | DONE |
| 628 | 7 | PL!S-PR-029-PR | 3 | conditional d2 | N | DONE |
| 629 | 7 | PL!S-bp2-023-L | 3 | conditional d2 | N | DONE |
| 630 | 7 | PL!S-bp5-008-AR | 3 | conditional d2 | W | DONE |
| 631 | 7 | PL!S-pb1-005-PR | 3 | conditional d2 | W | DONE |
| 632 | 7 | PL!SP-PR-003-PR | 3 | conditional d2 | W | DONE - 4 new tests |
| 633 | 7 | PL!SP-bp1-004-P | 3 | conditional d2 | W | DONE |
| 634 | 7 | PL!SP-bp2-024-L | 3 | conditional d2 | N | DONE |
| 635 | 7 | PL!SP-bp4-024-L | 3 | conditional d2 | N | DONE |
| 636 | 7 | PL!SP-bp4-024-L | 3 | conditional d2 | N | DONE - CMP-HEART-GROUP-IGNORED fixed, 5 tests |
| 637 | 7 | PL!-PR-021-PR | 2 | conditional d2 | Y | DONE |
| 638 | 7 | PL!-PR-024-PR | 2 | conditional d2 | W | DONE |
| 639 | 7 | PL!-bp3-019-L | 2 | conditional d2 | N | DONE - 4 new tests |
| 640 | 7 | PL!-bp3-023-L | 2 | conditional d2 | N | DONE |
| 641 | 7 | PL!-bp3-024-L | 2 | conditional d2 | N | DONE |
| 642 | 7 | PL!-bp4-001-P | 2 | conditional d2 | N | DONE |
| 643 | 7 | PL!-bp4-004-P | 2 | conditional d2 | Y | DONE |
| 644 | 7 | PL!-bp4-008-P | 2 | conditional d2 | W | DONE |
| 645 | 7 | PL!-bp4-016-N | 2 | conditional d2 | W | DONE |
| 646 | 7 | PL!-bp4-020-L | 2 | conditional d2 | W | DONE |
| 647 | 7 | PL!-bp4-023-L | 2 | conditional d2 | W | DONE |
| 648 | 7 | PL!-bp5-333-P＋ | 2 | conditional d2 | N | DONE |
| 649 | 7 | PL!-bp6-009-P | 2 | conditional d2 | W | DONE |
| 650 | 7 | PL!-bp8-001-P | 2 | conditional d2 | W | DONE |
| 651 | 7 | PL!-bp8-023-L | 2 | conditional d2 | N | DONE |
| 652 | 7 | PL!-pb1-002-P＋ | 2 | conditional d2 | W | DONE |
| 653 | 7 | PL!-pb1-005-P＋ | 2 | conditional d2 | W | DONE |
| 654 | 7 | PL!-pb1-014-P＋ | 2 | conditional d2 | N | DONE |
| 655 | 7 | PL!-pb1-030-L | 2 | conditional d2 | Y | DONE |
| 656 | 7 | PL!-pb1-032-L | 2 | conditional d2 | N | DONE |
| 657 | 7 | PL!-pb2-017-P＋ | 2 | under_member | Y | DONE(prior) |
| 658 | 7 | PL!-pb2-018-P＋ | 2 | conditional d2 | Y | DONE |
| 659 | 7 | PL!HS-PR-043-PR | 2 | conditional d2 | N | DONE |
| 660 | 7 | PL!HS-bp2-022-L | 2 | conditional d2 | N | DONE |
| 661 | 7 | PL!HS-bp5-020-L | 2 | conditional d2 | N | DONE |
| 662 | 7 | PL!HS-bp6-008-P | 2 | conditional d2 | N | DONE |
| 663 | 7 | PL!HS-bp8-001-P | 2 | conditional d2 | W | DONE |
| 664 | 7 | PL!HS-pb1-002-P＋ | 2 | under_member | W | DONE |
| 665 | 7 | PL!HS-pb1-010-P＋ | 2 | conditional d2 | Y | DONE |
| 666 | 7 | PL!HS-pb1-013-P＋ | 2 | conditional d2 | W | DONE |
| 667 | 7 | PL!HS-pb1-014-P＋ | 2 | conditional d2 | N | DONE |
| 668 | 7 | PL!HS-pb1-014-P＋ | 2 | conditional d2 | N | DONE |
| 669 | 7 | PL!N-PR-023-PR | 2 | conditional d2 | W | DONE |
| 670 | 7 | PL!N-PR-024-PR | 2 | conditional d2 | W | DONE |
| 671 | 7 | PL!N-PR-039-PR | 2 | conditional d2 | W | DONE |
| 672 | 7 | PL!N-bp3-030-L | 2 | conditional d2 | N | DONE |
| 673 | 7 | PL!N-bp4-001-P | 2 | conditional d2 | N | DONE - 3 new tests |
| 674 | 7 | PL!N-bp4-003-P | 2 | conditional d2 | N | DONE |
| 675 | 7 | PL!N-bp4-012-P | 2 | conditional d2 | N | DONE |
| 676 | 7 | PL!N-bp7-002-P | 2 | conditional d2 | W | DONE |
| 677 | 7 | PL!N-bp7-025-L | 2 | conditional d2 | W | DONE |
| 678 | 7 | PL!N-bp7-026-L | 2 | conditional d2 | Y | DONE(prior) |
| 679 | 7 | PL!N-bp8-010-P | 2 | conditional d2 | N | DONE |
| 680 | 7 | PL!N-pb1-001-P＋ | 2 | conditional d2 | W | DONE |
| 681 | 7 | PL!N-pb1-007-P＋ | 2 | conditional d2 | W | DONE |
| 682 | 7 | PL!N-pb1-008-P＋ | 2 | conditional d2 | N | DONE |
| 683 | 7 | PL!S-bp2-003-P | 2 | conditional d2 | N | DONE |
| 684 | 7 | PL!S-bp2-022-L | 2 | conditional d2 | N | DONE |
| 685 | 7 | PL!S-bp2-025-L | 2 | conditional d2 | W | DONE |
| 686 | 7 | PL!S-bp3-005-P | 2 | conditional d2 | N | DONE |
| 687 | 7 | PL!S-bp7-002-P | 2 | conditional d2 | Y | DONE |
| 688 | 7 | PL!S-bp7-020-L | 2 | conditional d2 | Y | DONE |
| 689 | 7 | PL!S-bp7-022-L | 2 | conditional d2 | N | DONE |
| 690 | 7 | PL!S-pb1-001-P＋ | 2 | conditional d2 | Y | DONE |
| 691 | 7 | PL!S-pb1-007-P＋ | 2 | conditional d2 | W | DONE |
| 692 | 7 | PL!S-pb1-009-P＋ | 2 | conditional d2 | W | DONE |
| 693 | 7 | PL!S-pb1-020-L | 2 | conditional d2 | Y | DONE |
| 694 | 7 | PL!S-pb2-005-PP | 2 | conditional d2 | W | DONE |
| 695 | 7 | PL!S-pb2-005-PP | 2 | conditional d2 | W | DONE |
| 696 | 7 | PL!S-pb2-006-PP | 2 | conditional d2 | W | DONE |
| 697 | 7 | PL!S-pb2-013-P＋ | 2 | conditional d2 | W | DONE |
| 698 | 7 | PL!S-pb2-013-P＋ | 2 | conditional d2 | W | DONE |
| 699 | 7 | PL!S-pb2-016-P＋ | 2 | conditional d2 | W | DONE |
| 700 | 7 | PL!SP-bp1-023-L | 2 | conditional d2 | N | DONE |
| 701 | 7 | PL!SP-bp1-027-L | 2 | conditional d2 | N | DONE - 3 new tests |
| 702 | 7 | PL!SP-bp2-004-P | 2 | conditional d2 | N | DONE |
| 703 | 7 | PL!SP-bp2-023-L | 2 | conditional d2 | N | DONE |
| 704 | 7 | PL!SP-bp4-009-P | 2 | conditional d2 | N | DONE |
| 705 | 7 | PL!SP-bp4-021-N | 2 | conditional d2 | W | DONE |
| 706 | 7 | PL!SP-bp4-028-L | 2 | conditional d2 | Y | DONE |
| 707 | 7 | PL!SP-bp7-024-L | 2 | conditional d2 | N | DONE |
| 708 | 7 | PL!SP-pb1-002-P＋ | 2 | conditional d2 | Y | DONE |
| 709 | 7 | PL!SP-pb1-003-P＋ | 2 | conditional d2 | W | DONE |
| 710 | 7 | PL!SP-pb1-010-P＋ | 2 | conditional d2 | W | DONE |
| 711 | 7 | PL!SP-pb2-003-PP | 2 | conditional d2 | W | DONE |
| 712 | 7 | PL!SP-sd1-026-SD | 2 | conditional d2 | Y | DONE |
| 713 | 7 | PL!-bp4-018-N | 1 | conditional d2 | Y | DONE |
| 714 | 7 | PL!-bp6-012-N | 1 | conditional d2 | N | DONE |
| 715 | 7 | PL!-bp6-013-N | 1 | conditional d2 | Y | DONE |
| 716 | 7 | PL!-bp6-014-N | 1 | conditional d2 | N | DONE |
| 717 | 7 | PL!-bp6-015-N | 1 | conditional d2 | W | DONE |
| 718 | 7 | PL!-bp6-019-L | 1 | conditional d2 | N | DONE |
| 719 | 7 | PL!-bp6-022-L | 1 | conditional d2 | Y | DONE |
| 720 | 7 | PL!-bp8-011-N | 1 | conditional d2 | N | DONE |
| 721 | 7 | PL!-bp8-013-N | 1 | conditional d2 | N | DONE |
| 722 | 7 | PL!-bp8-019-L | 1 | conditional d2 | Y | DONE |
| 723 | 7 | PL!-bp8-022-L | 1 | conditional d2 | N | DONE |
| 724 | 7 | PL!-pb2-020-N | 1 | conditional d2 | Y | DONE |
| 725 | 7 | PL!-pb2-023-N | 1 | conditional d2 | Y | DONE |
| 726 | 7 | PL!-pb2-024-N | 1 | conditional d2 | Y | DONE |
| 727 | 7 | PL!-pb2-029-N | 1 | conditional d2 | Y | DONE |
| 728 | 7 | PL!-pb2-039-L | 1 | conditional d2 | Y | DONE |
| 729 | 7 | PL!-pb2-041-L | 1 | conditional d2 | Y | DONE |
| 730 | 7 | PL!-pb2-041-L | 1 | conditional d2 | Y | DONE |
| 731 | 7 | PL!-sd1-001-SD | 1 | conditional d2 | W | DONE |
| 732 | 7 | PL!HS-PR-028-PR | 1 | conditional d2 | N | DONE |
| 733 | 7 | PL!HS-PR-038-PR | 1 | restriction d2 | Y | DONE |
| 734 | 7 | PL!HS-PR-044-PR | 1 | conditional d2 | N | DONE |
| 735 | 7 | PL!HS-bp1-022-L | 1 | conditional d2 | N | DONE |
| 736 | 7 | PL!HS-bp2-014-N | 1 | restriction d2 | N | DONE |
| 737 | 7 | PL!HS-bp2-017-N | 1 | conditional d2 | N | DONE |
| 738 | 7 | PL!HS-bp5-016-N | 1 | conditional d2 | Y | DONE |
| 739 | 7 | PL!HS-bp5-021-L | 1 | conditional d2 | Y | DONE |
| 740 | 7 | PL!HS-bp6-025-L | 1 | conditional d2 | Y | DONE |
| 741 | 7 | PL!HS-bp8-010-N | 1 | conditional d2 | N | DONE |
| 742 | 7 | PL!HS-bp8-013-N | 1 | conditional d2 | N | DONE |
| 743 | 7 | PL!HS-bp8-020-L | 1 | restriction d2 | N | DONE |
| 744 | 7 | PL!HS-pb1-021-N | 1 | conditional d2 | N | DONE |
| 745 | 7 | PL!HS-pb1-022-N | 1 | conditional d2 | N | DONE |
| 746 | 7 | PL!HS-pb1-022-N | 1 | conditional d2 | N | DONE |
| 747 | 7 | PL!HS-pb1-025-L | 1 | conditional d2 | W | DONE |
| 748 | 7 | PL!HS-pb1-028-L | 1 | optional d2 | N | DONE |
| 749 | 7 | PL!HS-sd1-004-SD | 1 | conditional d2 | W | DONE |
| 750 | 7 | PL!HS-sd1-005-SD | 1 | conditional d2 | N | DONE - 6 new tests |
| 751 | 7 | PL!N-PR-026-PR | 1 | under_member | N | DONE - 7 new tests |
| 752 | 7 | PL!N-PR-027-PR | 1 | conditional d2 | N | DONE |
| 753 | 7 | PL!N-bp1-028-L | 1 | conditional d2 | N | DONE - 5 new tests |
| 754 | 7 | PL!N-bp1-029-L | 1 | conditional d2 | N | DONE |
| 755 | 7 | PL!N-bp4-025-L | 1 | conditional d2 | N | DONE |
| 756 | 7 | PL!N-bp4-026-L | 1 | conditional d2 | N | DONE |
| 757 | 7 | PL!N-bp5-013-N | 1 | conditional d2 | W | DONE |
| 758 | 7 | PL!N-bp5-015-N | 1 | conditional d2 | W | DONE |
| 759 | 7 | PL!N-bp5-021-N | 1 | optional d3 | W | DONE |
| 760 | 7 | PL!N-bp5-026-L | 1 | conditional d2 | N | DONE |
| 761 | 7 | PL!N-bp5-026-L | 1 | conditional d2 | N | DONE |
| 762 | 7 | PL!N-bp5-030-L | 1 | conditional d2 | N | DONE |
| 763 | 7 | PL!N-bp7-013-N | 1 | conditional d2 | W | DONE |
| 764 | 7 | PL!N-bp7-024-N | 1 | conditional d2 | N | DONE |
| 765 | 7 | PL!N-pb1-038-L | 1 | conditional d2 | N | DONE |
| 766 | 7 | PL!N-pb1-039-L | 1 | conditional d2 | N | DONE |
| 767 | 7 | PL!N-pb1-042-L | 1 | conditional d2 | N | DONE |
| 768 | 7 | PL!N-sd1-028-SD | 1 | conditional d2 | N | DONE |
| 769 | 7 | PL!N-sd2-003-SD2 | 1 | conditional d2 | W | DONE |
| 770 | 7 | PL!N-sd2-013-SD2 | 1 | conditional d2 | N | DONE |
| 771 | 7 | PL!S-PR-042-PR | 1 | conditional d2 | N | DONE |
| 772 | 7 | PL!S-PR-046-PR | 1 | conditional d2 | Y | DONE - PR046-REVEAL-SCOPE-SELF fixed, 3 tests |
| 773 | 7 | PL!S-bp5-010-N | 1 | conditional d2 | W | DONE |
| 774 | 7 | PL!S-bp5-011-N | 1 | conditional d2 | W | DONE |
| 775 | 7 | PL!S-bp5-013-N | 1 | conditional d2 | W | DONE |
| 776 | 7 | PL!S-bp5-016-N | 1 | conditional d2 | W | DONE |
| 777 | 7 | PL!S-bp5-017-N | 1 | conditional d2 | N | DONE |
| 778 | 7 | PL!S-bp5-022-L | 1 | conditional d2 | N | DONE |
| 779 | 7 | PL!S-bp6-010-N | 1 | conditional d2 | W | DONE |
| 780 | 7 | PL!S-bp6-022-L | 1 | conditional d2 | W | DONE |
| 781 | 7 | PL!S-bp6-023-L | 1 | conditional d2 | W | DONE |
| 782 | 7 | PL!S-bp7-014-N | 1 | conditional d2 | N | DONE |
| 783 | 7 | PL!S-bp7-016-N | 1 | conditional d2 | N | DONE |
| 784 | 7 | PL!S-cl1-004-CL | 1 | conditional d2 | W | DONE |
| 785 | 7 | PL!S-pb2-021-N | 1 | conditional d2 | W | DONE |
| 786 | 7 | PL!S-pb2-023-N | 1 | conditional d2 | W | DONE |
| 787 | 7 | PL!S-pb2-033-N | 1 | conditional d2 | W | DONE |
| 788 | 7 | PL!SP-PR-018-PR | 1 | conditional d2 | Y | DONE |
| 789 | 7 | PL!SP-PR-021-PR | 1 | conditional d2 | Y | DONE |
| 790 | 7 | PL!SP-PR-022-PR | 1 | conditional d2 | W | DONE |
| 791 | 7 | PL!SP-PR-024-PR | 1 | conditional d2 | W | DONE |
| 792 | 7 | PL!SP-bp2-015-N | 1 | conditional d2 | N | DONE |
| 793 | 7 | PL!SP-bp2-020-N | 1 | conditional d2 | N | DONE |
| 794 | 7 | PL!SP-bp2-021-N | 1 | conditional d2 | W | DONE |
| 795 | 7 | PL!SP-bp5-012-N | 1 | conditional d2 | W | DONE |
| 796 | 7 | PL!SP-bp5-016-N | 1 | conditional d2 | W | DONE |
| 797 | 7 | PL!SP-bp5-021-N | 1 | conditional d2 | Y | DONE |
| 798 | 7 | PL!SP-bp5-026-L | 1 | conditional d2 | N | DONE |
| 799 | 7 | PL!SP-bp7-015-N | 1 | conditional d2 | W | DONE |
| 800 | 7 | PL!SP-bp7-017-N | 1 | restriction d2 | Y | DONE |
| 801 | 7 | PL!SP-bp7-019-N | 1 | conditional d2 | Y | DONE |
| 802 | 7 | PL!SP-bp7-020-N | 1 | conditional d2 | W | DONE |
| 803 | 7 | PL!SP-bp7-027-L | 1 | conditional d2 | Y | DONE |
| 804 | 7 | PL!SP-bp7-027-L | 1 | restriction d2 | Y | DONE |
| 805 | 7 | PL!SP-bp7-028-L | 1 | conditional d2 | W | DONE |
| 806 | 7 | PL!SP-pb2-026-N | 1 | conditional d2 | W | DONE |
| 807 | 7 | PL!SP-pb2-046-L | 1 | conditional d2 | N | DONE |
| 808 | 7 | PL!SP-pb2-047-L | 1 | conditional d2 | N | DONE |
| 809 | 7 | PL!SP-pb2-049-L | 1 | conditional d2 | N | DONE |
| 810 | 7 | PL!SP-pb2-049-L | 1 | conditional d2 | N | DONE |
| 811 | 7 | PL!SP-sd2-001-SD2 | 1 | optional d2 | N | DONE |
| 812 | 7 | PL!SP-sd2-008-SD2 | 1 | conditional d2 | N | DONE |
| 813 | 6 | PL!-sd1-011-PR | 22 | look d2 | W | DONE - 2 new tests |
| 814 | 6 | PL!-bp3-014-N | 8 | look d2 | W | DONE |
| 815 | 6 | PL!N-bp1-002-P | 7 | look d2 | W | DONE |
| 816 | 6 | PL!-bp8-003-P | 4 | gain_ability d2 | W | DONE |
| 817 | 6 | PL!-bp8-003-P | 4 | look d2 | W | DONE - 1 new test |
| 818 | 6 | PL!N-bp7-006-P | 4 | look d2 | W | DONE |
| 819 | 6 | PL!S-bp2-007-P | 4 | look d2 | N | DONE |
| 820 | 6 | PL!S-bp5-111-P＋ | 4 | exclude_self | W | DONE |
| 821 | 6 | PL!-sd1-019-SD | 3 | look d2 | N | DONE |
| 822 | 6 | PL!N-sd1-001-P | 3 | exclude_self | W | DONE |
| 823 | 6 | PL!SP-bp1-012-N | 3 | look d2 | W | DONE - 2 new tests |
| 824 | 6 | PL!SP-bp5-006-AR | 3 | exclude_self | W | DONE |
| 825 | 6 | PL!-bp3-007-P | 2 | look d2 | W | DONE |
| 826 | 6 | PL!-bp5-222-P＋ | 2 | look d2 | W | DONE |
| 827 | 6 | PL!-bp6-008-P | 2 | exclude_self | N | DONE |
| 828 | 6 | PL!-pb1-010-P＋ | 2 | exclude_self | W | DONE |
| 829 | 6 | PL!HS-bp2-003-P | 2 | look d2 | N | DONE |
| 830 | 6 | PL!HS-bp2-016-N | 2 | look d2 | N | DONE |
| 831 | 6 | PL!HS-pb1-013-P＋ | 2 | look d2 | W | DONE |
| 832 | 6 | PL!HS-pb1-016-P＋ | 2 | exclude_self | W | DONE |
| 833 | 6 | PL!N-pb1-028-N | 2 | look d2 | N | DONE |
| 834 | 6 | PL!S-bp7-004-P | 2 | look d2 | N | DONE |
| 835 | 6 | PL!S-bp7-008-P | 2 | look d2 | W | DONE |
| 836 | 6 | PL!SP-sd2-002-P | 2 | exclude_self | N | DONE - 1 new test |
| 837 | 6 | LL-bp1-001-R＋ | 1 | gain_ability d2 | W | DONE |
| 838 | 6 | LL-bp6-001-R＋ | 1 | look d2 | W | DONE(prior) |
| 839 | 6 | PL!-bp4-013-N | 1 | exclude_self | N | DONE |
| 840 | 6 | PL!-bp6-016-N | 1 | look d2 | W | DONE |
| 841 | 6 | PL!SP-bp7-018-N | 1 | look d2 | N | DONE |
| 842 | 6 | PL!SP-bp7-022-N | 1 | exclude_self | N | DONE |
| 843 | 6 | PL!SP-sd1-004-SD | 1 | gain_ability d2 | W | DONE - 1 new test |
| 844 | 5 | PL!SP-bp4-003-P | 2 | d3 | N | DONE |
| 845 | 5 | PL!HS-bp6-010-R | 1 | d2 | W | DONE |
| 846 | 5 | PL!HS-pb1-030-L | 1 | distinct d2 | W | DONE |
| 847 | 4 | PL!HS-bp1-010-N | 15 | d2 | N | DONE |
| 848 | 4 | PL!-pb2-000-DUO | 10 | optional | Y | DONE |
| 849 | 4 | PL!N-PR-005-PR | 7 | d2 | Y | DONE |
| 850 | 4 | PL!S-bp2-024-L | 7 | d2 | N | DONE |
| 851 | 4 | PL!HS-bp1-006-P | 6 | d2 | Y | DONE |
| 852 | 4 | PL!-bp8-015-N | 5 | d2 | W | DONE |
| 853 | 4 | PL!-bp3-009-P | 4 | d2 | N | DONE |
| 854 | 4 | PL!HS-bp6-006-P | 4 | restriction | W | DONE |
| 855 | 4 | PL!N-bp4-004-P | 4 | d2 | Y | DONE(prior) |
| 856 | 4 | PL!N-bp5-012-AR | 4 | d2 | Y | DONE(prior) |
| 857 | 4 | PL!N-bp7-011-P | 4 | optional | Y | DONE - 2 new tests |
| 858 | 4 | PL!S-bp5-005-AR | 4 | d2 | W | DONE |
| 859 | 4 | PL!SP-bp4-008-P | 4 | d2 | Y | DONE |
| 860 | 4 | PL!-bp3-001-P | 3 | d2 | W | DONE |
| 861 | 4 | PL!-bp6-011-N | 3 | d2 | W | DONE |
| 862 | 4 | PL!S-bp2-024-L | 3 | restriction | N | DONE |
| 863 | 4 | PL!S-bp5-014-N | 3 | d2 | W | DONE |
| 864 | 4 | PL!-pb1-009-P＋ | 2 | restriction | W | DONE |
| 865 | 4 | PL!HS-bp2-006-P | 2 | optional | N | DONE |
| 866 | 4 | PL!HS-bp6-008-P | 2 | d2 | N | DONE |
| 867 | 4 | PL!N-bp3-003-P | 2 | d2 | W | DONE |
| 868 | 4 | PL!N-bp8-011-P | 2 | optional | N | DONE |
| 869 | 4 | PL!N-pb1-003-P＋ | 2 | d2 | W | DONE |
| 870 | 4 | PL!SP-bp1-009-P | 2 | d2 | Y | DONE |
| 871 | 4 | PL!SP-bp4-023-L | 2 | d2 | W | DONE |
| 872 | 4 | PL!SP-pb2-005-PP | 2 | gain_ability | Y | DONE |
| 873 | 4 | LL-bp2-001-R＋ | 1 | restriction | N | DONE(prior) |
| 874 | 4 | LL-bp7-001-R＋ | 1 | optional | N | DONE |
| 875 | 4 | LL-bp8-001-R＋ | 1 | gain_ability | Y | DONE |
| 876 | 4 | PL!-bp6-021-L | 1 | d2 | N | DONE |
| 877 | 4 | PL!-sd1-003-SD | 1 | d2 | N | DONE - 2 new tests |
| 878 | 4 | PL!HS-bp6-011-R | 1 | d2 | W | DONE |
| 879 | 4 | PL!HS-bp6-014-R | 1 | d2 | N | DONE |
| 880 | 4 | PL!HS-bp6-030-L | 1 | d2 | Y | DONE |
| 881 | 4 | PL!HS-bp8-009-N | 1 | optional | W | DONE |
| 882 | 4 | PL!N-PR-026-PR | 1 | gain_ability | N | DONE |
| 883 | 4 | PL!N-bp3-014-N | 1 | d2 | Y | DONE |
| 884 | 4 | PL!N-bp3-015-N | 1 | d2 | N | DONE |
| 885 | 4 | PL!N-bp4-021-N | 1 | optional | W | DONE |
| 886 | 4 | PL!N-bp4-023-N | 1 | d2 | Y | DONE |
| 887 | 4 | PL!N-bp7-023-N | 1 | d2 | Y | DONE |
| 888 | 4 | PL!N-bp8-018-N | 1 | d2 | N | DONE |
| 889 | 4 | PL!N-pb1-034-N | 1 | d2 | N | DONE |
| 890 | 4 | PL!N-pb1-036-N | 1 | d2 | N | DONE |
| 891 | 4 | PL!S-pb2-019-N | 1 | d2 | W | DONE |
| 892 | 4 | PL!S-pb2-036-N | 1 | d2 | W | DONE |
| 893 | 4 | PL!S-sd1-009-SD | 1 | d2 | Y | DONE |
| 894 | 4 | PL!SP-bp5-024-L | 1 | d2 | N | DONE |
| 895 | 4 | PL!SP-pb2-030-N | 1 | d2 | W | DONE |
| 896 | 4 | PL!SP-pb2-036-N | 1 | d2 | Y | DONE |
| 897 | 4 | PL!SP-pb2-037-N | 1 | d2 | Y | DONE |
| 898 | 4 | PL!SP-pb2-046-L | 1 | restriction | N | DONE |
| 899 | 4 | PL!SP-sd1-002-SD | 1 | optional | Y | DONE - 2 new tests |
| 900 | 3 | PL!-bp5-004-AR | 4 | d2 | W | DONE |
| 901 | 3 | PL!-bp6-005-P | 2 | d2 | W | DONE - 1 new test |
| 902 | 3 | PL!HS-pb1-001-P＋ | 2 | d2 | W | DONE |
| 903 | 3 | PL!HS-pb1-004-P＋ | 2 | d2 | Y | DONE |
| 904 | 3 | PL!N-bp1-009-P | 2 | d2 | W | DONE |
| 905 | 3 | PL!N-bp3-010-P | 2 | d2 | Y | DONE |
| 906 | 3 | PL!S-pb2-018-P＋ | 2 | d2 | W | DONE |
| 907 | 3 | PL!SP-bp1-024-L | 2 | d2 | N | DONE - 1 new test |
| 908 | 3 | PL!SP-bp7-010-P | 2 | d2 | N | DONE |
| 909 | 3 | PL!-bp5-010-N | 1 | d2 | W | DONE |
| 910 | 3 | PL!-sd1-006-SD | 1 | d2 | W | DONE |
| 911 | 3 | PL!HS-PR-016-PR | 1 | d2 | N | DONE |
| 912 | 3 | PL!HS-PR-017-PR | 1 | d2 | W | DONE - 2 new tests |
| 913 | 3 | PL!HS-bp8-019-L | 1 | d2 | W | DONE |
| 914 | 3 | PL!N-bp7-030-L | 1 | d2 | N | DONE |
| 915 | 3 | PL!S-bp7-013-N | 1 | d2 | Y | DONE |
| 916 | 2 | PL!N-bp1-002-P | 4 | d2 | W | DONE - 2 new tests |
| 917 | 2 | PL!N-bp8-004-P | 4 | d2 | N | DONE |
| 918 | 2 | PL!-bp4-002-P | 3 | d2 | W | DONE |
| 919 | 2 | PL!-bp8-006-P | 2 | d2 | N | DONE |
| 920 | 2 | PL!-pb1-015-P＋ | 2 | d2 | W | DONE |
| 921 | 2 | PL!N-bp8-002-P | 2 | d2 | N | DONE |
| 922 | 2 | PL!N-pb1-013-P＋ | 2 | d2 | W | DONE |
| 923 | 2 | PL!N-pb1-015-P＋ | 2 | d2 | W | DONE |
| 924 | 2 | PL!N-pb1-017-P＋ | 2 | d2 | W | DONE |
| 925 | 2 | PL!N-pb1-023-P＋ | 2 | d2 | N | DONE |
| 926 | 2 | PL!-bp4-002-SEC | 1 | d2 | W | DONE |
| 927 | 2 | PL!SP-bp7-025-L | 1 | d2 | W | DONE |
| 928 | 1 | PL!-bp4-003-P | 37 |  | W | DONE |
| 929 | 1 | PL!-pb1-019-N | 33 |  | W | DONE |
| 930 | 1 | PL!-bp4-010-N | 18 |  | W | DONE |
| 931 | 1 | PL!HS-bp1-007-P | 7 |  | W | DONE - 2 new tests |
| 932 | 1 | PL!N-bp1-003-P | 7 |  | W | DONE - 2 new tests |
| 933 | 1 | PL!-PR-007-PR | 6 |  | Y | DONE |
| 934 | 1 | PL!-bp4-005-P | 6 |  | W | DONE |
| 935 | 1 | PL!HS-bp1-001-P | 6 |  | W | DONE |
| 936 | 1 | PL!SP-PR-004-PR | 6 |  | W | DONE |
| 937 | 1 | PL!-bp3-002-P | 5 |  | Y | DONE |
| 938 | 1 | PL!N-bp1-012-P | 5 |  | N | DONE - 2 new tests |
| 939 | 1 | PL!-PR-012-PR | 4 |  | W | DONE |
| 940 | 1 | PL!-bp3-008-P | 4 |  | W | DONE |
| 941 | 1 | PL!-bp3-008-P | 4 |  | W | DONE |
| 942 | 1 | PL!-bp4-005-P | 4 |  | W | DONE |
| 943 | 1 | PL!-bp8-005-P | 4 |  | W | DONE |
| 944 | 1 | PL!HS-bp1-003-P | 4 |  | W | DONE |
| 945 | 1 | PL!HS-bp1-004-P | 4 |  | W | DONE |
| 946 | 1 | PL!HS-bp2-002-P | 4 |  | Y | DONE |
| 947 | 1 | PL!HS-bp5-001-AR | 4 |  | W | DONE |
| 948 | 1 | PL!HS-bp5-002-AR | 4 |  | W | DONE |
| 949 | 1 | PL!HS-bp5-003-AR | 4 |  | W | DONE |
| 950 | 1 | PL!N-bp3-008-P | 4 |  | W | DONE |
| 951 | 1 | PL!N-bp4-007-P | 4 |  | W | DONE - 1 new test |
| 952 | 1 | PL!N-bp4-007-P | 4 |  | W | DONE |
| 953 | 1 | PL!N-bp8-005-P | 4 |  | W | DONE - CONSTANT-HEART-TARGETS-IGNORED fixed, 1 test |
| 954 | 1 | PL!N-bp8-005-P | 4 |  | W | DONE |
| 955 | 1 | PL!N-bp8-009-P | 4 |  | W | DONE |
| 956 | 1 | PL!S-bp2-008-P | 4 |  | N | DONE - 2 new tests |
| 957 | 1 | PL!S-bp3-003-P | 4 |  | Y | DONE(prior) |
| 958 | 1 | PL!S-bp5-001-AR | 4 |  | W | DONE |
| 959 | 1 | PL!S-bp6-012-N | 4 |  | N | DONE - 1 new test |
| 960 | 1 | PL!S-bp7-005-P | 4 |  | W | DONE |
| 961 | 1 | PL!SP-bp2-006-P | 4 |  | N | DONE |
| 962 | 1 | PL!SP-bp2-010-P | 4 |  | N | DONE |
| 963 | 1 | PL!SP-bp4-008-P | 4 |  | Y | DONE |
| 964 | 1 | PL!SP-bp5-001-AR | 4 |  | W | DONE |
| 965 | 1 | PL!SP-bp5-003-AR | 4 |  | W | DONE |
| 966 | 1 | PL!SP-bp7-006-P | 4 |  | W | DONE |
| 967 | 1 | PL!SP-bp7-007-P | 4 |  | Y | DONE - 2 new tests |
| 968 | 1 | PL!-bp3-001-P | 3 |  | W | DONE |
| 969 | 1 | PL!-bp3-026-L | 3 |  | N | DONE - 2 new tests |
| 970 | 1 | PL!-bp5-009-AR | 3 |  | W | DONE |
| 971 | 1 | PL!HS-PR-001-PR | 3 |  | W | DONE - 2 new tests |
| 972 | 1 | PL!HS-bp2-020-L | 3 |  | Y | DONE(prior) |
| 973 | 1 | PL!HS-bp5-006-AR | 3 |  | W | DONE |
| 974 | 1 | PL!HS-bp5-007-AR | 3 |  | W | DONE |
| 975 | 1 | PL!N-bp5-004-AR | 3 |  | Y | DONE |
| 976 | 1 | PL!N-bp5-008-AR | 3 |  | W | DONE |
| 977 | 1 | PL!N-sd1-004-P | 3 |  | W | DONE |
| 978 | 1 | PL!S-PR-016-PR | 3 |  | W | DONE - 1 new test |
| 979 | 1 | PL!S-pb1-019-L | 3 |  | N | DONE |
| 980 | 1 | PL!SP-bp2-013-N | 3 |  | W | DONE |
| 981 | 1 | PL!SP-bp5-010-AR | 3 |  | W | DONE |
| 982 | 1 | PL!SP-bp5-011-AR | 3 |  | W | DONE |
| 983 | 1 | PL!SP-bp5-011-AR | 3 |  | W | DONE |
| 984 | 1 | PL!SP-bp5-011-AR | 3 |  | W | DONE |
| 985 | 1 | PL!SP-pb1-001-PR | 3 |  | W | DONE |
| 986 | 1 | PL!SP-sd1-003-P | 3 |  | N | DONE - 2 new tests |
| 987 | 1 | PL!SP-sd1-011-P | 3 |  | N | DONE - 2 new tests |
| 988 | 1 | PL!-PR-018-PR | 2 |  | Y | DONE |
| 989 | 1 | PL!-bp3-003-P | 2 |  | W | DONE - 3 new tests |
| 990 | 1 | PL!-bp3-005-P | 2 |  | N | DONE |
| 991 | 1 | PL!-bp4-009-P | 2 |  | N | DONE |
| 992 | 1 | PL!-bp4-024-L | 2 |  | N | DONE |
| 993 | 1 | PL!-bp5-333-P＋ | 2 |  | N | DONE |
| 994 | 1 | PL!-bp8-004-P | 2 |  | N | DONE |
| 995 | 1 | PL!-bp8-023-L | 2 |  | N | DONE |
| 996 | 1 | PL!-pb1-009-P＋ | 2 |  | W | DONE - 5 new tests |
| 997 | 1 | PL!-pb1-012-P＋ | 2 |  | W | DONE |
| 998 | 1 | PL!-pb1-018-P＋ | 2 |  | N | DONE |
| 999 | 1 | PL!-pb2-002-PP | 2 |  | Y | DONE |
| 1000 | 1 | PL!-pb2-006-PP | 2 |  | Y | DONE |
| 1001 | 1 | PL!-pb2-006-PP | 2 |  | Y | DONE |
| 1002 | 1 | PL!-pb2-012-P＋ | 2 |  | Y | DONE |
| 1003 | 1 | PL!HS-PR-020-PR | 2 |  | W | DONE - 2 new tests |
| 1004 | 1 | PL!HS-PR-031-PR | 2 |  | N | DONE |
| 1005 | 1 | PL!HS-bp1-002-P | 2 |  | W | DONE |
| 1006 | 1 | PL!HS-bp2-001-P | 2 |  | N | DONE |
| 1007 | 1 | PL!HS-bp2-011-N | 2 |  | N | DONE |
| 1008 | 1 | PL!HS-bp5-011-N | 2 |  | Y | DONE |
| 1009 | 1 | PL!HS-bp6-003-P | 2 |  | W | DONE |
| 1010 | 1 | PL!HS-bp6-004-P | 2 |  | W | DONE |
| 1011 | 1 | PL!HS-bp8-003-P | 2 |  | Y | DONE |
| 1012 | 1 | PL!HS-pb1-007-P＋ | 2 |  | W | DONE |
| 1013 | 1 | PL!HS-pb1-008-P＋ | 2 |  | N | DONE |
| 1014 | 1 | PL!N-bp1-001-P | 2 |  | W | DONE |
| 1015 | 1 | PL!N-bp1-005-P | 2 |  | N | DONE |
| 1016 | 1 | PL!N-bp1-008-P | 2 |  | N | DONE |
| 1017 | 1 | PL!N-bp3-004-P | 2 |  | W | DONE |
| 1018 | 1 | PL!N-bp3-006-P | 2 |  | W | DONE |
| 1019 | 1 | PL!N-bp5-014-N | 2 |  | W | DONE |
| 1020 | 1 | PL!N-bp7-004-P | 2 |  | N | DONE |
| 1021 | 1 | PL!N-bp7-009-P | 2 |  | N | DONE |
| 1022 | 1 | PL!N-bp7-010-P | 2 |  | N | DONE |
| 1023 | 1 | PL!N-bp7-025-L | 2 |  | W | DONE |
| 1024 | 1 | PL!N-bp8-012-P | 2 |  | N | DONE |
| 1025 | 1 | PL!N-pb1-006-P＋ | 2 |  | Y | DONE |
| 1026 | 1 | PL!N-pb1-011-P＋ | 2 |  | N | DONE |
| 1027 | 1 | PL!N-sd1-005-PR | 2 |  | N | DONE |
| 1028 | 1 | PL!N-sd2-025-P | 2 |  | N | DONE |
| 1029 | 1 | PL!N-sd2-026-P | 2 |  | N | DONE |
| 1030 | 1 | PL!S-PR-013-PR | 2 |  | N | DONE - 2 new tests |
| 1031 | 1 | PL!S-bp2-006-P | 2 |  | N | DONE |
| 1032 | 1 | PL!S-bp3-010-N | 2 |  | W | DONE |
| 1033 | 1 | PL!S-bp6-008-P | 2 |  | N | DONE |
| 1034 | 1 | PL!S-bp6-015-N | 2 |  | Y | DONE |
| 1035 | 1 | PL!S-bp7-009-P | 2 |  | N | DONE |
| 1036 | 1 | PL!S-bp7-022-L | 2 |  | N | DONE |
| 1037 | 1 | PL!S-pb1-003-P＋ | 2 |  | W | DONE |
| 1038 | 1 | PL!S-pb2-009-PP | 2 |  | W | DONE |
| 1039 | 1 | PL!S-pb2-010-P＋ | 2 |  | W | DONE |
| 1040 | 1 | PL!S-pb2-011-P＋ | 2 |  | W | DONE |
| 1041 | 1 | PL!S-sd1-022-SD | 2 |  | N | DONE |
| 1042 | 1 | PL!SP-bp4-003-P | 2 |  | N | DONE |
| 1043 | 1 | PL!SP-bp4-010-P | 2 |  | W | DONE |
| 1044 | 1 | PL!SP-bp4-023-L | 2 |  | W | DONE |
| 1045 | 1 | PL!SP-bp4-025-L | 2 |  | N | DONE |
| 1046 | 1 | PL!SP-bp5-111-P＋ | 2 |  | W | DONE |
| 1047 | 1 | PL!SP-bp5-222-P＋ | 2 |  | W | DONE |
| 1048 | 1 | PL!SP-bp7-008-P | 2 |  | W | DONE |
| 1049 | 1 | PL!SP-bp7-009-P | 2 |  | N | DONE |
| 1050 | 1 | PL!SP-bp7-009-P | 2 |  | N | DONE |
| 1051 | 1 | PL!SP-bp7-011-P | 2 |  | W | DONE |
| 1052 | 1 | PL!SP-pb1-004-P＋ | 2 |  | W | DONE |
| 1053 | 1 | PL!SP-pb1-004-P＋ | 2 |  | W | DONE |
| 1054 | 1 | PL!SP-pb1-005-P＋ | 2 |  | W | DONE - 1 new test |
| 1055 | 1 | PL!SP-pb1-007-P＋ | 2 |  | W | DONE - 1 new test |
| 1056 | 1 | PL!SP-pb1-011-P＋ | 2 |  | N | DONE |
| 1057 | 1 | PL!SP-pb2-007-PP | 2 |  | Y | DONE |
| 1058 | 1 | PL!SP-pb2-009-PP | 2 |  | W | DONE |
| 1059 | 1 | PL!SP-pb2-015-P＋ | 2 |  | W | DONE |
| 1060 | 1 | PL!SP-pb2-019-P＋ | 2 |  | W | DONE |
| 1061 | 1 | PL!SP-pb2-021-P＋ | 2 |  | W | DONE |
| 1062 | 1 | PL!SP-sd2-025-P | 2 |  | N | DONE |
| 1063 | 1 | LL-bp1-001-R＋ | 1 |  | W | DONE - 2 new tests |
| 1064 | 1 | LL-bp3-001-R＋ | 1 |  | W | DONE |
| 1065 | 1 | LL-bp3-001-R＋ | 1 |  | W | DONE |
| 1066 | 1 | LL-bp5-002-L | 1 |  | Y | DONE |
| 1067 | 1 | LL-bp7-001-R＋ | 1 |  | N | DONE - 2 new tests |
| 1068 | 1 | LL-bp7-001-R＋ | 1 |  | N | DONE - 2 new tests |
| 1069 | 1 | PL!-PR-003-PR | 1 |  | N | DONE - 2 new tests |
| 1070 | 1 | PL!-PR-004-PR | 1 |  | Y | DONE - 2 new tests |
| 1071 | 1 | PL!-PR-023-PR | 1 |  | W | DONE |
| 1072 | 1 | PL!-bp4-011-N | 1 |  | N | DONE |
| 1073 | 1 | PL!-bp4-017-N | 1 |  | W | DONE |
| 1074 | 1 | PL!-bp5-013-N | 1 |  | W | DONE - 4 new tests |
| 1075 | 1 | PL!-bp6-010-N | 1 |  | Y | DONE |
| 1076 | 1 | PL!-bp8-010-N | 1 |  | N | DONE |
| 1077 | 1 | PL!-bp8-012-N | 1 |  | N | DONE |
| 1078 | 1 | PL!-bp8-014-N | 1 |  | N | DONE |
| 1079 | 1 | PL!-pb2-019-N | 1 |  | Y | DONE |
| 1080 | 1 | PL!-pb2-028-N | 1 |  | Y | DONE |
| 1081 | 1 | PL!-pb2-031-N | 1 |  | Y | DONE |
| 1082 | 1 | PL!-pb2-033-N | 1 |  | Y | DONE |
| 1083 | 1 | PL!-sd1-003-SD | 1 |  | N | DONE - 4 new tests |
| 1084 | 1 | PL!-sd1-008-SD | 1 |  | W | DONE - 2 new tests |
| 1085 | 1 | PL!HS-PR-029-PR | 1 |  | N | DONE |
| 1086 | 1 | PL!HS-bp1-002-RM | 1 |  | W | DONE |
| 1087 | 1 | PL!HS-bp5-021-L | 1 |  | Y | DONE |
| 1088 | 1 | PL!HS-bp6-013-R | 1 |  | Y | DONE |
| 1089 | 1 | PL!HS-bp6-016-R | 1 |  | Y | DONE |
| 1090 | 1 | PL!HS-bp6-025-L | 1 |  | Y | DONE |
| 1091 | 1 | PL!HS-bp8-016-N | 1 |  | N | DONE |
| 1092 | 1 | PL!HS-bp8-022-L | 1 |  | N | DONE |
| 1093 | 1 | PL!HS-cl1-002-CL | 1 |  | W | DONE |
| 1094 | 1 | PL!HS-cl1-003-CL | 1 |  | W | DONE |
| 1095 | 1 | PL!HS-cl1-006-CL | 1 |  | W | DONE |
| 1096 | 1 | PL!HS-cl1-008-CL | 1 |  | N | DONE |
| 1097 | 1 | PL!HS-cl1-010-CL | 1 |  | W | DONE |
| 1098 | 1 | PL!HS-sd1-004-SD | 1 |  | W | DONE - 3 new tests |
| 1099 | 1 | PL!HS-sd1-014-SD | 1 |  | N | DONE - 3 new tests |
| 1100 | 1 | PL!N-bp4-025-L | 1 |  | N | DONE |
| 1101 | 1 | PL!N-bp7-031-L | 1 |  | N | DONE |
| 1102 | 1 | PL!N-bp8-014-N | 1 |  | N | DONE |
| 1103 | 1 | PL!N-bp8-016-N | 1 |  | N | DONE |
| 1104 | 1 | PL!N-bp8-023-N | 1 |  | N | DONE |
| 1105 | 1 | PL!N-sd1-007-SD | 1 |  | W | DONE |
| 1106 | 1 | PL!N-sd1-010-SD | 1 |  | N | DONE - 3 new tests |
| 1107 | 1 | PL!N-sd2-001-SD2 | 1 |  | N | DONE |
| 1108 | 1 | PL!N-sd2-006-SD2 | 1 |  | W | DONE |
| 1109 | 1 | PL!N-sd2-010-SD2 | 1 |  | N | DONE |
| 1110 | 1 | PL!N-sd2-015-SD2 | 1 |  | N | DONE |
| 1111 | 1 | PL!N-sd2-017-SD2 | 1 |  | N | DONE |
| 1112 | 1 | PL!N-sd2-019-SD2 | 1 |  | N | DONE |
| 1113 | 1 | PL!N-sd2-019-SD2 | 1 |  | N | DONE |
| 1114 | 1 | PL!N-sd2-021-SD2 | 1 |  | N | DONE |
| 1115 | 1 | PL!S-bp5-015-N | 1 |  | W | DONE |
| 1116 | 1 | PL!S-bp5-022-L | 1 |  | N | DONE |
| 1117 | 1 | PL!S-bp6-013-N | 1 |  | W | DONE |
| 1118 | 1 | PL!S-bp7-018-N | 1 |  | N | DONE |
| 1119 | 1 | PL!S-bp7-019-L | 1 |  | Y | DONE |
| 1120 | 1 | PL!S-bp7-024-L | 1 |  | N | DONE |
| 1121 | 1 | PL!S-cl1-003-CL | 1 |  | W | DONE |
| 1122 | 1 | PL!S-cl1-006-CL | 1 |  | W | DONE |
| 1123 | 1 | PL!S-cl1-007-CL | 1 |  | W | DONE |
| 1124 | 1 | PL!S-pb2-021-N | 1 |  | W | DONE |
| 1125 | 1 | PL!S-pb2-026-N | 1 |  | W | DONE |
| 1126 | 1 | PL!S-pb2-030-N | 1 |  | W | DONE |
| 1127 | 1 | PL!S-pb2-037-L | 1 |  | W | DONE |
| 1128 | 1 | PL!S-sd1-002-SD | 1 |  | W | DONE - 3 new tests |
| 1129 | 1 | PL!S-sd1-005-SD | 1 |  | N | DONE |
| 1130 | 1 | PL!S-sd1-006-SD | 1 |  | W | DONE |
| 1131 | 1 | PL!S-sd1-007-SD | 1 |  | W | DONE |
| 1132 | 1 | PL!SP-bp4-012-N | 1 |  | N | DONE - 3 new tests |
| 1133 | 1 | PL!SP-bp4-018-N | 1 |  | W | DONE |
| 1134 | 1 | PL!SP-bp5-015-N | 1 |  | W | DONE |
| 1135 | 1 | PL!SP-bp5-020-N | 1 |  | N | DONE |
| 1136 | 1 | PL!SP-pb2-029-N | 1 |  | W | DONE |
| 1137 | 1 | PL!SP-pb2-035-N | 1 |  | N | DONE |
| 1138 | 1 | PL!SP-pb2-041-N | 1 |  | W | DONE |
| 1139 | 1 | PL!SP-sd1-007-SD | 1 |  | Y | DONE |
| 1140 | 1 | PL!SP-sd2-004-SD2 | 1 |  | N | DONE |
| 1141 | 1 | PL!SP-sd2-006-SD2 | 1 |  | Y | DONE |
| 1142 | 0 | PL!HS-PR-010-PR | 10 |  | W | DONE |
| 1143 | 0 | PL!HS-bp1-019-L | 3 |  | N | DONE |
