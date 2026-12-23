# DS in-match verification checklist

Visual items marked ✓ were confirmed on screen in melonDS during
the 2026-12-15 session (fresh ROM, this tree's
`output/rabuka_ds.nds`). The 2026-12-16 overhaul (native-aspect
cards + new board geometry, 16px top tilemap font with coloured
icons, board-kept detail screens) invalidates the geometry/text
checks below — they are unchecked for re-verification on the new
ROM (`output/rabuka_ds.nds`, rebuilt 2026-12-16; engine suite
6103 passed; melonDS GUI automation could not be driven in that
session, so these boxes are genuinely still owed). Run
`test_ds_mp.bat` (or any single instance; close any still-open
instances first — they hold the old ROM in memory):

- [ ] New board geometry: stage cards 40×56 native aspect (not letterboxed bars), live minis show the FULL landscape card, hand cards show the full card (member 23×32, live landscape letterboxed in slot)
- [ ] Waited members: true 90° rotation, no horizontal squeeze, centred on slot; WAIT label
- [ ] Top screen: 16px font readable; hearts/blade/energy/score AND trigger/position icons (jidou, live_start, center…) render as coloured icons in BOTH JP and EN ability/stat text (no `heart01` words, no blank gaps)
- [ ] No flicker: idle menus/action list steady (double-buffered top text, flip skipped when unchanged); bottom board steady (double-buffered tilemap, sprite uploads deferred to vblank); hand cards steady in normal play (upload-on-change); cursor moves don't tear lines; list rows with many hearts fill the line width (real icon advances) instead of wrapping at a third
- [ ] Card detail (X / tap-inspect): board STAYS visible on the bottom screen; art preview + text column on top; scrolls
- [ ] Top preview in action list still appears bottom-right when the list is short (≤8 lines)

- [ ] Deploy animation: a played member slides hand → stage (not teleport)
- [ ] Corner ticks: actionable/selected cards show thin 1px gold corner L-ticks (not solid squares/bars); empty slots are transparent with `-` (recheck on new geometry)
- [ ] Live card in hand renders landscape (not portrait-squished); hand cards are full-width with NO gold dots between them in normal play (recheck: hand derivation replaced again in the 2026-12-16 overhaul — full-card fits now)
- [ ] Heart/blade/energy/score icons render as coloured glyphs on the top screen (not `heart01`/`E` words or blanks); trigger/position icons now render as icons too (recheck — EN-mode blanks were the reported bug)
- [ ] Card detail (X): art preview + text column on top, board visible below, ~11 ability lines on screen at once (scrollable), hearts are glyphs (recheck — layout replaced)
- [ ] Top screen during the action list: selected row's card art preview bottom-right below the list (list ≤ 8 lines at 16px); hidden when the list is long (recheck)
- [ ] Tap a hand card: its action row highlights; second tap cycles area/baton rows
- [ ] Two-tap deploy: tap hand card, then tap Left/Center/Right stage area → deploys there
- [ ] Baton sheet: tap a hand card with baton options → sheet opens (art preview top, variant list bottom); all variant rows now carry engine descriptions (set_action_descriptions hook — no longer limited to visited/scrolled rows); tap row or A executes, B cancels
- [ ] Y key on a baton row opens the same sheet; Y elsewhere does nothing
- [ ] Mulligan / live-set: tap hand cards on the board to toggle (selected = 4 corner ticks, cursor = top ticks only); auto-completes at count
- [ ] Non-hand multi-pick (e.g. discard from waitroom): art-grid toggles with the same selected/cursor distinction, dimmed cards shown as text boxes
- [ ] Hand paging: Select (or tap the `HAND n` label) cycles the hand window when hand > 10
- [ ] Waiting side: top screen shows the waiting indicator (not a frozen menu); B aborts the wait
- [ ] Grid cursor-cell tap opens detail instead of confirming; tap other cell picks it
- [ ] Rematch: after first language pick, later matches skip the language screen — and pressing Down on the language menu's entry frame now changes language instead of confirming the wrong one; mode/deck cursors restore
- [ ] Waited members: rotated art sits centered on the slot (ours and opponent's), `WAIT` label readable — rotation is now a true 90° software rotation (56×40, no shrink; recheck on new geometry)
- [x] Board zone labels sit on subtle panel tints (OPP STAGE / SUCCESS / HAND rows)
- [x] Start menu: Controls + Self-Test entries work; Self-Test refuses during link matches; Perf shows LINK tx/rx in a link match and HEAP used/free KB (verified on screen: ~370K used / ~304K free via libnds fake-heap bounds)
- [ ] Choice lists (target/position/heart) render on the bottom touch screen as tappable rows
- [x] Setup deck pick: preview art bottom-right of the top screen, clear of the NOW SELECTING text
